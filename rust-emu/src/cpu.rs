//! A 65816 CPU, instruction by instruction, cycle-exact in native mode.
//!
//! Direct port of `dampf.emu.Cpu65816`. Every memory access and every internal
//! cycle goes through the [`Bus`], in the number the W65C816S data sheet gives.
//! Validated against the SingleStepTests suite in Java; the Rust port passes a
//! growing subset.
//!
//! Emulation mode is only modelled as far as starting a program needs it (the
//! CPU starts in emulation mode; dampf's runtime switches to native mode with
//! its third instruction): `m` and `xf` are forced to 8 bit and the stack
//! stays in page 1. Its special cases (6502 page wrapping, the B flag,
//! emulation-mode interrupt vectors) are not modelled and not validated.

use crate::bus::{Bus, master_cycles};

/// Count of CPU cycles above each interrupt depth (parallels Java's
/// `cyclesAbove[]` / `masterAbove[]`). Kept small since dampf never nests
/// deeper than this.
pub const DEPTH_LIMIT: usize = 8;

/// A 65816 CPU with its full state. Mirrors `dampf.emu.Cpu65816`'s public
/// fields; accessed directly in tests as Java's test harness does.
pub struct Cpu65816 {
    pub a: u16,
    pub x: u16,
    pub y: u16,
    pub s: u16,
    pub d: u16,
    pub dbr: u8,
    pub pbr: u8,
    pub pc: u16,
    pub e: bool,
    pub n: bool,
    pub v: bool,
    /// 8-bit accumulator.
    pub m: bool,
    /// 8-bit index registers.
    pub xf: bool,
    /// Decimal mode.
    pub dec: bool,
    pub i: bool,
    pub z: bool,
    pub c: bool,
    /// STP executed (the CPU does nothing more until a reset).
    pub stopped: bool,

    /// CPU cycles so far.
    pub cycles: u64,
    /// Of those, memory accesses (the rest are internal cycles).
    pub accesses: u64,
    /// How many interrupts the CPU is in.
    pub depth: usize,
    pub cycles_above: [u64; DEPTH_LIMIT],
    /// Master cycles so far, each access at the speed of its address and each
    /// internal operation at 6. DRAM refresh and DMA are not counted.
    pub master: u64,
    pub master_above: [u64; DEPTH_LIMIT],
    pub interrupt_master_start: u64,
    pub interrupt_start: u64,
    pub interrupt_return: u32,
    pub interrupts: u64,

    // Effective address of the current instruction; ea0: bank 0, wraps there.
    ea: u32,
    ea0: bool,
}

impl Cpu65816 {
    pub fn new() -> Self {
        Self {
            a: 0,
            x: 0,
            y: 0,
            s: 0,
            d: 0,
            dbr: 0,
            pbr: 0,
            pc: 0,
            e: true,
            n: false,
            v: false,
            m: true,
            xf: true,
            dec: false,
            i: false,
            z: false,
            c: false,
            stopped: false,
            cycles: 0,
            accesses: 0,
            depth: 0,
            cycles_above: [0; DEPTH_LIMIT],
            master: 0,
            master_above: [0; DEPTH_LIMIT],
            interrupt_master_start: 0,
            interrupt_start: 0,
            interrupt_return: 0,
            interrupts: 0,
            ea: 0,
            ea0: false,
        }
    }

    /// Power-on or reset: emulation mode, then the reset vector at `$00:FFFC`.
    pub fn reset<B: Bus>(&mut self, bus: &mut B) {
        self.e = true;
        self.m = true;
        self.xf = true;
        self.i = true;
        self.dec = false;
        self.d = 0;
        self.dbr = 0;
        self.pbr = 0;
        self.s = 0x01FF;
        self.x &= 0xFF;
        self.y &= 0xFF;
        self.stopped = false;
        self.depth = 0;
        let lo = bus.read(0xFFFC) as u16;
        let hi = bus.read(0xFFFD) as u16;
        self.pc = lo | (hi << 8);
    }

    pub fn p(&self) -> u8 {
        (if self.n { 0x80 } else { 0 })
            | (if self.v { 0x40 } else { 0 })
            | (if self.m { 0x20 } else { 0 })
            | (if self.xf { 0x10 } else { 0 })
            | (if self.dec { 0x08 } else { 0 })
            | (if self.i { 0x04 } else { 0 })
            | (if self.z { 0x02 } else { 0 })
            | (if self.c { 0x01 } else { 0 })
    }

    pub fn set_p(&mut self, p: u8) {
        self.n = p & 0x80 != 0;
        self.v = p & 0x40 != 0;
        self.m = p & 0x20 != 0;
        self.xf = p & 0x10 != 0;
        self.dec = p & 0x08 != 0;
        self.i = p & 0x04 != 0;
        self.z = p & 0x02 != 0;
        self.c = p & 0x01 != 0;
        self.fix_widths();
    }

    fn fix_widths(&mut self) {
        if self.e {
            self.m = true;
            self.xf = true;
            self.s = 0x0100 | (self.s & 0xFF);
        }
        if self.xf {
            self.x &= 0xFF;
            self.y &= 0xFF;
        }
    }

    // ---------------------------------------------------------------- bus cycles

    fn rd<B: Bus>(&mut self, bus: &mut B, address: u32) -> u8 {
        let a = address & 0xFF_FFFF;
        self.cycle(bus.speed(a));
        self.accesses += 1;
        bus.read(a)
    }

    fn wr<B: Bus>(&mut self, bus: &mut B, address: u32, value: u8) {
        let a = address & 0xFF_FFFF;
        self.cycle(bus.speed(a));
        self.accesses += 1;
        bus.write(a, value);
    }

    fn io<B: Bus>(&mut self, bus: &mut B) {
        self.cycle(master_cycles::IO);
        bus.idle();
    }

    fn cycle(&mut self, master_cycles: u32) {
        self.cycles += 1;
        self.master += master_cycles as u64;
        for k in 0..self.depth.min(DEPTH_LIMIT) {
            self.cycles_above[k] += 1;
            self.master_above[k] += master_cycles as u64;
        }
    }

    // ---------------------------------------------------------------- fetch

    fn fetch<B: Bus>(&mut self, bus: &mut B) -> u8 {
        let v = self.rd(bus, (self.pbr as u32) << 16 | self.pc as u32);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    fn fetch16<B: Bus>(&mut self, bus: &mut B) -> u16 {
        let lo = self.fetch(bus) as u16;
        let hi = self.fetch(bus) as u16;
        lo | (hi << 8)
    }

    #[allow(dead_code)]
    fn fetch24<B: Bus>(&mut self, bus: &mut B) -> u32 {
        let lo = self.fetch(bus) as u32;
        let mid = self.fetch(bus) as u32;
        let hi = self.fetch(bus) as u32;
        lo | (mid << 8) | (hi << 16)
    }

    // ---------------------------------------------------------------- effective-address helpers

    #[allow(dead_code)]
    fn next_ea(&self, address: u32) -> u32 {
        if self.ea0 {
            (address + 1) & 0xFFFF
        } else {
            (address + 1) & 0xFF_FFFF
        }
    }

    fn write_data<B: Bus>(&mut self, bus: &mut B, value: u16, wide: bool) {
        let ea = self.ea;
        self.wr(bus, ea, value as u8);
        if wide {
            let next = self.next_ea(ea);
            self.wr(bus, next, (value >> 8) as u8);
        }
    }

    // ---------------------------------------------------------------- addressing modes

    fn abs<B: Bus>(&mut self, bus: &mut B) {
        let off = self.fetch16(bus) as u32;
        self.ea = (self.dbr as u32) << 16 | off;
        self.ea0 = false;
    }

    // ---------------------------------------------------------------- flags and arithmetic

    fn nz(&mut self, value: u16, wide: bool) {
        if wide {
            self.z = value == 0;
            self.n = value & 0x8000 != 0;
        } else {
            self.z = (value & 0xFF) == 0;
            self.n = value & 0x80 != 0;
        }
    }

    fn set_a(&mut self, value: u16) {
        self.a = if self.m {
            (self.a & 0xFF00) | (value & 0xFF)
        } else {
            value
        };
    }

    // ---------------------------------------------------------------- stack

    #[allow(dead_code)]
    fn push<B: Bus>(&mut self, bus: &mut B, value: u8) {
        let sp = self.s as u32;
        self.wr(bus, sp, value);
        self.s = if self.e {
            0x0100 | (self.s.wrapping_sub(1) & 0xFF)
        } else {
            self.s.wrapping_sub(1)
        };
    }

    #[allow(dead_code)]
    fn pull<B: Bus>(&mut self, bus: &mut B) -> u8 {
        self.s = if self.e {
            0x0100 | (self.s.wrapping_add(1) & 0xFF)
        } else {
            self.s.wrapping_add(1)
        };
        self.rd(bus, self.s as u32)
    }

    #[allow(dead_code)]
    fn push16<B: Bus>(&mut self, bus: &mut B, value: u16) {
        self.push(bus, (value >> 8) as u8);
        self.push(bus, value as u8);
    }

    #[allow(dead_code)]
    fn pull16<B: Bus>(&mut self, bus: &mut B) -> u16 {
        let lo = self.pull(bus) as u16;
        let hi = self.pull(bus) as u16;
        lo | (hi << 8)
    }

    // ---------------------------------------------------------------- branches, loads

    fn branch<B: Bus>(&mut self, bus: &mut B, condition: bool) {
        let offset = self.fetch(bus) as i8 as i32;
        if condition {
            self.io(bus);
            let target = ((self.pc as i32).wrapping_add(offset) & 0xFFFF) as u16;
            if self.e && ((target ^ self.pc) & 0xFF00) != 0 {
                self.io(bus);
            }
            self.pc = target;
        }
    }

    fn load_index(&mut self, is_x: bool, value: u16) {
        if is_x {
            self.x = value;
        } else {
            self.y = value;
        }
        self.nz(value, !self.xf);
    }

    // ---------------------------------------------------------------- dispatch

    /// Executes one instruction.
    pub fn step<B: Bus>(&mut self, bus: &mut B) {
        if self.stopped {
            self.io(bus);
            return;
        }
        let op = self.fetch(bus);
        let wide_a = !self.m;
        let wide_x = !self.xf;
        match op {
            // --- loads (immediate)
            0xA9 => {
                let v = if wide_a { self.fetch16(bus) } else { self.fetch(bus) as u16 };
                self.set_a(v);
                self.nz(self.a, wide_a);
            }
            0xA2 => {
                let v = if wide_x { self.fetch16(bus) } else { self.fetch(bus) as u16 };
                self.load_index(true, v);
            }
            0xA0 => {
                let v = if wide_x { self.fetch16(bus) } else { self.fetch(bus) as u16 };
                self.load_index(false, v);
            }

            // --- stores (absolute)
            0x8D => {
                self.abs(bus);
                self.write_data(bus, self.a, wide_a);
            }
            0x8E => {
                self.abs(bus);
                self.write_data(bus, self.x, wide_x);
            }
            0x8C => {
                self.abs(bus);
                self.write_data(bus, self.y, wide_x);
            }
            0x9C => {
                self.abs(bus);
                self.write_data(bus, 0, wide_a);
            }

            // --- jumps and branches
            0x4C => self.pc = self.fetch16(bus),
            0x80 => self.branch(bus, true),
            0x10 => {
                let cond = !self.n;
                self.branch(bus, cond);
            }
            0x30 => {
                let cond = self.n;
                self.branch(bus, cond);
            }
            0x50 => {
                let cond = !self.v;
                self.branch(bus, cond);
            }
            0x70 => {
                let cond = self.v;
                self.branch(bus, cond);
            }
            0x90 => {
                let cond = !self.c;
                self.branch(bus, cond);
            }
            0xB0 => {
                let cond = self.c;
                self.branch(bus, cond);
            }
            0xD0 => {
                let cond = !self.z;
                self.branch(bus, cond);
            }
            0xF0 => {
                let cond = self.z;
                self.branch(bus, cond);
            }

            // --- flags and modes
            0x18 => { self.io(bus); self.c = false; }
            0x38 => { self.io(bus); self.c = true; }
            0x58 => { self.io(bus); self.i = false; }
            0x78 => { self.io(bus); self.i = true; }
            0xB8 => { self.io(bus); self.v = false; }
            0xD8 => { self.io(bus); self.dec = false; }
            0xF8 => { self.io(bus); self.dec = true; }
            0xC2 => {
                let mask = self.fetch(bus);
                self.io(bus);
                let p = self.p() & !mask;
                self.set_p(p);
            }
            0xE2 => {
                let mask = self.fetch(bus);
                self.io(bus);
                let p = self.p() | mask;
                self.set_p(p);
            }
            0xFB => {
                self.io(bus);
                let carry = self.c;
                self.c = self.e;
                self.e = carry;
                self.fix_widths();
            }

            // --- transfers
            0xAA => {
                self.io(bus);
                self.x = if wide_x { self.a } else { self.a & 0xFF };
                self.nz(self.x, wide_x);
            }
            0xA8 => {
                self.io(bus);
                self.y = if wide_x { self.a } else { self.a & 0xFF };
                self.nz(self.y, wide_x);
            }
            0x8A => {
                self.io(bus);
                self.set_a(self.x);
                self.nz(self.a, wide_a);
            }
            0x98 => {
                self.io(bus);
                self.set_a(self.y);
                self.nz(self.a, wide_a);
            }
            0xBA => {
                self.io(bus);
                self.x = if wide_x { self.s } else { self.s & 0xFF };
                self.nz(self.x, wide_x);
            }
            0x9A => {
                self.io(bus);
                self.s = if self.e { 0x0100 | (self.x & 0xFF) } else { self.x };
            }

            // --- index inc/dec
            0xE8 => {
                self.io(bus);
                self.x = self.x.wrapping_add(1) & if wide_x { 0xFFFF } else { 0xFF };
                self.nz(self.x, wide_x);
            }
            0xC8 => {
                self.io(bus);
                self.y = self.y.wrapping_add(1) & if wide_x { 0xFFFF } else { 0xFF };
                self.nz(self.y, wide_x);
            }
            0xCA => {
                self.io(bus);
                self.x = self.x.wrapping_sub(1) & if wide_x { 0xFFFF } else { 0xFF };
                self.nz(self.x, wide_x);
            }
            0x88 => {
                self.io(bus);
                self.y = self.y.wrapping_sub(1) & if wide_x { 0xFFFF } else { 0xFF };
                self.nz(self.y, wide_x);
            }

            // --- misc
            0xEA => self.io(bus),
            0xDB => {
                self.io(bus);
                self.io(bus);
                self.stopped = true;
            }

            _ => panic!(
                "opcode {op:02X} not implemented (PBR:PC = {:02X}:{:04X})",
                self.pbr,
                self.pc.wrapping_sub(1)
            ),
        }
    }

    /// Runs steps until [`Self::stopped`] or the CPU exceeds `cycle_budget`
    /// master cycles. Returns the number of instructions executed.
    pub fn run<B: Bus>(&mut self, bus: &mut B, cycle_budget: u64) -> u64 {
        let start = self.master;
        let mut instructions = 0;
        while !self.stopped && self.master.saturating_sub(start) < cycle_budget {
            self.step(bus);
            instructions += 1;
        }
        instructions
    }
}

impl Default for Cpu65816 {
    fn default() -> Self {
        Self::new()
    }
}

