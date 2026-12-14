//! The back half of dampfr, the Rust port of dampf: from MIR to the SNES ROM. The command `dampfr` is a thin
//! layer over it.
//!
//! * [`driver`]: `dampfr build`, the command line of `dampf build`.
//! * [`program`]: the steps from a checked program to its assembly.
//! * [`backend`]: the choice of instructions, the registers, the frames and the timing of the code.
//! * [`lir`]: the code as a list of instructions, its text form, and the passes that improve it.
//! * [`codegen`]: the assembly modules of a program, with its variables and constant data.
//! * [`asm`], [`rom`]: the assembler, the linker and the ROM with its header and runtime.
//! * [`asm_functions`], [`asm_check`]: the functions a program has in assembly, and their run against their C body.
//! * [`timing_report`]: the report beside the ROM and the checks of budgets.
//! * [`target`], [`snes`], [`weights`]: the cycles of the 65816, the SNES's memory, and how often a block runs.
//!
//! Each module names the Java class it follows. README.md says how the two compilers are compared, and
//! JOURNAL.md how the port went.

pub mod asm;
pub mod asm_check;
pub mod asm_functions;
pub mod backend;
pub mod codegen;
pub mod driver;
pub mod lir;
pub mod one_file;
pub mod program;
pub mod rom;
pub mod snes;
pub mod target;
pub mod timing_report;
pub mod weights;
