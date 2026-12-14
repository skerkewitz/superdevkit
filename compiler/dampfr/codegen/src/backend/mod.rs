//! Rust port of `dampf.backend`: the MIR→LIR selector and the analyses it relies on.
//!
//! Slice 3b landed the three allocation-side pieces that depend on `dampfr_mir::analysis`:
//! * [`frame_layout`] — `FrameLayout`: which values live in zero-page vs the direct-page frame,
//!   and which MIR instructions the selector folds or fuses. Uses `Ranges`.
//! * [`timing`] — `Timing.of()` whole-function cycle bounds. Uses `Ranges` + `CountedLoops`.
//! * [`place_colouring`] — `PlaceColouring`: colours the frame places on post-selection LIR.
//!   Lands compiled + unit-tested; the selector that feeds it comes in a later slice.
//!
//! Slice 3c adds the floor-option selector + the LIR-building scaffolding so the rest can grow
//! in slice-3d: a stripped [`mir_codegen`] that drives the MIR → LIR transformation for the
//! shape `tiny.c` lowers to, an [`asm_writer`] that collects LIR items, [`line_costs`] to set
//! the `[ n mc ]` sums on source-line headers, and two selector modules documented as empty
//! stubs: [`arith_selection`] and [`memory_selection`] (the latter already carries the single
//! store-const path `tiny.c` needs).

pub mod arith_selection;
pub mod asm_writer;
pub mod branch_selection;
pub mod call_selection;
pub mod contexts;
pub mod frame_layout;
pub mod irq_window;
pub mod line_costs;
pub mod memory_selection;
pub mod mir_codegen;
pub mod mir_prelude;
pub mod module_layout;
pub mod module_timing;
pub mod place_colouring;
pub mod register_choice;
pub mod selection;
pub mod selection_plan;
pub mod switch_selection;
pub mod timing;
pub mod top_lines;
pub mod variable_banks;
pub mod visitor_driver;
