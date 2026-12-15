//! Port of `dampf.target`: the 65816 cycle table (`cycles65816`), the master-cycle cost model
//! (`master_cycles`), and the few SNES constants both need (`snes_target`).

pub mod cycles65816;
pub mod master_cycles;
pub mod snes_target;
