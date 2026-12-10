//! Scaffold for the Rust port of `dampf.backend.ArithSelection`. Slice-3c lands the module
//! skeleton so slice-3d can drop in the real port one method at a time, next to the ArithSelection
//! source of truth in `compiler/src/main/java/dampf/backend/ArithSelection.java` (587 LOC Java).
//!
//! Why this is empty here
//! -----------------------
//! The floor option (D) chosen for slice-3c lands the `rustLirDiff` harness + a LIR-emitting
//! tiny codegen with byte-identical LIR on the `tiny.c` fixture (store-const + ret only). The
//! real arithmetic selectors are not needed for `tiny.c`; they land in slice-3d together with
//! `BranchSelection`, `CallSelection`, `Selection`, `SelectionPlan`, and the LIR peephole
//! passes (`RedundantLoads`, `Peephole`, `Widths`) needed for byte-stable LIR on realistic
//! exec-corpus inputs like `wrap8.c`, `compare.c`, `arith32.c`.
//!
//! What the port will look like
//! ----------------------------
//! One top-level entry per MIR arithmetic instruction kind: `bin(Instr.Bin)`, `cmp(Instr.Cmp)`,
//! `shift(Instr.Shift)`, `cast(Instr.Cast)`, mirroring Java's `select()` dispatch. Each writes
//! into an [`crate::backend::asm_writer::AsmWriter`] (holding the current A/X/Y state and the
//! frame operand mapping), consulting [`crate::backend::frame_layout::FrameLayout`] and
//! `Selection` for the operand places.
