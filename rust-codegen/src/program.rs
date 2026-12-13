//! From a checked program to its assembly: the part of `dampf.Compiler.compile` between the front
//! end and the ROM. Every command that compiles C goes through here, so none of them can leave out a
//! step on which the interrupt handlers or the functions in assembly depend.

use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

use dampf_rs::ast::{Function, I32, Interrupt, Program, Type};
use dampf_rs::source::SourcePos;
use rust_mir::context_copies::{self, Contexts};
use rust_mir::lower::{lower_with_assembly, mir_label};
use rust_mir::mir::Module;
use rust_mir::{optimizer, reachable};

use crate::asm::asm_function::SourceError;
use crate::asm_functions::{self, AsmFunction};
use crate::backend::mir_codegen::CodegenError;
use crate::backend::timing::Bound;
use crate::backend::variable_banks::{self, Overflow};
use crate::codegen::{self, globals::MAX_OBJECT};
use crate::target::master_cycles::Code;

/// Why there is no code.
pub enum Error {
    /// dampf refuses the program too, with this message at this place.
    Program(SourcePos, String),
    /// The program needs a part of dampf that is not ported.
    NotPorted(String),
    /// Everything else that ends the compilation, such as frames that do not fit.
    Other(String),
}

impl From<SourceError> for Error {
    fn from(e: SourceError) -> Error {
        Error::Program(e.pos, e.message)
    }
}

impl From<CodegenError> for Error {
    fn from(e: CodegenError) -> Error {
        match e {
            CodegenError::Unsupported(what) => Error::NotPorted(what),
            CodegenError::Fail(message) => Error::Other(message),
            CodegenError::Program(pos, message) => Error::Program(pos, message),
        }
    }
}

/// A program's MIR before any pass, with what the steps after it must know.
pub struct Lowered {
    pub module: Module,
    /// The entry's label.
    pub entry: String,
    /// Which functions interrupt handlers reach, and the handlers (DAMPF_INTERRUPT).
    pub contexts: Contexts,
    /// The functions written in assembly (DAMPF_ASM).
    pub asm: Vec<AsmFunction>,
    /// The variables in RAM, for the error when they do not fit.
    variables: Vec<RamVariable>,
}

struct RamVariable { symbol: String, name: String, pos: SourcePos }

/// Checks what concerns the program as a whole, gives each interrupt its own copy of the functions it
/// shares with other code, and lowers the program to MIR. `entry` must be defined.
pub fn lower(mut program: Program, entry: &str, fast_rom: bool) -> Result<Lowered, Error> {
    let asm = asm_functions::collect(&program, entry, fast_rom)?;
    let contexts = context_copies::run(&mut program, entry).map_err(|e| Error::Program(e.pos, e.msg))?;
    asm_functions::check_interrupts(&asm, &contexts, &program)?;
    let entry = program.functions.iter().find(|f| f.name == entry).expect("the entry is defined");
    check_entry(entry)?;
    let entry = mir_label(&entry.label);
    let locals = asm_functions::locals(&asm);
    let module = catch_unwind(AssertUnwindSafe(|| lower_with_assembly(&program, &locals)))
        .map_err(|e| Error::NotPorted(format!("a construct that the step from C to MIR does not know: {}",
            e.downcast_ref::<String>().map_or("see above", String::as_str))))?;
    let variables = program.globals.iter().filter(|v| !v.read_only)
        .map(|v| RamVariable { symbol: mir_label(&v.label), name: v.name.clone(), pos: v.pos.clone() }).collect();
    Ok(Lowered { module, entry, contexts, asm, variables })
}

impl Lowered {
    /// What the program starts from (Java's `Compiler.roots`): the entry, the interrupt handlers, and
    /// what the functions in assembly are and name.
    fn roots(&self) -> HashSet<String> {
        let mut roots = asm_functions::roots(&self.asm);
        roots.insert(self.entry.clone());
        roots.extend(self.contexts.handlers.values().cloned());
        roots
    }

    /// Drops the functions and variables that nothing reaches and runs the optimizer. Returns the
    /// speeds of the code's accesses, which say which variables live in bank $7F, and the functions
    /// that need no code of their own, because they are inlined at every call.
    pub fn optimise(&mut self, fast_rom: bool) -> Result<(Code, HashSet<String>), Error> {
        let roots = self.roots();
        let roots: Vec<&str> = roots.iter().map(String::as_str).collect();
        reachable::run(&mut self.module, &roots);
        optimizer::run(&mut self.module);
        let need_code = reachable::need_code(&self.module, &roots);
        let without_code = self.module.functions.iter().map(|f| f.name.clone()).filter(|n| !need_code.contains(n)).collect();
        let second_bank = variable_banks::second_bank(&self.module, &asm_functions::named(&self.asm))
            .map_err(|e| self.no_room(e))?;
        Ok((Code::with_ram_long(fast_rom, second_bank), without_code))
    }

    /// The error for variables that do not fit, at the largest one left over.
    fn no_room(&self, overflow: Overflow) -> Error {
        let left = overflow.symbol.and_then(|symbol| self.variables.iter().find(|v| v.symbol == symbol));
        match left.or(self.variables.first()) {
            None => Error::Other(overflow.message),
            Some(v) if left.is_none() => Error::Program(v.pos.clone(), overflow.message),
            Some(v) => {
                let size = self.module.globals.iter().find(|g| g.symbol == v.symbol).map_or(0, |g| g.size);
                Error::Program(v.pos.clone(), format!("{} ('{}', {size} bytes, finds no room in either)", overflow.message, v.name))
            }
        }
    }

    /// One object must fit into a bank of the ROM.
    fn check_object_sizes(&self) -> Result<(), Error> {
        let Some(g) = self.module.globals.iter().find(|g| g.size > MAX_OBJECT) else { return Ok(()) };
        let message = format!("'{}' is {} bytes; objects can be at most 32 KB (docs/memory-map.md)", g.symbol, g.size);
        Err(match self.module.function(&self.entry).and_then(|f| f.pos.clone()) {
            Some(pos) => Error::Program(pos, message),
            None => Error::Other(message),
        })
    }

    /// The best and worst case of each function in assembly.
    pub fn asm_bounds(&self) -> HashMap<String, Bound> {
        asm_functions::bounds(&self.asm)
    }
}

/// The assembly of a program.
pub struct Assembly {
    /// The modules of the ROM, the files of functions written in assembly last.
    pub modules: Vec<String>,
    /// The interrupts with a handler, which the ROM's vectors need.
    pub interrupts: Vec<Interrupt>,
    /// What dampf would have checked and nobody did.
    pub warnings: Vec<String>,
}

/// Compiles `program` from its function `entry` on, as dampf does. `debug_name` makes the name of a C
/// file in the debug information from its path.
pub fn compile(program: Program, entry: &str, fast_rom: bool, debug_name: &dyn Fn(&str) -> String) -> Result<Assembly, Error> {
    let mut warnings: Vec<String> = irq_warning(&program).into_iter().collect();
    let mut lowered = lower(program, entry, fast_rom)?;
    let (code, without_code) = lowered.optimise(fast_rom)?;
    lowered.check_object_sizes()?;
    let mut modules = codegen::emit_module(&lowered.module, &lowered.entry, &without_code, &code, &lowered.contexts,
        &lowered.asm_bounds(), debug_name)?;
    for a in lowered.asm {
        warnings.push(format!("{}: warning: the assembly of '{}', {}, is not checked against its C body: not ported to the \
            Rust compiler yet", a.pos, a.name, a.file));
        modules.extend(a.text); // (a file with several functions once)
    }
    Ok(Assembly { modules, interrupts: lowered.contexts.handlers.into_keys().collect(), warnings })
}

/// The runtime calls the entry without arguments and ignores a result.
fn check_entry(entry: &Function) -> Result<(), Error> {
    let name = &entry.name;
    let int_main = name == "main" && entry.return_type == Type::Int(I32);
    if (entry.return_type == Type::Void || int_main) && entry.param_types.is_empty() {
        return Ok(());
    }
    Err(Error::Program(entry.pos.clone(), format!(
        "the entry function '{name}' must be 'void {name}(void)' (or 'int main(void)', whose result is ignored)")))
}

/// dampf refuses an IRQ handler whose writes to the PPU can come too late after its wait for the
/// horizontal blank (`dampf.backend.IrqWindow`). That is not ported: the code is right, but the
/// picture may tear.
fn irq_warning(program: &Program) -> Option<String> {
    let handler = program.functions.iter().find(|f| f.interrupt == Some(Interrupt::IRQ))?;
    Some(format!("{}: warning: whether the writes of the IRQ handler '{}' to the PPU come in time is not checked: not ported to \
        the Rust compiler yet", handler.definition_pos, handler.name))
}
