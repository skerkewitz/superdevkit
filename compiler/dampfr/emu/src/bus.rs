//! What the CPU is connected to.
//!
//! Mirrors `dampf.emu.Bus`: every call is one CPU cycle — a memory access
//! ([`Bus::read`], [`Bus::write`]) or an internal operation ([`Bus::idle`]).
//! [`Bus::speed`] gives the cost of an access in master cycles; the default
//! ignores the SNES memory map and returns `SLOW` as the Java default does.

/// 24-bit SNES address (low 24 bits of a `u32`).
pub type Address = u32;

/// What the CPU is connected to. Addresses are 24 bit.
pub trait Bus {
    /// One byte read. Low byte of the returned `u16` is the data; the upper
    /// bits are ignored. (`i32` in Java; a wider return makes open-bus
    /// handling cheap later.)
    fn read(&mut self, address: Address) -> u8;

    /// One byte write.
    fn write(&mut self, address: Address, value: u8);

    /// A CPU cycle without a memory access.
    fn idle(&mut self);

    /// Master cycles of an access to `address`
    /// ([`master_cycles::speed`]). An internal operation costs
    /// [`master_cycles::IO`]. Default: `SLOW`, as in Java.
    fn speed(&self, _address: Address) -> u32 {
        master_cycles::SLOW
    }
}

/// What an instruction costs in master cycles (21.477 MHz on NTSC).
///
/// Mirrors `dampf.target.MasterCycles`: one CPU cycle is either a memory
/// access or an internal operation; an access costs 6, 8 or 12 master cycles
/// by its address; an internal operation costs 6.
pub mod master_cycles {
    use super::Address;

    /// An internal operation of the CPU.
    pub const IO: u32 = 6;
    /// WRAM, SlowROM, save RAM and most of the address space.
    pub const SLOW: u32 = 8;
    /// FastROM, and the I/O registers at $2000–$3FFF and $4200–$5FFF.
    pub const FAST: u32 = 6;
    /// The old joypad registers at $4000–$41FF.
    pub const JOYPAD: u32 = 12;

    /// Master cycles of one access at a 24-bit address, matching
    /// `MasterCycles.speed`.
    pub fn speed(address: Address, fast_rom: bool) -> u32 {
        let bank = (address >> 16) & 0xFF;
        let offset = address & 0xFFFF;
        if bank & 0x40 != 0 {
            // $40-$7F and $C0-$FF: ROM or WRAM all through.
            return if bank >= 0xC0 && fast_rom { FAST } else { SLOW };
        }
        if offset < 0x2000 {
            return SLOW;
        }
        if offset < 0x4000 {
            return FAST;
        }
        if offset < 0x4200 {
            return JOYPAD;
        }
        if offset < 0x6000 {
            return FAST;
        }
        if offset < 0x8000 {
            return SLOW;
        }
        if bank >= 0x80 && fast_rom { FAST } else { SLOW }
    }
}

/// A sparse RAM-backed bus for tests. Addresses map directly to bytes; reads
/// of untouched addresses return 0. Every access costs `SLOW` cycles, as the
/// Java `TestBus` does for the SingleStepTests suite.
#[derive(Default)]
pub struct TestBus {
    cells: std::collections::HashMap<Address, u8>,
    pub reads: u64,
    pub writes: u64,
    pub idles: u64,
}

impl TestBus {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load(&mut self, address: Address, bytes: &[u8]) {
        for (i, b) in bytes.iter().enumerate() {
            self.cells.insert((address + i as u32) & 0xFF_FFFF, *b);
        }
    }

    pub fn peek(&self, address: Address) -> u8 {
        self.cells.get(&(address & 0xFF_FFFF)).copied().unwrap_or(0)
    }
}

impl Bus for TestBus {
    fn read(&mut self, address: Address) -> u8 {
        self.reads += 1;
        self.peek(address)
    }

    fn write(&mut self, address: Address, value: u8) {
        self.writes += 1;
        self.cells.insert(address & 0xFF_FFFF, value);
    }

    fn idle(&mut self) {
        self.idles += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_matches_java_defaults() {
        use master_cycles::*;
        // $00:0000 — low WRAM, SLOW.
        assert_eq!(speed(0x00_0000, true), SLOW);
        // $00:2100 — PPU register, FAST.
        assert_eq!(speed(0x00_2100, true), FAST);
        // $00:4100 — old joypad, JOYPAD.
        assert_eq!(speed(0x00_4100, true), JOYPAD);
        // $00:4300 — DMA register, FAST.
        assert_eq!(speed(0x00_4300, true), FAST);
        // $00:8000 — ROM $00:8000 FastROM: still SLOW (bit 0 of fast ROM only
        // selects banks >= $80).
        assert_eq!(speed(0x00_8000, true), SLOW);
        // $80:8000 — ROM, FastROM.
        assert_eq!(speed(0x80_8000, true), FAST);
        assert_eq!(speed(0x80_8000, false), SLOW);
        // $7E:0000 — WRAM bank 0, SLOW.
        assert_eq!(speed(0x7E_0000, true), SLOW);
        // $C0:0000 — a bank from $C0 up, FastROM.
        assert_eq!(speed(0xC0_0000, true), FAST);
        assert_eq!(speed(0xC0_0000, false), SLOW);
    }
}
