//! Rust port of `dampf.backend`: the MIR→LIR selector and the analyses it relies on.
//!
//! Slice 3b lands the three allocation-side pieces that depend on `rust_mir::analysis`:
//! * [`frame_layout`] — `FrameLayout`: which values live in zero-page vs the direct-page frame,
//!   and which MIR instructions the selector folds or fuses. Uses `Ranges`.
//! * [`timing`] — `Timing.of()` whole-function cycle bounds. Uses `Ranges` + `CountedLoops`.
//! * [`place_colouring`] — `PlaceColouring`: colours the frame places on post-selection LIR.
//!   Lands compiled + unit-tested; the selector that feeds it comes in a later slice.

pub mod frame_layout;
pub mod place_colouring;
pub mod timing;
