//! The check for a whole program: its ROM with the C bodies, and what [`super::run`] must know of the
//! functions and variables. Port of `dampf.Compiler.checkAsm`.

use dampfr_frontend::collections::{HashMap, HashSet};

use dampfr_frontend::ast::{self, Expr, Interrupt, Type};
use dampfr_frontend::calls;
use dampfr_mir::lower::{CHECK_PREFIX, mir_label};

use super::{BANK_7F, Failure, Function, Param, SCRATCH, Variable, WRAM};
use crate::asm::asm_function::{SourceError, param_bytes};
use crate::asm_functions::AsmFunction;
use crate::program::Error;
use crate::rom;
use crate::snes::{FRAME_START, VARIABLE_BANK, VARIABLES_START};

/// A variable of the program: its name in C, its label, its bytes, and whether it holds a pointer,
/// whose random bytes would point anywhere, also at I/O registers.
struct Global {
    name: String,
    label: String,
    size: usize,
    holds_pointer: bool,
}

/// The variables in RAM, in the program's order, which decides on the random values each one gets.
pub struct Globals(Vec<Global>);

impl Globals {
    pub fn of(program: &ast::Program) -> Globals {
        Globals(program.globals.iter().filter(|v| !v.read_only).map(|v| Global {
            name: v.name.clone(),
            label: mir_label(&v.label),
            size: size_of(program, &v.ty),
            holds_pointer: holds_pointer(program, &v.ty),
        }).collect())
    }
}

/// What the check of a program needs.
pub struct Check {
    /// The module with the C bodies, and where their parameters lie from `dampf_frame` on.
    pub module: String,
    pub c_params: HashMap<String, Vec<i32>>,
    pub functions: Vec<AsmFunction>,
    pub globals: Globals,
}

impl Check {
    /// Links the C bodies to the program's `modules` and runs every assembly function against its
    /// own; a difference is an error in the program.
    pub fn run(&self, modules: &[String], fast_rom: bool, interrupts: &[Interrupt]) -> Result<(), Error> {
        let modules = [modules, std::slice::from_ref(&self.module)].concat();
        let image = rom::build_image(&modules, "module", fast_rom, interrupts).map_err(Error::Other)?;
        let at: HashMap<&str, i64> = image.globals.iter().map(|(name, address)| (name.as_str(), *address)).collect();
        let address = |label: &str| *at.get(label).unwrap_or_else(|| panic!("{label} is not in the check's ROM")) as u32;

        let read: HashSet<&String> = self.functions.iter().flat_map(|f| &f.reads).collect();
        let variables: Vec<Variable> = self.globals.0.iter().filter_map(|g| {
            let start = wram_index(*at.get(g.label.as_str())?);
            let end = start + g.size;
            (start >= VARIABLES_START as usize && end <= WRAM).then(|| Variable {
                name: g.name.clone(),
                at: start..end,
                varied: read.contains(&g.label) && !g.holds_pointer,
            })
        }).collect();
        let functions: Vec<Function> = self.functions.iter().map(|f| {
            let body = format!("{CHECK_PREFIX}{}", f.label);
            let mut offset = 0;
            let asm_places = f.params.iter().map(|p| {
                offset += param_bytes(p.size as i32);
                (FRAME_START + offset - param_bytes(p.size as i32)) as usize
            }).collect();
            Function {
                name: f.name.clone(),
                asm: address(&f.label),
                c: address(&body),
                params: f.params.clone(),
                asm_places,
                c_places: self.c_params[&body].iter().map(|p| (FRAME_START + p) as usize).collect(),
                result_size: f.result_size,
                best: f.analysis.best,
                worst: f.analysis.worst,
            }
        }).collect();
        // the free part of bank $7F, after the variables there (ADR-6FVM9QWS)
        let segment = |name: &str| at.get(name).copied().unwrap_or(0) as usize;
        let scratch = segment("__BSS7F_SIZE__") + segment("__DATA7F_SIZE__");
        if scratch > BANK_7F - SCRATCH {
            return Err(Error::Program(self.functions[0].pos.clone(), format!("the check of the assembly functions needs \
                {SCRATCH} bytes of bank $7F, which the variables take (DAMPF_ASM)")));
        }
        super::run(image.rom, address("dampf_entry"), &functions, &variables, scratch).map_err(|e| match e {
            Failure::Differs(n, message) => {
                let f = &self.functions[n];
                SourceError { pos: f.pos.clone(), message: format!("{message} ({}, DAMPF_ASM)", f.file) }.into()
            }
            Failure::NotPorted(what) => Error::NotPorted(what),
        })
    }
}

/// Where a variable with this label is in WRAM: a label in bank $7F has its bank, one in $7E only its
/// 16 bits.
fn wram_index(label: i64) -> usize {
    let bank = if label >> 16 == 0 { 0 } else { i64::from(VARIABLE_BANK) << 16 };
    (label - bank) as usize
}

// -------------------------------------------------------------------- what the C function says

/// The parameters of `f`: sizes, and the values of their types within a leading DAMPF_RANGE.
pub fn params(program: &ast::Program, f: &ast::Function) -> Vec<Param> {
    f.params.iter().map(|p| {
        let size = size_of(program, &p.ty);
        let signed = match &p.ty {
            Type::Pointer { .. } => return Param { name: p.name.clone(), size, pointer: true, lo: 0, hi: 0 },
            Type::Int(t) => t.signed,
            Type::Enum { signed_values, .. } => *signed_values,
            other => unreachable!("a parameter of {} in assembly", other.name()),
        };
        let values = 1i64 << (8 * size);
        let (lo, hi) = if signed { (-values / 2, values / 2 - 1) } else { (0, values - 1) };
        let (from, to) = range_hint(f, &p.name).unwrap_or((lo, hi));
        Param { name: p.name.clone(), size, pointer: false, lo: lo.max(from), hi: hi.min(to) }
    }).collect()
}

/// The first DAMPF_RANGE of a parameter before the first statement: only there it holds for the
/// parameter as passed.
fn range_hint(f: &ast::Function, param: &str) -> Option<(i64, i64)> {
    let Some(ast::Stmt::Block { statements, .. }) = &f.body else { return None };
    statements.iter().map_while(|s| match s {
        ast::Stmt::Range { var, lo, hi, .. } => Some((var, *lo, *hi)),
        _ => None,
    }).find(|(var, ..)| var.as_ref().is_some_and(|v| v.kind == ast::Kind::Param && v.name == param))
        .map(|(_, lo, hi)| (lo, hi))
}

/// The labels of the variables `f` reads or writes, directly or in the functions it calls.
pub fn globals_of(program: &ast::Program, f: &ast::Function) -> HashSet<String> {
    let bodies: HashMap<&str, &ast::Stmt> = program.functions.iter()
        .filter_map(|f| Some((f.label.as_str(), f.body.as_ref()?))).collect();
    let mut out = HashSet::default();
    let mut seen = HashSet::from_iter([f.label.clone()]);
    let mut open = vec![f.label.clone()];
    while let Some(label) = open.pop() {
        let Some(body) = bodies.get(label.as_str()) else { continue };
        calls::each_expression(body, &mut |e| match e {
            Expr::Var { var, .. } if matches!(var.kind, ast::Kind::Global | ast::Kind::StaticLocal) => {
                out.insert(mir_label(&var.label));
            }
            Expr::Call { label: Some(callee), .. } if seen.insert(callee.clone()) => open.push(callee.clone()),
            _ => {}
        });
    }
    out
}

pub fn size_of(program: &ast::Program, t: &Type) -> usize {
    match t {
        Type::Void => 0,
        Type::Int(i) => i.byte_size() as usize,
        Type::Pointer { .. } => 4,
        Type::Enum { display, .. } => program.enum_sizes.get(display).copied().unwrap_or(4) as usize,
        // (dampf takes a variable of an incomplete struct: fault i in compiler/dampfr/frontend/journal/rust-refusals.md)
        Type::Struct { name } => program.struct_sizes.get(name).copied().unwrap_or(0) as usize,
        Type::Array { element, length } => size_of(program, element) * *length as usize,
    }
}

fn holds_pointer(program: &ast::Program, t: &Type) -> bool {
    match t {
        Type::Pointer { .. } => true,
        Type::Array { element, .. } => holds_pointer(program, element),
        Type::Struct { name } => program.struct_fields.get(name).into_iter().flatten().any(|(_, field, _)| holds_pointer(program, field)),
        _ => false,
    }
}
