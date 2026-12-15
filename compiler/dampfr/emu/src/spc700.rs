//! The SPC700, the SNES's sound CPU: all 256 opcodes, cycle by cycle. Port of `dampf.emu.Spc700`.
//! Every bus call is one cycle: a read, a write or an idle cycle, in the order the chip makes them,
//! dummy reads included (a read of a timer's counter clears it, so they matter). Checked opcode by
//! opcode against the SingleStepTests SPC700 suite (`tests/spc700_single_step.rs`), as Java's is.
//!
//! The cycle sequences follow those of ares (byuu's emulator, ISC licence), which the suite confirms,
//! as dampf's do; the helpers keep Java's names and order, so the two read side by side.

/// What the SPC700 is connected to: 16-bit addresses, one cycle per call.
pub trait SpcBus {
    fn read(&mut self, address: u16) -> u8;

    fn write(&mut self, address: u16, value: u8);

    /// A cycle without a memory access.
    fn idle(&mut self);
}

const C: u8 = 0x01;
const Z: u8 = 0x02;
const I: u8 = 0x04;
const H: u8 = 0x08;
const B: u8 = 0x10;
const P: u8 = 0x20;
const V: u8 = 0x40;
const N: u8 = 0x80;

#[derive(Clone, Debug, Default)]
pub struct Spc700 {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub pc: u16,
    cf: bool,
    zf: bool,
    iflag: bool,
    hf: bool,
    bf: bool,
    pf: bool,
    vf: bool,
    nf: bool,
    /// Set by SLEEP or STOP: the chip only waits from then on (nothing wakes it on the SNES).
    pub stopped: bool,
    /// Cycles so far.
    pub cycles: i64,
}

/// An operation of the ALU on two operands, or on one.
type Op2 = fn(&mut Spc700, u8, u8) -> u8;
type Op1 = fn(&mut Spc700, u8) -> u8;

/// The registers by name, for the shared addressing modes.
#[derive(Clone, Copy)]
enum Reg {
    A,
    X,
    Y,
}

fn flag(set: bool, bit: u8) -> u8 {
    if set { bit } else { 0 }
}

impl Spc700 {
    pub fn new() -> Spc700 {
        Spc700::default()
    }

    pub fn psw(&self) -> u8 {
        flag(self.cf, C) | flag(self.zf, Z) | flag(self.iflag, I) | flag(self.hf, H) | flag(self.bf, B) | flag(self.pf, P)
            | flag(self.vf, V) | flag(self.nf, N)
    }

    pub fn set_psw(&mut self, v: u8) {
        self.cf = v & C != 0;
        self.zf = v & Z != 0;
        self.iflag = v & I != 0;
        self.hf = v & H != 0;
        self.bf = v & B != 0;
        self.pf = v & P != 0;
        self.vf = v & V != 0;
        self.nf = v & N != 0;
    }

    /// Runs one instruction (or, stopped, two cycles of waiting).
    pub fn step(&mut self, bus: &mut impl SpcBus) {
        Run { c: self, bus }.step();
    }

    // ---------------------------------------------------------------- the ALU

    fn nz(&mut self, v: i32) -> u8 {
        let v = v as u8;
        self.zf = v == 0;
        self.nf = v & 0x80 != 0;
        v
    }

    fn adc(&mut self, x: u8, y: u8) -> u8 {
        let (x, y) = (i32::from(x), i32::from(y));
        let z = x + y + i32::from(self.cf);
        self.cf = z > 0xFF;
        self.hf = (x ^ y ^ z) & 0x10 != 0;
        self.vf = !(x ^ y) & (x ^ z) & 0x80 != 0;
        self.nz(z)
    }

    fn sbc(&mut self, x: u8, y: u8) -> u8 {
        self.adc(x, !y)
    }

    fn and(&mut self, x: u8, y: u8) -> u8 {
        self.nz(i32::from(x & y))
    }

    fn or(&mut self, x: u8, y: u8) -> u8 {
        self.nz(i32::from(x | y))
    }

    fn eor(&mut self, x: u8, y: u8) -> u8 {
        self.nz(i32::from(x ^ y))
    }

    fn cmp(&mut self, x: u8, y: u8) -> u8 {
        let z = i32::from(x) - i32::from(y);
        self.cf = z >= 0;
        self.nz(z);
        x
    }

    fn ld(&mut self, _x: u8, y: u8) -> u8 {
        self.nz(i32::from(y))
    }

    fn asl(&mut self, x: u8) -> u8 {
        self.cf = x & 0x80 != 0;
        self.nz(i32::from(x) << 1)
    }

    fn lsr(&mut self, x: u8) -> u8 {
        self.cf = x & 1 != 0;
        self.nz(i32::from(x >> 1))
    }

    fn rol(&mut self, x: u8) -> u8 {
        let carry = i32::from(self.cf);
        self.cf = x & 0x80 != 0;
        self.nz(i32::from(x) << 1 | carry)
    }

    fn ror(&mut self, x: u8) -> u8 {
        let carry = if self.cf { 0x80 } else { 0 };
        self.cf = x & 1 != 0;
        self.nz(carry | i32::from(x >> 1))
    }

    fn inc(&mut self, x: u8) -> u8 {
        self.nz(i32::from(x) + 1)
    }

    fn dec(&mut self, x: u8) -> u8 {
        self.nz(i32::from(x) - 1)
    }

    fn ya(&self) -> i32 {
        i32::from(self.y) << 8 | i32::from(self.a)
    }

    fn set_ya(&mut self, v: i32) {
        self.a = v as u8;
        self.y = (v >> 8) as u8;
    }

    fn reg(&self, r: Reg) -> u8 {
        match r {
            Reg::A => self.a,
            Reg::X => self.x,
            Reg::Y => self.y,
        }
    }

    fn set_reg(&mut self, r: Reg, v: u8) {
        match r {
            Reg::A => self.a = v,
            Reg::X => self.x = v,
            Reg::Y => self.y = v,
        }
    }
}

/// One instruction: the chip and its bus.
struct Run<'a, Bus> {
    c: &'a mut Spc700,
    bus: &'a mut Bus,
}

impl<Bus: SpcBus> Run<'_, Bus> {
    // ---------------------------------------------------------------- bus cycles

    fn read(&mut self, address: u16) -> u8 {
        self.c.cycles += 1;
        self.bus.read(address)
    }

    fn write(&mut self, address: u16, value: u8) {
        self.c.cycles += 1;
        self.bus.write(address, value);
    }

    fn idle(&mut self) {
        self.c.cycles += 1;
        self.bus.idle();
    }

    fn fetch(&mut self) -> u8 {
        let v = self.read(self.c.pc);
        self.c.pc = self.c.pc.wrapping_add(1);
        v
    }

    /// The dummy read of the next byte that many instructions make.
    fn read_pc(&mut self) {
        self.read(self.c.pc);
    }

    /// A direct-page address: page 0, or page 1 with P set.
    fn dp(&self, address: u8) -> u16 {
        (if self.c.pf { 0x100 } else { 0 }) | u16::from(address)
    }

    fn load(&mut self, address: u8) -> u8 {
        self.read(self.dp(address))
    }

    fn store(&mut self, address: u8, value: u8) {
        self.write(self.dp(address), value);
    }

    fn pull(&mut self) -> u8 {
        self.c.sp = self.c.sp.wrapping_add(1);
        self.read(0x100 | u16::from(self.c.sp))
    }

    fn push(&mut self, value: u8) {
        self.write(0x100 | u16::from(self.c.sp), value);
        self.c.sp = self.c.sp.wrapping_sub(1);
    }

    fn push_pc(&mut self) {
        let [lo, hi] = self.c.pc.to_le_bytes();
        self.push(hi);
        self.push(lo);
    }

    fn absolute(&mut self) -> u16 {
        let lo = self.fetch();
        u16::from_le_bytes([lo, self.fetch()])
    }

    /// The word at `address` and the one after it.
    fn word(&mut self, address: u16) -> u16 {
        let lo = self.read(address);
        u16::from_le_bytes([lo, self.read(address.wrapping_add(1))])
    }

    // ---------------------------------------------------------------- addressing modes

    fn apply(&mut self, op: Op2, reg: Reg, data: u8) {
        let value = self.c.reg(reg);
        let v = op(self.c, value, data);
        self.c.set_reg(reg, v);
    }

    fn absolute_read(&mut self, op: Op2, reg: Reg) {
        let address = self.absolute();
        let data = self.read(address);
        self.apply(op, reg, data);
    }

    fn absolute_modify(&mut self, op: Op1) {
        let address = self.absolute();
        let data = self.read(address);
        let v = op(self.c, data);
        self.write(address, v);
    }

    fn absolute_write(&mut self, data: u8) {
        let address = self.absolute();
        self.read(address);
        self.write(address, data);
    }

    fn absolute_indexed_read(&mut self, op: Op2, index: u8) {
        let address = self.absolute();
        self.idle();
        let data = self.read(address.wrapping_add(u16::from(index)));
        self.apply(op, Reg::A, data);
    }

    fn absolute_indexed_write(&mut self, index: u8) {
        let address = self.absolute().wrapping_add(u16::from(index));
        self.idle();
        self.read(address);
        self.write(address, self.c.a);
    }

    fn direct_read(&mut self, op: Op2, reg: Reg) {
        let address = self.fetch();
        let data = self.load(address);
        self.apply(op, reg, data);
    }

    fn direct_modify(&mut self, op: Op1) {
        let address = self.fetch();
        let data = self.load(address);
        let v = op(self.c, data);
        self.store(address, v);
    }

    fn direct_write(&mut self, data: u8) {
        let address = self.fetch();
        self.load(address);
        self.store(address, data);
    }

    fn direct_indexed_read(&mut self, op: Op2, reg: Reg, index: u8) {
        let address = self.fetch();
        self.idle();
        let data = self.load(address.wrapping_add(index));
        self.apply(op, reg, data);
    }

    fn direct_indexed_modify(&mut self, op: Op1, index: u8) {
        let address = self.fetch().wrapping_add(index);
        self.idle();
        let data = self.load(address);
        let v = op(self.c, data);
        self.store(address, v);
    }

    fn direct_indexed_write(&mut self, data: u8, index: u8) {
        let address = self.fetch().wrapping_add(index);
        self.idle();
        self.load(address);
        self.store(address, data);
    }

    fn direct_direct_modify(&mut self, op: Op2, compare: bool) {
        let source = self.fetch();
        let rhs = self.load(source);
        let target = self.fetch();
        let lhs = self.load(target);
        let lhs = op(self.c, lhs, rhs);
        if compare {
            self.idle();
        } else {
            self.store(target, lhs);
        }
    }

    fn direct_immediate_modify(&mut self, op: Op2, compare: bool) {
        let immediate = self.fetch();
        let address = self.fetch();
        let data = self.load(address);
        let data = op(self.c, data, immediate);
        if compare {
            self.idle();
        } else {
            self.store(address, data);
        }
    }

    fn immediate_read(&mut self, op: Op2, reg: Reg) {
        let data = self.fetch();
        self.apply(op, reg, data);
    }

    fn implied_modify(&mut self, op: Op1, reg: Reg) {
        self.read_pc();
        let value = self.c.reg(reg);
        let v = op(self.c, value);
        self.c.set_reg(reg, v);
    }

    /// The address at the direct-page pointer `indirect`, both bytes in the page.
    fn direct_pointer(&mut self, indirect: u8) -> u16 {
        let lo = self.load(indirect);
        u16::from_le_bytes([lo, self.load(indirect.wrapping_add(1))])
    }

    fn indexed_indirect_read(&mut self, op: Op2) {
        let indirect = self.fetch();
        self.idle();
        let address = self.direct_pointer(indirect.wrapping_add(self.c.x));
        let data = self.read(address);
        self.apply(op, Reg::A, data);
    }

    fn indexed_indirect_write(&mut self) {
        let indirect = self.fetch();
        self.idle();
        let address = self.direct_pointer(indirect.wrapping_add(self.c.x));
        self.read(address);
        self.write(address, self.c.a);
    }

    fn indirect_indexed_read(&mut self, op: Op2) {
        let indirect = self.fetch();
        self.idle();
        let address = self.direct_pointer(indirect);
        let data = self.read(address.wrapping_add(u16::from(self.c.y)));
        self.apply(op, Reg::A, data);
    }

    fn indirect_indexed_write(&mut self) {
        let indirect = self.fetch();
        let address = self.direct_pointer(indirect).wrapping_add(u16::from(self.c.y));
        self.idle();
        self.read(address);
        self.write(address, self.c.a);
    }

    fn indirect_x_read(&mut self, op: Op2) {
        self.read_pc();
        let data = self.load(self.c.x);
        self.apply(op, Reg::A, data);
    }

    fn indirect_x_indirect_y(&mut self, op: Op2, compare: bool) {
        self.read_pc();
        let rhs = self.load(self.c.y);
        let lhs = self.load(self.c.x);
        let lhs = op(self.c, lhs, rhs);
        if compare {
            self.idle();
        } else {
            self.store(self.c.x, lhs);
        }
    }

    // ---------------------------------------------------------------- control flow

    fn jump(&mut self, displacement: u8) {
        self.idle();
        self.idle();
        self.c.pc = self.c.pc.wrapping_add_signed(i16::from(displacement as i8));
    }

    fn branch(&mut self, take: bool) {
        let displacement = self.fetch();
        if take {
            self.jump(displacement);
        }
    }

    fn branch_bit(&mut self, bit: u8, set: bool) {
        let address = self.fetch();
        let data = self.load(address);
        self.idle();
        let displacement = self.fetch();
        if (data >> bit & 1 != 0) == set {
            self.jump(displacement);
        }
    }

    fn absolute_bit(&mut self, mode: u8) {
        let address = self.absolute();
        let bit = address >> 13;
        let address = address & 0x1FFF;
        let data = self.read(address);
        let b = data >> bit & 1 != 0;
        match mode {
            0 => {
                // or1 c,m.b
                self.idle();
                self.c.cf |= b;
            }
            1 => {
                // or1 c,/m.b
                self.idle();
                self.c.cf |= !b;
            }
            2 => self.c.cf &= b,  // and1 c,m.b
            3 => self.c.cf &= !b, // and1 c,/m.b
            4 => {
                // eor1 c,m.b
                self.idle();
                self.c.cf ^= b;
            }
            5 => self.c.cf = b, // mov1 c,m.b
            6 => {
                // mov1 m.b,c
                self.idle();
                let v = if self.c.cf { data | 1 << bit } else { data & !(1 << bit) };
                self.write(address, v);
            }
            _ => self.write(address, data ^ 1 << bit), // not1 m.b
        }
    }

    // ---------------------------------------------------------------- one instruction

    fn step(&mut self) {
        if self.c.stopped {
            self.read_pc();
            self.idle();
            return;
        }
        let op = self.fetch();
        // the bit operations and TCALL share a column: the bit or vector is the high nibble
        let hi = op >> 4;
        match op & 0x1F {
            0x01 | 0x11 => {
                // tcall n
                self.read_pc();
                self.idle();
                self.push_pc();
                self.idle();
                self.c.pc = self.word(0xFFDE - 2 * u16::from(hi));
                return;
            }
            0x02 => {
                // set1 d.b
                let address = self.fetch();
                let data = self.load(address);
                self.store(address, data | 1 << (hi >> 1));
                return;
            }
            0x12 => {
                // clr1 d.b
                let address = self.fetch();
                let data = self.load(address);
                self.store(address, data & !(1 << (hi >> 1)));
                return;
            }
            0x03 => return self.branch_bit(hi >> 1, true),  // bbs d.b,r
            0x13 => return self.branch_bit(hi >> 1, false), // bbc d.b,r
            _ => {}
        }
        let (x, y) = (self.c.x, self.c.y);
        match op {
            0x00 => self.read_pc(), // nop
            0x04 => self.direct_read(Spc700::or, Reg::A),
            0x05 => self.absolute_read(Spc700::or, Reg::A),
            0x06 => self.indirect_x_read(Spc700::or),
            0x07 => self.indexed_indirect_read(Spc700::or),
            0x08 => self.immediate_read(Spc700::or, Reg::A),
            0x09 => self.direct_direct_modify(Spc700::or, false),
            0x0A => self.absolute_bit(0),
            0x0B => self.direct_modify(Spc700::asl),
            0x0C => self.absolute_modify(Spc700::asl),
            0x0D => {
                // push psw
                self.read_pc();
                self.push(self.c.psw());
                self.idle();
            }
            0x0E | 0x4E => {
                // tset1 / tclr1 !a
                let address = self.absolute();
                let data = self.read(address);
                self.c.nz(i32::from(self.c.a) - i32::from(data));
                self.read(address);
                self.write(address, if op == 0x0E { data | self.c.a } else { data & !self.c.a });
            }
            0x0F => {
                // brk
                self.read_pc();
                self.push_pc();
                self.push(self.c.psw());
                self.idle();
                self.c.pc = self.word(0xFFDE);
                self.c.iflag = false;
                self.c.bf = true;
            }
            0x10 => self.branch(!self.c.nf), // bpl
            0x14 => self.direct_indexed_read(Spc700::or, Reg::A, x),
            0x15 => self.absolute_indexed_read(Spc700::or, x),
            0x16 => self.absolute_indexed_read(Spc700::or, y),
            0x17 => self.indirect_indexed_read(Spc700::or),
            0x18 => self.direct_immediate_modify(Spc700::or, false),
            0x19 => self.indirect_x_indirect_y(Spc700::or, false),
            0x1A | 0x3A => {
                // decw / incw d
                let address = self.fetch();
                let adjust = if op == 0x1A { -1 } else { 1 };
                let data = (i32::from(self.load(address)) + adjust) & 0xFFFF;
                self.store(address, data as u8);
                let data = (data + (i32::from(self.load(address.wrapping_add(1))) << 8)) & 0xFFFF;
                self.store(address.wrapping_add(1), (data >> 8) as u8);
                self.c.zf = data == 0;
                self.c.nf = data & 0x8000 != 0;
            }
            0x1B => self.direct_indexed_modify(Spc700::asl, x),
            0x1C => self.implied_modify(Spc700::asl, Reg::A),
            0x1D => self.implied_modify(Spc700::dec, Reg::X),
            0x1E => self.absolute_read(Spc700::cmp, Reg::X),
            0x1F => {
                // jmp [!a+x]
                let address = self.absolute();
                self.idle();
                self.c.pc = self.word(address.wrapping_add(u16::from(x)));
            }
            0x20 => {
                // clrp
                self.read_pc();
                self.c.pf = false;
            }
            0x24 => self.direct_read(Spc700::and, Reg::A),
            0x25 => self.absolute_read(Spc700::and, Reg::A),
            0x26 => self.indirect_x_read(Spc700::and),
            0x27 => self.indexed_indirect_read(Spc700::and),
            0x28 => self.immediate_read(Spc700::and, Reg::A),
            0x29 => self.direct_direct_modify(Spc700::and, false),
            0x2A => self.absolute_bit(1),
            0x2B => self.direct_modify(Spc700::rol),
            0x2C => self.absolute_modify(Spc700::rol),
            0x2D => {
                // push a
                self.read_pc();
                self.push(self.c.a);
                self.idle();
            }
            0x2E => {
                // cbne d,r
                let address = self.fetch();
                let data = self.load(address);
                self.idle();
                let displacement = self.fetch();
                if self.c.a != data {
                    self.jump(displacement);
                }
            }
            0x2F => self.branch(true),      // bra
            0x30 => self.branch(self.c.nf), // bmi
            0x34 => self.direct_indexed_read(Spc700::and, Reg::A, x),
            0x35 => self.absolute_indexed_read(Spc700::and, x),
            0x36 => self.absolute_indexed_read(Spc700::and, y),
            0x37 => self.indirect_indexed_read(Spc700::and),
            0x38 => self.direct_immediate_modify(Spc700::and, false),
            0x39 => self.indirect_x_indirect_y(Spc700::and, false),
            0x3B => self.direct_indexed_modify(Spc700::rol, x),
            0x3C => self.implied_modify(Spc700::rol, Reg::A),
            0x3D => self.implied_modify(Spc700::inc, Reg::X),
            0x3E => self.direct_read(Spc700::cmp, Reg::X),
            0x3F => {
                // call !a
                let address = self.absolute();
                self.idle();
                self.push_pc();
                self.idle();
                self.idle();
                self.c.pc = address;
            }
            0x40 => {
                // setp
                self.read_pc();
                self.c.pf = true;
            }
            0x44 => self.direct_read(Spc700::eor, Reg::A),
            0x45 => self.absolute_read(Spc700::eor, Reg::A),
            0x46 => self.indirect_x_read(Spc700::eor),
            0x47 => self.indexed_indirect_read(Spc700::eor),
            0x48 => self.immediate_read(Spc700::eor, Reg::A),
            0x49 => self.direct_direct_modify(Spc700::eor, false),
            0x4A => self.absolute_bit(2),
            0x4B => self.direct_modify(Spc700::lsr),
            0x4C => self.absolute_modify(Spc700::lsr),
            0x4D => {
                // push x
                self.read_pc();
                self.push(x);
                self.idle();
            }
            0x4F => {
                // pcall u
                let address = self.fetch();
                self.idle();
                self.push_pc();
                self.idle();
                self.c.pc = 0xFF00 | u16::from(address);
            }
            0x50 => self.branch(!self.c.vf), // bvc
            0x54 => self.direct_indexed_read(Spc700::eor, Reg::A, x),
            0x55 => self.absolute_indexed_read(Spc700::eor, x),
            0x56 => self.absolute_indexed_read(Spc700::eor, y),
            0x57 => self.indirect_indexed_read(Spc700::eor),
            0x58 => self.direct_immediate_modify(Spc700::eor, false),
            0x59 => self.indirect_x_indirect_y(Spc700::eor, false),
            0x5A => {
                // cmpw ya,d
                let address = self.fetch();
                let data = self.direct_pointer(address);
                let z = self.c.ya() - i32::from(data);
                self.c.cf = z >= 0;
                self.c.zf = z & 0xFFFF == 0;
                self.c.nf = z & 0x8000 != 0;
            }
            0x5B => self.direct_indexed_modify(Spc700::lsr, x),
            0x5C => self.implied_modify(Spc700::lsr, Reg::A),
            0x5D => {
                // mov x,a
                self.read_pc();
                self.c.x = self.c.nz(self.c.a.into());
            }
            0x5E => self.absolute_read(Spc700::cmp, Reg::Y),
            0x5F => self.c.pc = self.absolute(), // jmp !a
            0x60 => {
                // clrc
                self.read_pc();
                self.c.cf = false;
            }
            0x64 => self.direct_read(Spc700::cmp, Reg::A),
            0x65 => self.absolute_read(Spc700::cmp, Reg::A),
            0x66 => self.indirect_x_read(Spc700::cmp),
            0x67 => self.indexed_indirect_read(Spc700::cmp),
            0x68 => self.immediate_read(Spc700::cmp, Reg::A),
            0x69 => self.direct_direct_modify(Spc700::cmp, true),
            0x6A => self.absolute_bit(3),
            0x6B => self.direct_modify(Spc700::ror),
            0x6C => self.absolute_modify(Spc700::ror),
            0x6D => {
                // push y
                self.read_pc();
                self.push(y);
                self.idle();
            }
            0x6E => {
                // dbnz d,r
                let address = self.fetch();
                let data = self.load(address).wrapping_sub(1);
                self.store(address, data);
                let displacement = self.fetch();
                if data != 0 {
                    self.jump(displacement);
                }
            }
            0x6F => {
                // ret
                self.read_pc();
                self.idle();
                let lo = self.pull();
                self.c.pc = u16::from_le_bytes([lo, self.pull()]);
            }
            0x70 => self.branch(self.c.vf), // bvs
            0x74 => self.direct_indexed_read(Spc700::cmp, Reg::A, x),
            0x75 => self.absolute_indexed_read(Spc700::cmp, x),
            0x76 => self.absolute_indexed_read(Spc700::cmp, y),
            0x77 => self.indirect_indexed_read(Spc700::cmp),
            0x78 => self.direct_immediate_modify(Spc700::cmp, true),
            0x79 => self.indirect_x_indirect_y(Spc700::cmp, true),
            0x7A | 0x9A => {
                // addw / subw ya,d
                let address = self.fetch();
                let lo = self.load(address);
                self.idle();
                let [ya_lo, ya_hi] = (self.c.ya() as u16).to_le_bytes();
                let hi = self.load(address.wrapping_add(1));
                let (lo, hi) = if op == 0x7A {
                    self.c.cf = false;
                    (self.c.adc(ya_lo, lo), self.c.adc(ya_hi, hi))
                } else {
                    self.c.cf = true;
                    (self.c.sbc(ya_lo, lo), self.c.sbc(ya_hi, hi))
                };
                let z = i32::from(hi) << 8 | i32::from(lo);
                self.c.set_ya(z);
                self.c.zf = z == 0;
            }
            0x7B => self.direct_indexed_modify(Spc700::ror, x),
            0x7C => self.implied_modify(Spc700::ror, Reg::A),
            0x7D => {
                // mov a,x
                self.read_pc();
                self.c.a = self.c.nz(x.into());
            }
            0x7E => self.direct_read(Spc700::cmp, Reg::Y),
            0x7F => {
                // reti
                self.read_pc();
                self.idle();
                let psw = self.pull();
                self.c.set_psw(psw);
                let lo = self.pull();
                self.c.pc = u16::from_le_bytes([lo, self.pull()]);
            }
            0x80 => {
                // setc
                self.read_pc();
                self.c.cf = true;
            }
            0x84 => self.direct_read(Spc700::adc, Reg::A),
            0x85 => self.absolute_read(Spc700::adc, Reg::A),
            0x86 => self.indirect_x_read(Spc700::adc),
            0x87 => self.indexed_indirect_read(Spc700::adc),
            0x88 => self.immediate_read(Spc700::adc, Reg::A),
            0x89 => self.direct_direct_modify(Spc700::adc, false),
            0x8A => self.absolute_bit(4),
            0x8B => self.direct_modify(Spc700::dec),
            0x8C => self.absolute_modify(Spc700::dec),
            0x8D => self.immediate_read(Spc700::ld, Reg::Y), // mov y,#i
            0x8E => {
                // pop psw
                self.read_pc();
                self.idle();
                let psw = self.pull();
                self.c.set_psw(psw);
            }
            0x8F => {
                // mov d,#i
                let immediate = self.fetch();
                let address = self.fetch();
                self.load(address);
                self.store(address, immediate);
            }
            0x90 => self.branch(!self.c.cf), // bcc
            0x94 => self.direct_indexed_read(Spc700::adc, Reg::A, x),
            0x95 => self.absolute_indexed_read(Spc700::adc, x),
            0x96 => self.absolute_indexed_read(Spc700::adc, y),
            0x97 => self.indirect_indexed_read(Spc700::adc),
            0x98 => self.direct_immediate_modify(Spc700::adc, false),
            0x99 => self.indirect_x_indirect_y(Spc700::adc, false),
            0x9B => self.direct_indexed_modify(Spc700::dec, x),
            0x9C => self.implied_modify(Spc700::dec, Reg::A),
            0x9D => {
                // mov x,sp
                self.read_pc();
                self.c.x = self.c.nz(self.c.sp.into());
            }
            0x9E => self.divide(),
            0x9F => {
                // xcn a
                self.read_pc();
                self.idle();
                self.idle();
                self.idle();
                self.c.a = self.c.nz(self.c.a.rotate_left(4).into());
            }
            0xA0 => {
                // ei
                self.read_pc();
                self.idle();
                self.c.iflag = true;
            }
            0xA4 => self.direct_read(Spc700::sbc, Reg::A),
            0xA5 => self.absolute_read(Spc700::sbc, Reg::A),
            0xA6 => self.indirect_x_read(Spc700::sbc),
            0xA7 => self.indexed_indirect_read(Spc700::sbc),
            0xA8 => self.immediate_read(Spc700::sbc, Reg::A),
            0xA9 => self.direct_direct_modify(Spc700::sbc, false),
            0xAA => self.absolute_bit(5),
            0xAB => self.direct_modify(Spc700::inc),
            0xAC => self.absolute_modify(Spc700::inc),
            0xAD => self.immediate_read(Spc700::cmp, Reg::Y),
            0xAE => {
                // pop a
                self.read_pc();
                self.idle();
                self.c.a = self.pull();
            }
            0xAF => {
                // mov (x)+,a
                self.read_pc();
                self.idle();
                self.store(x, self.c.a);
                self.c.x = x.wrapping_add(1);
            }
            0xB0 => self.branch(self.c.cf), // bcs
            0xB4 => self.direct_indexed_read(Spc700::sbc, Reg::A, x),
            0xB5 => self.absolute_indexed_read(Spc700::sbc, x),
            0xB6 => self.absolute_indexed_read(Spc700::sbc, y),
            0xB7 => self.indirect_indexed_read(Spc700::sbc),
            0xB8 => self.direct_immediate_modify(Spc700::sbc, false),
            0xB9 => self.indirect_x_indirect_y(Spc700::sbc, false),
            0xBA => {
                // movw ya,d
                let address = self.fetch();
                let lo = self.load(address);
                self.idle();
                let data = u16::from_le_bytes([lo, self.load(address.wrapping_add(1))]);
                self.c.set_ya(data.into());
                self.c.zf = data == 0;
                self.c.nf = data & 0x8000 != 0;
            }
            0xBB => self.direct_indexed_modify(Spc700::inc, x),
            0xBC => self.implied_modify(Spc700::inc, Reg::A),
            0xBD => {
                // mov sp,x
                self.read_pc();
                self.c.sp = x;
            }
            0xBE => {
                // das
                self.read_pc();
                self.idle();
                let c = &mut *self.c;
                if !c.cf || c.a > 0x99 {
                    c.a = c.a.wrapping_sub(0x60);
                    c.cf = false;
                }
                if !c.hf || c.a & 15 > 9 {
                    c.a = c.a.wrapping_sub(6);
                }
                c.nz(c.a.into());
            }
            0xBF => {
                // mov a,(x)+
                self.read_pc();
                let data = self.load(x);
                self.c.a = self.c.nz(data.into());
                self.c.x = x.wrapping_add(1);
                self.idle();
            }
            0xC0 => {
                // di
                self.read_pc();
                self.idle();
                self.c.iflag = false;
            }
            0xC4 => self.direct_write(self.c.a),
            0xC5 => self.absolute_write(self.c.a),
            0xC6 => {
                // mov (x),a
                self.read_pc();
                self.load(x);
                self.store(x, self.c.a);
            }
            0xC7 => self.indexed_indirect_write(),
            0xC8 => self.immediate_read(Spc700::cmp, Reg::X),
            0xC9 => self.absolute_write(x),
            0xCA => self.absolute_bit(6),
            0xCB => self.direct_write(y),
            0xCC => self.absolute_write(y),
            0xCD => self.immediate_read(Spc700::ld, Reg::X), // mov x,#i
            0xCE => {
                // pop x
                self.read_pc();
                self.idle();
                self.c.x = self.pull();
            }
            0xCF => {
                // mul ya
                self.read_pc();
                for _ in 0..7 {
                    self.idle();
                }
                self.c.set_ya(i32::from(y) * i32::from(self.c.a));
                self.c.nz(self.c.y.into());
            }
            0xD0 => self.branch(!self.c.zf), // bne
            0xD4 => self.direct_indexed_write(self.c.a, x),
            0xD5 => self.absolute_indexed_write(x),
            0xD6 => self.absolute_indexed_write(y),
            0xD7 => self.indirect_indexed_write(),
            0xD8 => self.direct_write(x),
            0xD9 => self.direct_indexed_write(x, y),
            0xDA => {
                // movw d,ya
                let address = self.fetch();
                self.load(address);
                self.store(address, self.c.a);
                self.store(address.wrapping_add(1), y);
            }
            0xDB => self.direct_indexed_write(y, x),
            0xDC => self.implied_modify(Spc700::dec, Reg::Y),
            0xDD => {
                // mov a,y
                self.read_pc();
                self.c.a = self.c.nz(y.into());
            }
            0xDE => {
                // cbne d+x,r
                let address = self.fetch();
                self.idle();
                let data = self.load(address.wrapping_add(x));
                self.idle();
                let displacement = self.fetch();
                if self.c.a != data {
                    self.jump(displacement);
                }
            }
            0xDF => {
                // daa
                self.read_pc();
                self.idle();
                let c = &mut *self.c;
                if c.cf || c.a > 0x99 {
                    c.a = c.a.wrapping_add(0x60);
                    c.cf = true;
                }
                if c.hf || c.a & 15 > 9 {
                    c.a = c.a.wrapping_add(6);
                }
                c.nz(c.a.into());
            }
            0xE0 => {
                // clrv
                self.read_pc();
                self.c.vf = false;
                self.c.hf = false;
            }
            0xE4 => self.direct_read(Spc700::ld, Reg::A),
            0xE5 => self.absolute_read(Spc700::ld, Reg::A),
            0xE6 => self.indirect_x_read(Spc700::ld),
            0xE7 => self.indexed_indirect_read(Spc700::ld),
            0xE8 => self.immediate_read(Spc700::ld, Reg::A),
            0xE9 => self.absolute_read(Spc700::ld, Reg::X),
            0xEA => self.absolute_bit(7),
            0xEB => self.direct_read(Spc700::ld, Reg::Y),
            0xEC => self.absolute_read(Spc700::ld, Reg::Y),
            0xED => {
                // notc
                self.read_pc();
                self.idle();
                self.c.cf = !self.c.cf;
            }
            0xEE => {
                // pop y
                self.read_pc();
                self.idle();
                self.c.y = self.pull();
            }
            0xEF | 0xFF => {
                // sleep, stop: then it waits
                for _ in 0..3 {
                    self.read_pc();
                    self.idle();
                }
                self.c.stopped = true;
            }
            0xF0 => self.branch(self.c.zf), // beq
            0xF4 => self.direct_indexed_read(Spc700::ld, Reg::A, x),
            0xF5 => self.absolute_indexed_read(Spc700::ld, x),
            0xF6 => self.absolute_indexed_read(Spc700::ld, y),
            0xF7 => self.indirect_indexed_read(Spc700::ld),
            0xF8 => self.direct_read(Spc700::ld, Reg::X),
            0xF9 => self.direct_indexed_read(Spc700::ld, Reg::X, y),
            0xFA => {
                // mov dd,ds
                let source = self.fetch();
                let data = self.load(source);
                let target = self.fetch();
                self.store(target, data);
            }
            0xFB => self.direct_indexed_read(Spc700::ld, Reg::Y, x),
            0xFC => self.implied_modify(Spc700::inc, Reg::Y),
            0xFD => {
                // mov y,a
                self.read_pc();
                self.c.y = self.c.nz(self.c.a.into());
            }
            0xFE => {
                // dbnz y,r
                self.read_pc();
                self.idle();
                let displacement = self.fetch();
                self.c.y = y.wrapping_sub(1);
                if self.c.y != 0 {
                    self.jump(displacement);
                }
            }
            _ => unreachable!("opcode ${op:02X}: the column of the bit operations and TCALL"),
        }
    }

    /// DIV YA,X, with the chip's results where the quotient does not fit in 9 bits.
    fn divide(&mut self) {
        self.read_pc();
        for _ in 0..10 {
            self.idle();
        }
        let c = &mut *self.c;
        let (ya, x, y) = (c.ya(), i32::from(c.x), i32::from(c.y));
        c.hf = y & 15 >= x & 15;
        c.vf = y >= x;
        if y < x << 1 {
            c.a = (ya / x) as u8;
            c.y = (ya % x) as u8;
        } else {
            c.a = (255 - (ya - (x << 9)) / (256 - x)) as u8;
            c.y = (x + (ya - (x << 9)) % (256 - x)) as u8;
        }
        c.nz(c.a.into());
    }
}
