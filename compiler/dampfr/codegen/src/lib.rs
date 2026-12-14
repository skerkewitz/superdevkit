//! The code generator of dampfr, the Rust port of dampf: from MIR to assembly, and the command `dampfr build`
//! that ends in the SNES ROM. The program `dampfr` is a thin layer over it.
//!
//! * [`driver`]: `dampfr build`, the command line of `dampf build`.
//! * [`program`]: the steps from a checked program to its assembly.
//! * [`backend`]: the choice of instructions, the registers, the frames and the timing of the code.
//! * [`lir`]: the passes that improve the code as a list of instructions.
//! * [`codegen`]: the assembly modules of a program, with its variables and constant data.
//! * [`asm_functions`], [`asm_check`]: the functions a program has in assembly, and their run against their C body.
//! * [`timing_report`]: the report beside the ROM and the checks of budgets.
//! * [`weights`]: how often a block runs.
//!
//! The list of instructions itself, the assembler, the linker, the ROM, the cycles of the 65816 and the memory
//! of the SNES are in `dampfr-asm`; they have the same names here.
//!
//! Each module names the Java class it follows. README.md says how the two compilers are compared, and
//! JOURNAL.md how the port went.

pub use dampfr_asm::{asm, rom, snes, target};

pub mod asm_check;
pub mod asm_functions;
pub mod backend;
pub mod codegen;
pub mod driver;
pub mod lir;
pub mod one_file;
pub mod program;
pub mod timing_report;
pub mod weights;
