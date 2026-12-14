//! From a checked program to its assembly: the part of `dampf.Compiler.compile` between the front
//! end and the ROM. Every command that compiles C goes through here, so none of them can leave out a
//! step on which the interrupt handlers or the functions in assembly depend.

use dampfr_frontend::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

use dampfr_frontend::ast::{Function, I32, Interrupt, Program, Type};
use dampfr_frontend::source::SourcePos;
use dampfr_mir::context_copies::{self, Contexts};
use dampfr_mir::lower::{lower_with_assembly, mir_label};
use dampfr_mir::mir::Module;
use dampfr_mir::pass_limit::PassLimit;
use dampfr_mir::{optimizer, reachable};

use crate::asm::asm_function::SourceError;
use crate::asm_check::of_program::{Check, Globals};
use crate::asm_functions::{self, AsmFunction};
use crate::backend::mir_codegen::CodegenError;
use crate::backend::timing::Bound;
use crate::backend::variable_banks::{self, Overflow};
use crate::codegen::{self, Modules, globals::MAX_OBJECT};
use crate::target::master_cycles::Code;
use crate::timing_report::{self, Limits};

/// Why there is no code.
pub enum Error {
    /// dampf refuses the program too, with this message at this place.
    Program(SourcePos, String),
    /// dampf refuses the program too, for the time its functions take.
    TooSlow(Vec<(SourcePos, String)>),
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
    /// The program's variables, for the check of the assembly.
    pub globals: Globals,
    /// What the source says about the time its functions may take.
    pub limits: Vec<Limits>,
    /// The variables in RAM, for the error when they do not fit.
    variables: Vec<RamVariable>,
}

/// What the command line says about the compilation.
pub struct Options {
    pub entry: String,
    pub fast_rom: bool,
    /// The assembly files of functions, by their names in C (`--replace`).
    pub replacements: HashMap<String, String>,
    /// How many applications of the passes may run (`--opt-limit`).
    pub pass_limit: PassLimit,
}

impl Options {
    /// The defaults, for a program that starts at `entry`.
    pub fn new(entry: &str) -> Options {
        Options { entry: entry.to_string(), fast_rom: true, replacements: HashMap::default(), pass_limit: PassLimit::none() }
    }
}

struct RamVariable { symbol: String, name: String, pos: SourcePos }

/// Checks what concerns the program as a whole, gives each interrupt its own copy of the functions it
/// shares with other code, and lowers the program to MIR. The entry must be defined.
pub fn lower(mut program: Program, options: &Options) -> Result<Lowered, Error> {
    let entry = options.entry.as_str();
    let asm = asm_functions::collect(&program, entry, options.fast_rom, &options.replacements)?;
    let contexts = context_copies::run(&mut program, entry).map_err(|e| Error::Program(e.pos, e.msg))?;
    asm_functions::check_interrupts(&asm, &contexts, &program)?;
    let entry = program.functions.iter().find(|f| f.name == entry).expect("the entry is defined");
    check_entry(entry)?;
    let entry = mir_label(&entry.label);
    let locals = asm_functions::locals(&asm);
    let limits = timing_report::limits(&program);
    let module = catch_unwind(AssertUnwindSafe(|| lower_with_assembly(&program, &locals)))
        .map_err(|e| Error::NotPorted(format!("a construct that the step from C to MIR does not know: {}",
            e.downcast_ref::<String>().map_or("see above", String::as_str))))?;
    let variables = program.globals.iter().filter(|v| !v.read_only)
        .map(|v| RamVariable { symbol: mir_label(&v.label), name: v.name.clone(), pos: v.pos.clone() }).collect();
    Ok(Lowered { module, entry, contexts, asm, globals: Globals::of(&program), limits, variables })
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
    pub fn optimise(&mut self, fast_rom: bool, limit: &PassLimit) -> Result<(Code, HashSet<String>), Error> {
        let roots = self.roots();
        let roots: Vec<&str> = roots.iter().map(String::as_str).collect();
        reachable::run(&mut self.module, &roots);
        optimizer::run_limited(&mut self.module, limit);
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
    /// Functions close to their budgets, and what dampf would have checked and nobody did.
    pub warnings: Vec<String>,
    fast_rom: bool,
    /// For a program with functions in assembly, what their check needs.
    asm_check: Option<Check>,
}

impl Assembly {
    /// Runs the functions written in assembly against their C bodies. dampf does it last, when the ROM
    /// is written.
    pub fn check_asm(&self) -> Result<(), Error> {
        self.asm_check.as_ref().map_or(Ok(()), |check| check.run(&self.modules, self.fast_rom, &self.interrupts))
    }
}

/// Compiles `program` from its entry on, as dampf does. `debug_name` makes the name of a C file in the
/// debug information from its path. `write_report` gets the timing report (`.timing.txt`) before the
/// checks that refuse a program for its time: their messages point to it.
pub fn compile(
    program: Program, options: &Options, debug_name: &dyn Fn(&str) -> String, write_report: &dyn Fn(&str) -> Result<(), String>,
) -> Result<Assembly, Error> {
    let mut lowered = lower(program, options)?;
    let (code, without_code) = lowered.optimise(options.fast_rom, &options.pass_limit)?;
    lowered.check_object_sizes()?;
    let Modules { mut modules, check, checked_params, timing } = codegen::emit_module(&lowered.module, &lowered.entry,
        &without_code, &code, &lowered.contexts, &lowered.asm_bounds(), debug_name, &options.pass_limit)?;
    let Lowered { limits, contexts, asm, .. } = &lowered;
    write_report(&timing_report::text(&timing, limits, contexts, asm, &without_code)).map_err(Error::Other)?;
    // (the passes that prove a loop's bound may not have run)
    let only_warn = options.pass_limit.limited();
    let mut warnings = timing_report::check_budgets(&timing, limits, only_warn).map_err(Error::TooSlow)?;
    warnings.extend(timing_report::check_irq_window(&timing, limits, only_warn).map_err(Error::TooSlow)?);
    for a in &mut lowered.asm {
        modules.extend(a.text.take()); // (a file with several functions once)
    }
    let asm_check = check.map(|module| Check {
        module,
        c_params: checked_params,
        functions: lowered.asm,
        globals: lowered.globals,
    });
    let interrupts = lowered.contexts.handlers.into_keys().collect();
    Ok(Assembly { modules, interrupts, warnings, fast_rom: options.fast_rom, asm_check })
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
