//! A program on the MIR level: lowered from the front end's AST and run by dampfr-mir's interpreter, before the
//! passes or after them. Port of `dampf.exec.MirRunner`. The interpreter has no interrupts and no hardware
//! registers: a program with an interrupt handler runs only on the PC and on the SNES.

use std::panic::AssertUnwindSafe;

use dampfr_frontend::ast::Program;
use dampfr_mir::interpret::Interpreter;
use dampfr_mir::lower::mir_label;
use dampfr_mir::mir::Module;

use super::observed::Observed;
use super::pc::Values;

/// The interpreter's limit, as in Java: a program that waits for an interrupt stops there.
pub const MAX_STEPS: u64 = 200_000_000;

/// The globals after `test_main`, as their types hold them; with `optimised`, after dampfr's MIR passes, with the
/// verifier after each, and every value must lie in the range the analysis gives it (`ranges::checker`). A panic
/// of the lowering, the passes, the verifier, the checker or the interpreter (the step limit, an access outside its
/// object) is the error.
pub fn run(program: &Program, globals: &[Observed], optimised: bool) -> Result<Values, String> {
    caught(|| {
        let mut module = dampfr_mir::lower::lower(program);
        if optimised {
            dampfr_mir::optimizer::run_verified(&mut module, true, &dampfr_mir::pass_limit::PassLimit::none());
        }
        values(&module, program, globals, optimised)
    })
}

/// The globals after `test_main` of a module, with `checked` under the ranges checker; panics where the run
/// stops. The half of [`run`] that [`super::hoisted_load`] runs on a module it changed.
pub fn values(module: &Module, program: &Program, globals: &[Observed], checked: bool) -> Values {
    let entry = program.functions.iter().find(|f| f.name == "test_main" && f.body.is_some()).expect("a test_main");
    let mut interpreter = Interpreter::new(module, MAX_STEPS);
    if checked {
        interpreter.observe(dampfr_mir::analysis::ranges::checker(module));
    }
    interpreter.call(&mir_label(&entry.label), vec![]);
    globals.iter().map(|g| {
        let address = interpreter.address_of(&mir_label(&g.label)) + i64::from(g.offset);
        (g.path.clone(), g.ty.wrap(interpreter.load(address, usize::from(g.ty.bits / 8))))
    }).collect()
}

/// What `run` gives, or the message of its panic.
pub fn caught<T>(run: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(AssertUnwindSafe(run)).map_err(|e| e.downcast_ref::<String>().cloned()
        .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_string()))
        .unwrap_or_else(|| "a panic without a message".to_string()))
}
