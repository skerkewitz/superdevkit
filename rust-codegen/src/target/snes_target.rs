//! Port of the `dampf.target.SnesTarget` constants that the cycle model needs. The rest of
//! SnesTarget (Reach, variable(), inDirectPage(), …) is deferred until the selector lands.

/// Data bank DBR for dampf's generated code (WRAM's first bank).
pub const DATA_BANK: i32 = 0x7E;

/// Multiplier register (factor A): bank 0.
pub const WRMPYA: i32 = 0x004202;
/// Multiplier register (factor B; writing it starts the multiply).
pub const WRMPYB: i32 = 0x004203;
/// Multiplier register (16-bit product).
pub const RDMPY: i32 = 0x004216;
