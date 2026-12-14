//! A 65816 CPU, instruction by instruction, cycle-exact in native mode.
//!
//! Direct port of `dampf.emu.Cpu65816`. Every memory access and every internal
//! cycle goes through the [`Bus`], in the number the W65C816S data sheet gives.
//! Validated against the SingleStepTests suite in native mode, as Java's is
//! (`tests/single_step.rs`). WAI does not wait.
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

    // ---------------------------------------------------------------- fetch and data

    fn fetch<B: Bus>(&mut self, bus: &mut B) -> u16 {
        let v = self.rd(bus, u32::from(self.pbr) << 16 | u32::from(self.pc));
        self.pc = self.pc.wrapping_add(1);
        u16::from(v)
    }

    fn fetch16<B: Bus>(&mut self, bus: &mut B) -> u16 {
        let lo = self.fetch(bus);
        lo | self.fetch(bus) << 8
    }

    fn fetch24<B: Bus>(&mut self, bus: &mut B) -> u32 {
        let lo = u32::from(self.fetch16(bus));
        lo | u32::from(self.fetch(bus)) << 16
    }

    /// The operand of an immediate instruction, one byte or two.
    fn immediate<B: Bus>(&mut self, bus: &mut B, wide: bool) -> u16 {
        if wide { self.fetch16(bus) } else { self.fetch(bus) }
    }

    fn read_data<B: Bus>(&mut self, bus: &mut B, ea: Ea, wide: bool) -> u16 {
        let lo = u16::from(self.rd(bus, ea.at));
        if wide { lo | u16::from(self.rd(bus, ea.next())) << 8 } else { lo }
    }

    fn write_data<B: Bus>(&mut self, bus: &mut B, ea: Ea, value: u16, wide: bool) {
        self.wr(bus, ea.at, value as u8);
        if wide {
            self.wr(bus, ea.next(), (value >> 8) as u8);
        }
    }

    // ---------------------------------------------------------------- addressing modes

    fn in_data_bank(&self, offset: u16) -> u32 {
        u32::from(self.dbr) << 16 | u32::from(offset)
    }

    fn dp<B: Bus>(&mut self, bus: &mut B) -> Ea {
        let op = self.fetch(bus);
        if self.d & 0xFF != 0 {
            self.io(bus);
        }
        Ea::bank0(self.d.wrapping_add(op))
    }

    fn dp_indexed<B: Bus>(&mut self, bus: &mut B, index: u16) -> Ea {
        let ea = self.dp(bus);
        self.io(bus);
        Ea::bank0((ea.at as u16).wrapping_add(index))
    }

    /// A 16-bit pointer at an address.
    fn pointer16<B: Bus>(&mut self, bus: &mut B, ea: Ea) -> u16 {
        self.read_data(bus, ea, true)
    }

    /// A 24-bit pointer at an address in bank 0.
    fn pointer24<B: Bus>(&mut self, bus: &mut B, ea: Ea) -> u32 {
        let low = u32::from(self.pointer16(bus, ea));
        low | u32::from(self.rd(bus, (ea.at + 2) & 0xFFFF)) << 16
    }

    fn dp_indirect<B: Bus>(&mut self, bus: &mut B) -> Ea {
        let place = self.dp(bus);
        let pointer = self.pointer16(bus, place);
        Ea::long(self.in_data_bank(pointer))
    }

    fn dp_indirect_long<B: Bus>(&mut self, bus: &mut B) -> Ea {
        let place = self.dp(bus);
        Ea::long(self.pointer24(bus, place))
    }

    fn dp_indirect_y<B: Bus>(&mut self, bus: &mut B, write: bool) -> Ea {
        let base = self.dp_indirect(bus).at;
        self.indexed(bus, base, self.y, write)
    }

    fn dp_x_indirect<B: Bus>(&mut self, bus: &mut B) -> Ea {
        let place = self.dp_indexed(bus, self.x);
        let pointer = self.pointer16(bus, place);
        Ea::long(self.in_data_bank(pointer))
    }

    fn abs<B: Bus>(&mut self, bus: &mut B) -> Ea {
        let offset = self.fetch16(bus);
        Ea::long(self.in_data_bank(offset))
    }

    fn abs_indexed<B: Bus>(&mut self, bus: &mut B, index: u16, write: bool) -> Ea {
        let base = self.abs(bus).at;
        self.indexed(bus, base, index, write)
    }

    /// An indexed address, with the extra cycle of a write, of 16-bit index registers, and of an
    /// index that leaves the page.
    fn indexed<B: Bus>(&mut self, bus: &mut B, base: u32, index: u16, write: bool) -> Ea {
        let ea = Ea::long(base + u32::from(index));
        if write || !self.xf || (base ^ ea.at) & 0xFF_FF00 != 0 {
            self.io(bus);
        }
        ea
    }

    fn stack_relative<B: Bus>(&mut self, bus: &mut B) -> Ea {
        let op = self.fetch(bus);
        self.io(bus);
        Ea::bank0(self.s.wrapping_add(op))
    }

    fn stack_relative_indirect_y<B: Bus>(&mut self, bus: &mut B) -> Ea {
        let place = self.stack_relative(bus);
        let pointer = self.pointer16(bus, place);
        self.io(bus);
        Ea::long(self.in_data_bank(pointer) + u32::from(self.y))
    }

    // ---------------------------------------------------------------- flags and arithmetic

    fn nz(&mut self, value: u16, wide: bool) {
        let value = if wide { value } else { value << 8 };
        self.z = value == 0;
        self.n = value & 0x8000 != 0;
    }

    fn set_a(&mut self, value: u16) {
        self.a = if self.m { self.a & 0xFF00 | value & 0xFF } else { value };
    }

    fn set_x(&mut self, value: u16) {
        self.x = value & mask(!self.xf);
        self.nz(self.x, !self.xf);
    }

    fn set_y(&mut self, value: u16) {
        self.y = value & mask(!self.xf);
        self.nz(self.y, !self.xf);
    }

    /// ADC, and SBC as ADC of the complement, in binary and in decimal: digit by digit there, each
    /// corrected before the next one, and V from the sum before the last digit's correction.
    fn add(&mut self, data: u16, wide: bool, subtract: bool) {
        let data = if subtract { !data & mask(wide) } else { data };
        let (acc, data) = (i32::from(self.a & mask(wide)), i32::from(data));
        let top_digit = if wide { 12 } else { 4 };
        let carry = i32::from(self.c);
        let mut result;
        if self.dec {
            let correct = |sum: i32, digit: i32| {
                let full = (0x10 << digit) - 1; // the largest sum without a carry out of this digit
                if subtract {
                    if sum <= full { sum - (0x6 << digit) } else { sum }
                } else if sum > full - (0x6 << digit) {
                    sum + (0x6 << digit)
                } else {
                    sum
                }
            };
            result = (acc & 0xF) + (data & 0xF) + carry;
            for digit in (4..=top_digit).step_by(4) {
                result = correct(result, digit - 4);
                let below = (1 << digit) - 1;
                let carry = if result > below { 1 << digit } else { 0 };
                result = (acc & (0xF << digit)) + (data & (0xF << digit)) + carry + (result & below);
            }
            self.v = overflows(acc, data, result, wide);
            result = correct(result, top_digit);
        } else {
            result = acc + data + carry;
            self.v = overflows(acc, data, result, wide);
        }
        self.c = result > i32::from(mask(wide));
        self.nz(result as u16, wide);
        self.set_a(result as u16);
    }

    fn compare(&mut self, reg: u16, data: u16, wide: bool) {
        let (reg, data) = (reg & mask(wide), data & mask(wide));
        self.c = reg >= data;
        self.nz(reg.wrapping_sub(data), wide);
    }

    fn bit(&mut self, value: u16, wide: bool) {
        self.z = self.a & value & mask(wide) == 0;
        self.n = value & if wide { 0x8000 } else { 0x80 } != 0;
        self.v = value & if wide { 0x4000 } else { 0x40 } != 0;
    }

    /// ORA AND EOR ADC STA LDA CMP SBC, which share their addressing modes: the operation is in the
    /// opcode's top three bits. False for an opcode of another kind.
    fn group1<B: Bus>(&mut self, bus: &mut B, op: u8) -> bool {
        let wide = !self.m;
        let write = op >> 5 == 4;
        let ea = match op & 0x1F {
            0x09 if op != 0x89 => {
                let value = self.immediate(bus, wide);
                self.group1_apply(op >> 5, value, wide);
                return true;
            }
            0x01 => self.dp_x_indirect(bus),
            0x03 => self.stack_relative(bus),
            0x05 => self.dp(bus),
            0x07 => self.dp_indirect_long(bus),
            0x0D => self.abs(bus),
            0x0F => Ea::long(self.fetch24(bus)),
            0x11 => self.dp_indirect_y(bus, write),
            0x12 => self.dp_indirect(bus),
            0x13 => self.stack_relative_indirect_y(bus),
            0x15 => self.dp_indexed(bus, self.x),
            0x17 => Ea::long(self.dp_indirect_long(bus).at + u32::from(self.y)),
            0x19 => self.abs_indexed(bus, self.y, write),
            0x1D => self.abs_indexed(bus, self.x, write),
            0x1F => Ea::long(self.fetch24(bus) + u32::from(self.x)),
            _ => return false,
        };
        if write {
            self.write_data(bus, ea, self.a, wide);
        } else {
            let value = self.read_data(bus, ea, wide);
            self.group1_apply(op >> 5, value, wide);
        }
        true
    }

    fn group1_apply(&mut self, operation: u8, value: u16, wide: bool) {
        match operation {
            0 => self.set_a(self.a | value),
            1 => self.set_a(self.a & value),
            2 => self.set_a(self.a ^ value),
            3 => return self.add(value, wide, false),
            5 => self.set_a(value),
            6 => return self.compare(self.a, value, wide),
            _ => return self.add(value, wide, true),
        }
        self.nz(self.a, wide);
    }

    // ---------------------------------------------------------------- read-modify-write

    fn rmw<B: Bus>(&mut self, bus: &mut B, ea: Ea, f: Modify) {
        let wide = !self.m;
        let value = self.read_data(bus, ea, wide);
        self.io(bus);
        let r = f(self, value, wide);
        if wide {
            self.wr(bus, ea.next(), (r >> 8) as u8);
        }
        self.wr(bus, ea.at, r as u8);
    }

    fn accumulator<B: Bus>(&mut self, bus: &mut B, f: Modify) {
        self.io(bus);
        let wide = !self.m;
        let r = f(self, self.a & mask(wide), wide);
        self.set_a(r);
    }

    fn asl(&mut self, value: u16, wide: bool) -> u16 {
        self.c = false;
        self.rol(value, wide)
    }

    fn lsr(&mut self, value: u16, wide: bool) -> u16 {
        self.c = false;
        self.ror(value, wide)
    }

    fn rol(&mut self, value: u16, wide: bool) -> u16 {
        let carry = u16::from(self.c);
        self.c = value & top(wide) != 0;
        let r = (value << 1 | carry) & mask(wide);
        self.nz(r, wide);
        r
    }

    fn ror(&mut self, value: u16, wide: bool) -> u16 {
        let carry = if self.c { top(wide) } else { 0 };
        self.c = value & 1 != 0;
        let r = value >> 1 | carry;
        self.nz(r, wide);
        r
    }

    fn inc(&mut self, value: u16, wide: bool) -> u16 {
        let r = value.wrapping_add(1) & mask(wide);
        self.nz(r, wide);
        r
    }

    fn decr(&mut self, value: u16, wide: bool) -> u16 {
        let r = value.wrapping_sub(1) & mask(wide);
        self.nz(r, wide);
        r
    }

    fn tsb(&mut self, value: u16, wide: bool) -> u16 {
        let acc = self.a & mask(wide);
        self.z = acc & value == 0;
        value | acc
    }

    fn trb(&mut self, value: u16, wide: bool) -> u16 {
        let acc = self.a & mask(wide);
        self.z = acc & value == 0;
        value & !acc
    }

    // ---------------------------------------------------------------- stack

    fn push<B: Bus>(&mut self, bus: &mut B, value: u8) {
        self.wr(bus, u32::from(self.s), value);
        self.set_s(self.s.wrapping_sub(1));
    }

    fn pull<B: Bus>(&mut self, bus: &mut B) -> u8 {
        self.set_s(self.s.wrapping_add(1));
        self.rd(bus, u32::from(self.s))
    }

    /// The stack stays in page 1 in emulation mode.
    fn set_s(&mut self, s: u16) {
        self.s = if self.e { 0x0100 | s & 0xFF } else { s };
    }

    fn push16<B: Bus>(&mut self, bus: &mut B, value: u16) {
        self.push(bus, (value >> 8) as u8);
        self.push(bus, value as u8);
    }

    fn pull16<B: Bus>(&mut self, bus: &mut B) -> u16 {
        let lo = u16::from(self.pull(bus));
        lo | u16::from(self.pull(bus)) << 8
    }

    /// PHA, PHX, PHY.
    fn push_register<B: Bus>(&mut self, bus: &mut B, value: u16, wide: bool) {
        self.io(bus);
        if wide { self.push16(bus, value) } else { self.push(bus, value as u8) }
    }

    /// PLA, PLX, PLY.
    fn pull_register<B: Bus>(&mut self, bus: &mut B, wide: bool) -> u16 {
        self.io(bus);
        self.io(bus);
        if wide { self.pull16(bus) } else { u16::from(self.pull(bus)) }
    }

    // ---------------------------------------------------------------- jumps

    fn branch<B: Bus>(&mut self, bus: &mut B, condition: bool) {
        let offset = self.fetch(bus) as u8 as i8;
        if condition {
            self.io(bus);
            let target = self.pc.wrapping_add_signed(i16::from(offset));
            if self.e && (target ^ self.pc) & 0xFF00 != 0 {
                self.io(bus);
            }
            self.pc = target;
        }
    }

    /// Where the pointer at `base` + X in the program bank points (JMP and JSR (abs,X)).
    fn indexed_pointer<B: Bus>(&mut self, bus: &mut B, base: u16) -> u16 {
        let at = |index: u16| u32::from(self.pbr) << 16 | u32::from(index);
        let (low, high) = (at(base.wrapping_add(self.x)), at(base.wrapping_add(self.x).wrapping_add(1)));
        let lo = u16::from(self.rd(bus, low));
        lo | u16::from(self.rd(bus, high)) << 8
    }

    /// Takes an interrupt in native mode, as the W65C816S does between two instructions: two
    /// internal cycles (the first reads at PC), PBR, PC and P pushed, I set, D cleared, then the
    /// 16-bit vector in bank 0: 8 cycles.
    pub fn interrupt<B: Bus>(&mut self, bus: &mut B, vector: u16) {
        self.interrupt_start = self.cycles;
        self.interrupt_master_start = self.master;
        self.interrupt_return = u32::from(self.pbr) << 16 | u32::from(self.pc);
        self.interrupts += 1;
        self.depth = (self.depth + 1).min(DEPTH_LIMIT);
        self.stopped = false;
        self.rd(bus, self.interrupt_return);
        self.io(bus);
        self.enter_handler(bus, vector);
    }

    fn enter_handler<B: Bus>(&mut self, bus: &mut B, vector: u16) {
        if !self.e {
            self.push(bus, self.pbr);
        }
        self.push16(bus, self.pc);
        self.push(bus, self.p());
        self.i = true;
        self.dec = false;
        self.pbr = 0;
        self.pc = self.pointer16(bus, Ea::bank0(vector));
    }

    // ---------------------------------------------------------------- the instructions

    /// Executes one instruction.
    pub fn step<B: Bus>(&mut self, bus: &mut B) {
        if self.stopped {
            self.io(bus);
            return;
        }
        let op = self.fetch(bus) as u8;
        if self.group1(bus, op) {
            return;
        }
        let wide_a = !self.m;
        let wide_x = !self.xf;
        match op {
            // --- shifts, INC, DEC, TSB, TRB
            0x0A => self.accumulator(bus, Self::asl),
            0x2A => self.accumulator(bus, Self::rol),
            0x4A => self.accumulator(bus, Self::lsr),
            0x6A => self.accumulator(bus, Self::ror),
            0x1A => self.accumulator(bus, Self::inc),
            0x3A => self.accumulator(bus, Self::decr),
            0x06 | 0x0E | 0x16 | 0x1E => self.modify(bus, op, Self::asl),
            0x26 | 0x2E | 0x36 | 0x3E => self.modify(bus, op, Self::rol),
            0x46 | 0x4E | 0x56 | 0x5E => self.modify(bus, op, Self::lsr),
            0x66 | 0x6E | 0x76 | 0x7E => self.modify(bus, op, Self::ror),
            0xC6 | 0xCE | 0xD6 | 0xDE => self.modify(bus, op, Self::decr),
            0xE6 | 0xEE | 0xF6 | 0xFE => self.modify(bus, op, Self::inc),
            0x04 => { let ea = self.dp(bus); self.rmw(bus, ea, Self::tsb) }
            0x0C => { let ea = self.abs(bus); self.rmw(bus, ea, Self::tsb) }
            0x14 => { let ea = self.dp(bus); self.rmw(bus, ea, Self::trb) }
            0x1C => { let ea = self.abs(bus); self.rmw(bus, ea, Self::trb) }

            // --- BIT, STZ
            0x89 => {
                let value = self.immediate(bus, wide_a);
                self.z = self.a & value & mask(wide_a) == 0;
            }
            0x24 => { let ea = self.dp(bus); self.bit_at(bus, ea) }
            0x2C => { let ea = self.abs(bus); self.bit_at(bus, ea) }
            0x34 => { let ea = self.dp_indexed(bus, self.x); self.bit_at(bus, ea) }
            0x3C => { let ea = self.abs_indexed(bus, self.x, false); self.bit_at(bus, ea) }
            0x64 => { let ea = self.dp(bus); self.write_data(bus, ea, 0, wide_a) }
            0x74 => { let ea = self.dp_indexed(bus, self.x); self.write_data(bus, ea, 0, wide_a) }
            0x9C => { let ea = self.abs(bus); self.write_data(bus, ea, 0, wide_a) }
            0x9E => { let ea = self.abs_indexed(bus, self.x, true); self.write_data(bus, ea, 0, wide_a) }

            // --- X and Y
            0xA2 => { let v = self.immediate(bus, wide_x); self.set_x(v) }
            0xA6 => { let ea = self.dp(bus); self.load_x(bus, ea) }
            0xAE => { let ea = self.abs(bus); self.load_x(bus, ea) }
            0xB6 => { let ea = self.dp_indexed(bus, self.y); self.load_x(bus, ea) }
            0xBE => { let ea = self.abs_indexed(bus, self.y, false); self.load_x(bus, ea) }
            0xA0 => { let v = self.immediate(bus, wide_x); self.set_y(v) }
            0xA4 => { let ea = self.dp(bus); self.load_y(bus, ea) }
            0xAC => { let ea = self.abs(bus); self.load_y(bus, ea) }
            0xB4 => { let ea = self.dp_indexed(bus, self.x); self.load_y(bus, ea) }
            0xBC => { let ea = self.abs_indexed(bus, self.x, false); self.load_y(bus, ea) }
            0x86 => { let ea = self.dp(bus); self.write_data(bus, ea, self.x, wide_x) }
            0x8E => { let ea = self.abs(bus); self.write_data(bus, ea, self.x, wide_x) }
            0x96 => { let ea = self.dp_indexed(bus, self.y); self.write_data(bus, ea, self.x, wide_x) }
            0x84 => { let ea = self.dp(bus); self.write_data(bus, ea, self.y, wide_x) }
            0x8C => { let ea = self.abs(bus); self.write_data(bus, ea, self.y, wide_x) }
            0x94 => { let ea = self.dp_indexed(bus, self.x); self.write_data(bus, ea, self.y, wide_x) }
            0xE0 => { let v = self.immediate(bus, wide_x); self.compare(self.x, v, wide_x) }
            0xE4 => { let ea = self.dp(bus); let v = self.read_data(bus, ea, wide_x); self.compare(self.x, v, wide_x) }
            0xEC => { let ea = self.abs(bus); let v = self.read_data(bus, ea, wide_x); self.compare(self.x, v, wide_x) }
            0xC0 => { let v = self.immediate(bus, wide_x); self.compare(self.y, v, wide_x) }
            0xC4 => { let ea = self.dp(bus); let v = self.read_data(bus, ea, wide_x); self.compare(self.y, v, wide_x) }
            0xCC => { let ea = self.abs(bus); let v = self.read_data(bus, ea, wide_x); self.compare(self.y, v, wide_x) }
            0xE8 => { self.io(bus); self.set_x(self.x.wrapping_add(1)) }
            0xC8 => { self.io(bus); self.set_y(self.y.wrapping_add(1)) }
            0xCA => { self.io(bus); self.set_x(self.x.wrapping_sub(1)) }
            0x88 => { self.io(bus); self.set_y(self.y.wrapping_sub(1)) }

            // --- branches and jumps
            0x10 => self.branch(bus, !self.n),
            0x30 => self.branch(bus, self.n),
            0x50 => self.branch(bus, !self.v),
            0x70 => self.branch(bus, self.v),
            0x90 => self.branch(bus, !self.c),
            0xB0 => self.branch(bus, self.c),
            0xD0 => self.branch(bus, !self.z),
            0xF0 => self.branch(bus, self.z),
            0x80 => self.branch(bus, true),
            0x82 => {
                let offset = self.fetch16(bus);
                self.io(bus);
                self.pc = self.pc.wrapping_add(offset);
            }
            0x4C => self.pc = self.fetch16(bus),
            0x5C => { let target = self.fetch24(bus); self.jump_long(target) }
            0x6C => {
                let place = Ea::bank0(self.fetch16(bus));
                self.pc = self.pointer16(bus, place);
            }
            0x7C => {
                let base = self.fetch16(bus);
                self.io(bus);
                self.pc = self.indexed_pointer(bus, base);
            }
            0xDC => {
                let place = Ea::bank0(self.fetch16(bus));
                let target = self.pointer24(bus, place);
                self.jump_long(target);
            }
            0x20 => {
                let target = self.fetch16(bus);
                self.io(bus);
                self.push16(bus, self.pc.wrapping_sub(1));
                self.pc = target;
            }
            0xFC => {
                let lo = self.fetch(bus);
                self.push16(bus, self.pc); // pc points at the high byte of the operand
                let hi = self.fetch(bus);
                self.io(bus);
                self.pc = self.indexed_pointer(bus, lo | hi << 8);
            }
            0x22 => {
                let target = self.fetch16(bus);
                self.push(bus, self.pbr);
                self.io(bus);
                let bank = self.fetch(bus);
                self.push16(bus, self.pc.wrapping_sub(1));
                self.pc = target;
                self.pbr = bank as u8;
            }
            0x60 => {
                self.io(bus);
                self.io(bus);
                self.pc = self.pull16(bus).wrapping_add(1);
                self.io(bus);
            }
            0x6B => {
                self.io(bus);
                self.io(bus);
                self.pc = self.pull16(bus).wrapping_add(1);
                self.pbr = self.pull(bus);
            }
            0x40 => {
                self.io(bus);
                self.io(bus);
                let p = self.pull(bus);
                self.set_p(p);
                self.pc = self.pull16(bus);
                if !self.e {
                    self.pbr = self.pull(bus);
                }
                self.depth = self.depth.saturating_sub(1);
            }
            0x00 | 0x02 => {
                self.fetch(bus); // signature byte
                let vector = match (self.e, op) {
                    (true, 0x00) => 0xFFFE,
                    (true, _) => 0xFFF4,
                    (false, 0x00) => 0xFFE6,
                    (false, _) => 0xFFE4,
                };
                self.enter_handler(bus, vector);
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
                let bits = self.fetch(bus) as u8;
                self.io(bus);
                self.set_p(self.p() & !bits);
            }
            0xE2 => {
                let bits = self.fetch(bus) as u8;
                self.io(bus);
                self.set_p(self.p() | bits);
            }
            0xFB => {
                self.io(bus);
                std::mem::swap(&mut self.c, &mut self.e);
                self.fix_widths();
            }

            // --- transfers
            0xAA => { self.io(bus); self.set_x(self.a) }
            0xA8 => { self.io(bus); self.set_y(self.a) }
            0x8A => { self.io(bus); self.set_a(self.x); self.nz(self.a, wide_a) }
            0x98 => { self.io(bus); self.set_a(self.y); self.nz(self.a, wide_a) }
            0x9B => { self.io(bus); self.set_y(self.x) }
            0xBB => { self.io(bus); self.set_x(self.y) }
            0xBA => { self.io(bus); self.set_x(self.s) }
            0x9A => { self.io(bus); self.set_s(self.x) }
            0x5B => { self.io(bus); self.d = self.a; self.nz(self.d, true) }
            0x7B => { self.io(bus); self.a = self.d; self.nz(self.a, true) }
            0x1B => { self.io(bus); self.set_s(self.a) }
            0x3B => { self.io(bus); self.a = self.s; self.nz(self.a, true) }
            0xEB => {
                self.io(bus);
                self.io(bus);
                self.a = self.a.swap_bytes();
                self.nz(self.a, false);
            }

            // --- stack
            0x48 => self.push_register(bus, self.a, wide_a),
            0xDA => self.push_register(bus, self.x, wide_x),
            0x5A => self.push_register(bus, self.y, wide_x),
            0x68 => { let v = self.pull_register(bus, wide_a); self.set_a(v); self.nz(v, wide_a) }
            0xFA => { let v = self.pull_register(bus, wide_x); self.set_x(v) }
            0x7A => { let v = self.pull_register(bus, wide_x); self.set_y(v) }
            0x08 => self.push_register(bus, u16::from(self.p()), false),
            0x8B => self.push_register(bus, u16::from(self.dbr), false),
            0x0B => self.push_register(bus, self.d, true),
            0x4B => self.push_register(bus, u16::from(self.pbr), false),
            0x28 => { let p = self.pull_register(bus, false); self.set_p(p as u8) }
            0xAB => { let v = self.pull_register(bus, false); self.dbr = v as u8; self.nz(v, false) }
            0x2B => { self.d = self.pull_register(bus, true); self.nz(self.d, true) }
            0xF4 => { let v = self.fetch16(bus); self.push16(bus, v) }
            0xD4 => { let place = self.dp(bus); let v = self.pointer16(bus, place); self.push16(bus, v) }
            0x62 => {
                let offset = self.fetch16(bus);
                self.io(bus);
                self.push16(bus, self.pc.wrapping_add(offset));
            }

            // --- block moves
            0x54 | 0x44 => {
                let dest = u32::from(self.fetch(bus));
                let src = u32::from(self.fetch(bus));
                self.dbr = dest as u8;
                let value = self.rd(bus, src << 16 | u32::from(self.x));
                self.wr(bus, dest << 16 | u32::from(self.y), value);
                self.io(bus);
                self.io(bus);
                let step = if op == 0x54 { 1 } else { u16::MAX };
                self.x = self.x.wrapping_add(step) & mask(wide_x);
                self.y = self.y.wrapping_add(step) & mask(wide_x);
                self.a = self.a.wrapping_sub(1);
                if self.a != 0xFFFF {
                    self.pc = self.pc.wrapping_sub(3); // repeat for the next byte
                }
            }

            // --- the rest
            0xEA => self.io(bus),
            0x42 => {
                // WDM: the second byte is skipped without a program read (VPA inactive)
                self.io(bus);
                self.pc = self.pc.wrapping_add(1);
            }
            0xDB => { self.io(bus); self.io(bus); self.stopped = true; }
            0xCB => { self.io(bus); self.io(bus); } // WAI does not wait
            _ => unreachable!("group1 has opcode {op:02X}"),
        }
    }

    /// ASL ROL LSR ROR DEC INC in memory, whose four addressing modes are in the opcode's low bits.
    fn modify<B: Bus>(&mut self, bus: &mut B, op: u8, f: Modify) {
        let ea = match op & 0x1F {
            0x06 => self.dp(bus),
            0x0E => self.abs(bus),
            0x16 => self.dp_indexed(bus, self.x),
            _ => self.abs_indexed(bus, self.x, true),
        };
        self.rmw(bus, ea, f);
    }

    fn bit_at<B: Bus>(&mut self, bus: &mut B, ea: Ea) {
        let wide = !self.m;
        let value = self.read_data(bus, ea, wide);
        self.bit(value, wide);
    }

    fn load_x<B: Bus>(&mut self, bus: &mut B, ea: Ea) {
        let value = self.read_data(bus, ea, !self.xf);
        self.set_x(value);
    }

    fn load_y<B: Bus>(&mut self, bus: &mut B, ea: Ea) {
        let value = self.read_data(bus, ea, !self.xf);
        self.set_y(value);
    }

    fn jump_long(&mut self, target: u32) {
        self.pc = target as u16;
        self.pbr = (target >> 16) as u8;
    }

    /// Runs steps until [`Self::stopped`] or the CPU exceeds `cycle_budget`
    /// master cycles. Returns the number of instructions executed.
    pub fn run<B: Bus>(&mut self, bus: &mut B, cycle_budget: u64) -> u64 {
        let start = self.master;
        let mut instructions = 0;
        while !self.stopped && self.master - start < cycle_budget {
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

/// The effective address of an instruction. In bank 0 (direct page, stack) the byte after $FFFF is
/// at 0 again; elsewhere it is in the next bank.
#[derive(Clone, Copy)]
struct Ea {
    at: u32,
    bank0: bool,
}

impl Ea {
    fn bank0(offset: u16) -> Ea {
        Ea { at: u32::from(offset), bank0: true }
    }

    fn long(address: u32) -> Ea {
        Ea { at: address & 0xFF_FFFF, bank0: false }
    }

    fn next(self) -> u32 {
        (self.at + 1) & if self.bank0 { 0xFFFF } else { 0xFF_FFFF }
    }
}

/// What a read-modify-write instruction makes of a value of one byte or two.
type Modify = fn(&mut Cpu65816, u16, bool) -> u16;

fn mask(wide: bool) -> u16 {
    if wide { 0xFFFF } else { 0xFF }
}

fn top(wide: bool) -> u16 {
    if wide { 0x8000 } else { 0x80 }
}

fn overflows(a: i32, b: i32, sum: i32, wide: bool) -> bool {
    !(a ^ b) & (a ^ sum) & i32::from(top(wide)) != 0
}
