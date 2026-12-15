//! Rust port of `dampf.target.MasterCycles`: what one access or one instruction costs in master
//! cycles (21.477 MHz on NTSC), the unit of dampf's timing (docs/timing.md, ADR-6FVMDV79).
//!
//! The breakdown is 6, 8 or 12 master cycles per CPU memory access depending on where the
//! address goes, and 6 for an internal operation. See [`Accesses`] for the per-instruction
//! breakdown and [`cost`] for how the `Accesses` + speeds turn into a cost interval.

use std::collections::BTreeSet;

use crate::target::cycles65816;
use crate::target::snes_target;

/// An internal operation of the CPU.
pub const IO: i32 = 6;
/// WRAM, SlowROM, save RAM and most of the address space.
pub const SLOW: i32 = 8;
/// FastROM, and the I/O registers at $2000-$3FFF and $4200-$5FFF.
pub const FAST: i32 = 6;
/// The old joypad registers at $4000-$41FF.
pub const JOYPAD: i32 = 12;

/// A cost interval in master cycles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub best: i32,
    pub worst: i32,
}

impl Range {
    pub const fn of(c: i32) -> Self {
        Self { best: c, worst: c }
    }

    pub fn join(self, o: Self) -> Self {
        Self { best: self.best.min(o.best), worst: self.worst.max(o.worst) }
    }
}

impl std::fmt::Display for Range {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.best == self.worst {
            write!(f, "{}", self.best)
        } else {
            write!(f, "{}-{}", self.best, self.worst)
        }
    }
}

/// Master cycles for one access at a 24-bit address.
pub fn speed(address: i32, fast_rom: bool) -> i32 {
    let bank = (address >> 16) & 0xFF;
    let offset = address & 0xFFFF;
    if (bank & 0x40) != 0 {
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
    if bank >= 0x80 && fast_rom {
        FAST
    } else {
        SLOW
    }
}

/// The range of speeds for addresses `from..=to` within one bank.
pub fn speeds(from: i32, to: i32, fast_rom: bool) -> Range {
    let mut r = Range::of(speed(from, fast_rom));
    let bank = from & 0xFF_0000;
    for edge in [0x2000, 0x4000, 0x4200, 0x6000, 0x8000] {
        let a = bank | edge;
        if a > from && a <= to {
            r = r.join(Range::of(speed(a, fast_rom)));
        }
    }
    r
}

/// Speed of the code: ROM from bank $80, FastROM or SlowROM.
pub fn code(fast_rom: bool) -> i32 {
    if fast_rom {
        FAST
    } else {
        SLOW
    }
}

/// CPU cycles of one execution broken down by where each access goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Accesses {
    pub program: i32,
    pub stack: i32,
    pub direct: i32,
    pub data: i32,
    pub table: i32,
    pub io: i32,
}

/// Accesses of one execution (an mvn/mvp counts one byte).
pub fn accesses(opcode: u8, m16: bool, x16: bool, taken: bool) -> Accesses {
    let name = cycles65816::name(opcode);
    let sp = name.find(' ');
    let mnemonic = match sp {
        None => name,
        Some(i) => &name[..i],
    };
    let mode = match sp {
        None => "",
        Some(i) => &name[i + 1..],
    };
    let cyc = cycles65816::cycles(opcode, m16, x16, taken) as i32;
    let program = cycles65816::length(opcode, m16, x16) as i32;
    let index = matches!(
        mnemonic,
        "ldx" | "ldy" | "stx" | "sty" | "cpx" | "cpy" | "phx" | "phy" | "plx" | "ply"
    );
    let wide = if index { x16 } else { m16 };
    let w = if wide { 2 } else { 1 };
    let rmw = matches!(mnemonic, "asl" | "rol" | "lsr" | "ror" | "inc" | "dec" | "tsb" | "trb")
        && mode != "a"
        && !mode.is_empty();
    let operand = if rmw { 2 * w } else { w };
    let mut stack = 0;
    let mut direct = 0;
    let mut data = 0;
    let mut table = 0;
    match mnemonic {
        "pha" | "pla" | "phx" | "plx" | "phy" | "ply" => stack = w,
        "php" | "plp" | "phb" | "plb" | "phk" => stack = 1,
        "phd" | "pld" | "pea" | "per" | "jsr" | "rts" => stack = 2,
        "pei" => {
            stack = 2;
            direct = 2;
        }
        "jsl" | "rtl" => stack = 3,
        "rti" => stack = 4,
        "brk" | "cop" => {
            stack = 4;
            table = 2;
        }
        "mvn" | "mvp" => data = 2,
        "jmp" | "jml" => {
            table = match mode {
                "(abs)" | "(abs,x)" => 2,
                "[abs]" => 3,
                _ => 0,
            }
        }
        _ => match mode {
            "dp" | "dp,x" | "dp,y" => direct = operand,
            "sr,s" => stack = operand,
            "(dp)" | "(dp),y" | "(dp,x)" => {
                direct = 2;
                data = operand;
            }
            "[dp]" | "[dp],y" => {
                direct = 3;
                data = operand;
            }
            "(sr,s),y" => {
                stack = 2;
                data = operand;
            }
            "abs" | "abs,x" | "abs,y" | "long" | "long,x" => data = operand,
            _ => {}
        },
    }
    if mnemonic == "jsr" && mode == "(abs,x)" {
        table = 2;
    }
    let io = cyc - program - stack - direct - data - table;
    if io < 0 {
        panic!("more accesses than cycles: {name}");
    }
    Accesses { program, stack, direct, data, table, io }
}

/// Master cycles of one execution, given the speeds of the code, the direct page, the data and a
/// table read. The stack is always low RAM.
pub fn cost(
    opcode: u8,
    m16: bool,
    x16: bool,
    taken: bool,
    code_speed: i32,
    direct: Range,
    data: Range,
    table: Range,
) -> Range {
    let a = accesses(opcode, m16, x16, taken);
    let fixed = a.program * code_speed + a.stack * SLOW + a.io * IO;
    Range {
        best: fixed + a.direct * direct.best + a.data * data.best + a.table * table.best,
        worst: fixed + a.direct * direct.worst + a.data * data.worst + a.table * table.worst,
    }
}

/// What the speeds of an instruction depend on beyond its operand: the ROM's speed, and the
/// set of symbols reached long that are variables in WRAM's second bank ($7F) rather than
/// constant data in ROM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub fast_rom: bool,
    pub ram_long: BTreeSet<String>,
}

impl Code {
    /// FastROM, no variable in bank $7F.
    pub fn fast() -> Self {
        Self { fast_rom: true, ram_long: BTreeSet::new() }
    }
    /// SlowROM, no variable in bank $7F.
    pub fn slow() -> Self {
        Self { fast_rom: false, ram_long: BTreeSet::new() }
    }
    pub fn with_ram_long<I: IntoIterator<Item = String>>(fast_rom: bool, syms: I) -> Self {
        Self { fast_rom, ram_long: syms.into_iter().collect() }
    }
}

/// Any address a pointer of dampf's code may hold: RAM, ROM, save RAM, an I/O register.
pub const POINTER: Range = Range { best: FAST, worst: SLOW };
/// Low RAM, where the direct page and the stack are.
pub const LOW_RAM: Range = Range::of(SLOW);

/// Master cycles of an instruction of dampf's generated code, from its operand as written.
///
/// `operand` is the printed operand (e.g. `"z:dampf_frame+2"`, `"$002100"`, `"[dampf_ptr],y"`,
/// `"_g,x"`); `None` for an instruction without an operand.
pub fn of(opcode: u8, mode: &str, operand: Option<&str>, m16: bool, x16: bool, taken: bool, c: &Code) -> Range {
    let code_speed = code(c.fast_rom);
    let data = match mode {
        "long" | "long,x" => long_operand(operand, mode == "long,x", c),
        "[dp]" | "[dp],y" => POINTER,
        // a block move out of constant data: one access to the ROM and one to WRAM for each byte
        _ if operand.is_some_and(|o| o.starts_with("#^")) => Range::of((code_speed + SLOW) / 2),
        _ => speeds(
            snes_target::DATA_BANK << 16,
            (snes_target::DATA_BANK << 16) | 0xFFFF,
            c.fast_rom,
        ),
    };
    let table = if mode == "(abs,x)" { Range::of(code_speed) } else { Range::of(SLOW) };
    cost(opcode, m16, x16, taken, code_speed, LOW_RAM, data, table)
}

fn long_operand(operand: Option<&str>, indexed: bool, c: &Code) -> Range {
    let Some(operand) = operand else {
        return Range::of(SLOW);
    };
    let mut o: &str = operand.trim();
    if let Some(rest) = o.strip_prefix("f:") {
        o = rest;
    }
    if indexed {
        if let Some(rest) = o.strip_suffix(",x") {
            o = rest;
        }
    }
    let address = match o {
        "WRMPYA" => Some(snes_target::WRMPYA),
        "WRMPYB" => Some(snes_target::WRMPYB),
        "RDMPY" => Some(snes_target::RDMPY),
        _ => number(o),
    };
    match address {
        Some(a) => {
            if indexed {
                speeds(a, a | 0xFFFF, c.fast_rom)
            } else {
                Range::of(speed(a, c.fast_rom))
            }
        }
        None => {
            let plus = o.find('+');
            let symbol = match plus {
                Some(k) => &o[..k],
                None => o,
            };
            let symbol = symbol.trim();
            let in_ram = c.ram_long.iter().any(|s| s == symbol);
            Range::of(if in_ram { SLOW } else { code(c.fast_rom) })
        }
    }
}

/// Address of a long operand given as a number (`f:$00210D`, `f:$002100,x`: the base), or the
/// multiplier's names; `None` for a symbol.
pub fn long_address(operand: Option<&str>) -> Option<i32> {
    let operand = operand?;
    let mut o: &str = operand.trim();
    if let Some(rest) = o.strip_prefix("f:") {
        o = rest;
    }
    if let Some(rest) = o.strip_suffix(",x") {
        o = rest;
    }
    match o {
        "WRMPYA" => Some(snes_target::WRMPYA),
        "WRMPYB" => Some(snes_target::WRMPYB),
        "RDMPY" => Some(snes_target::RDMPY),
        _ => number(o),
    }
}

fn number(s: &str) -> Option<i32> {
    if let Some(hex) = s.strip_prefix('$') {
        return i32::from_str_radix(hex, 16).ok();
    }
    if let Some(c) = s.chars().next() {
        if c.is_ascii_digit() {
            // Java's `Integer.decode` handles 0x prefix, leading 0 → octal, else decimal.
            return decode(s);
        }
    }
    None
}

fn decode(s: &str) -> Option<i32> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return i32::from_str_radix(hex, 16).ok();
    }
    if let Some(oct) = s.strip_prefix('0') {
        if oct.is_empty() {
            return Some(0);
        }
        // "0..." → octal in Java; dampf doesn't write octal, but mirror for safety.
        return i32::from_str_radix(oct, 8).ok();
    }
    s.parse::<i32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_matches_the_memory_map() {
        assert_eq!(speed(0x7E_1000, true), SLOW); // WRAM
        assert_eq!(speed(0x7E_1000, false), SLOW);
        assert_eq!(speed(0x00_2100, true), FAST); // PPU register
        assert_eq!(speed(0x00_4100, true), JOYPAD); // old joypad
        assert_eq!(speed(0x00_4200, true), FAST); // new joypad
        assert_eq!(speed(0x80_8000, true), FAST); // FastROM region
        assert_eq!(speed(0x80_8000, false), SLOW); // SlowROM region
        assert_eq!(speed(0x00_1000, true), SLOW); // low RAM mirror
        assert_eq!(speed(0xC0_8000, true), FAST); // ROM $C0+
        assert_eq!(speed(0x40_0000, true), SLOW); // raw ROM/WRAM region $40-$7F
    }

    #[test]
    fn speeds_spans_internal_edges() {
        // Bank $00 from $1F00 to $4300 crosses $2000 (SLOW→FAST), $4000 (→JOYPAD), $4200 (→FAST).
        let r = speeds(0x00_1F00, 0x00_4300, true);
        assert_eq!(r.best, FAST);
        assert_eq!(r.worst, JOYPAD);
    }

    #[test]
    fn accesses_adds_up_to_total_cycles() {
        let op = cycles65816::opcode("lda", "abs").unwrap();
        let a = accesses(op, true, true, false);
        let total = a.program + a.stack + a.direct + a.data + a.table + a.io;
        assert_eq!(total, cycles65816::cycles(op, true, true, false) as i32);
        // lda abs: 3 bytes program + 2 data (16-bit).
        assert_eq!(a.program, 3);
        assert_eq!(a.data, 2);
    }

    #[test]
    fn accesses_rmw_has_double_operand() {
        let op = cycles65816::opcode("asl", "dp").unwrap();
        let a = accesses(op, true, true, false);
        // asl dp: 2 bytes program + 2*2 direct (RMW with 16-bit A).
        assert_eq!(a.program, 2);
        assert_eq!(a.direct, 4);
    }

    #[test]
    fn of_lda_dp_with_fast_rom() {
        let op = cycles65816::opcode("lda", "dp").unwrap();
        let r = of(op, "dp", Some("z:dampf_frame"), true, true, false, &Code::fast());
        // lda dp (M=0): 4 cycles total; program 2*6=12, direct 2*SLOW=16, io 0 → 28.
        assert_eq!(r, Range::of(28));
    }

    #[test]
    fn of_bne_not_taken_vs_taken() {
        let op = cycles65816::opcode("bne", "").unwrap();
        let nt = of(op, "", Some("L1"), true, true, false, &Code::fast());
        let tk = of(op, "", Some("L1"), true, true, true, &Code::fast());
        // bne: not taken 2 cycles (2 program bytes → 12), taken 3 cycles (12 program + 6 io).
        assert_eq!(nt, Range::of(12));
        assert_eq!(tk, Range::of(18));
    }

    #[test]
    fn of_a_block_move_by_where_it_reads() {
        let op = cycles65816::opcode("mvn", "").unwrap();
        let of_bank = |o: &str, c: &Code| of(op, "", Some(o), true, true, false, c);
        // 7 cycles a byte: 3 program, 2 data, 2 io.
        assert_eq!(of_bank("#$7E,#$7E", &Code::fast()), Range::of(46));
        assert_eq!(of_bank("#^_table,#$7E", &Code::fast()), Range::of(44));
        assert_eq!(of_bank("#^_table,#$7E", &Code::slow()), Range::of(52));
    }

    #[test]
    fn of_long_io_register_at_fast_speed() {
        let op = cycles65816::opcode("lda", "long").unwrap();
        let r = of(op, "long", Some("f:$002100"), true, true, false, &Code::fast());
        // lda long (M=0): 5 cycles; program 4*6=24, data 2*FAST=12 → 36.
        assert_eq!(r, Range::of(36));
    }

    #[test]
    fn of_long_symbol_defaults_to_rom_speed() {
        let op = cycles65816::opcode("lda", "long").unwrap();
        let r = of(op, "long", Some("f:_g"), true, true, false, &Code::fast());
        // Symbol: ROM at code speed (FAST). Program 4*6 + data 2*FAST = 24 + 12 = 36.
        assert_eq!(r, Range::of(36));
    }

    #[test]
    fn of_long_symbol_in_ram_is_slow() {
        let op = cycles65816::opcode("lda", "long").unwrap();
        let c = Code::with_ram_long(true, std::iter::once("_g".to_string()));
        let r = of(op, "long", Some("f:_g"), true, true, false, &c);
        // Program 24, data 2*SLOW=16 → 40.
        assert_eq!(r, Range::of(40));
    }

    #[test]
    fn display_range_formats_single_or_interval() {
        assert_eq!(Range::of(12).to_string(), "12");
        assert_eq!(Range { best: 12, worst: 18 }.to_string(), "12-18");
    }
}
