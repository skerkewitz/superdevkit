//! Port of `dampf.target` for slice 3a: the 65816 cycle table (`cycles65816`), the master-cycle
//! cost model (`master_cycles`), and the few SNES constants both need (`snes_target`). The
//! allocator-side modules of `dampf.backend` (FrameLayout, PlaceColouring, Timing's whole-function
//! bounds) are deferred until dampfr-mir's optimizer-pipeline slice lands Ranges + Narrow; see
//! `compiler/dampfr/codegen/JOURNAL.md`.

pub mod cycles65816;
pub mod master_cycles;
pub mod snes_target;
