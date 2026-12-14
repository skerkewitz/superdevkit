//! Rust port of `dampf.target.Cycles65816`: cycles per 65816 instruction in native mode (from
//! the WDC W65C816S data sheet, table 5-7) plus name/length/mode helpers.
//!
//! Each entry is the cost with 8-bit A and index registers, plus what the processor state adds:
//! * `M`: +1 with 16-bit accumulator for loads, stores, arithmetic and immediates;
//! * `RMW`: +2 with 16-bit accumulator for read-modify-write instructions on memory;
//! * `X`: +1 with 16-bit index registers for loads, stores, compares, pushes and pulls of X/Y;
//! * `IDX`: +1 for an indexed read whose index crosses a page, and always with 16-bit index regs
//!   (dampf keeps X 16-bit, so this is always paid);
//! * `BR`: conditional branch, +1 when taken.

use std::sync::OnceLock;

/// Flag bits for the per-opcode cycle-cost modifiers.
pub const M: u8 = 1; // +1 with 16-bit A
pub const RMW: u8 = 2; // +2 with 16-bit A (read-modify-write)
pub const X: u8 = 4; // +1 with 16-bit X/Y
pub const IDX: u8 = 8; // +1 page-crossing / 16-bit index (indexed reads)
pub const BR: u8 = 16; // conditional branch, +1 if taken

struct Table {
    /// Base cycle count (with 8-bit A and X); indexed by opcode.
    base: [u8; 256],
    /// Flag mask (M|RMW|X|IDX|BR); indexed by opcode.
    flags: [u8; 256],
    /// `"mnemonic"` or `"mnemonic mode"`; indexed by opcode.
    name: [&'static str; 256],
    /// The [`key`] of `"mnemonic mode"` → opcode.
    by_name: dampfr_frontend::collections::HashMap<u128, u8>,
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(build)
}

fn build() -> Table {
    let mut base = [0u8; 256];
    let mut flags = [0u8; 256];
    let mut name: [&'static str; 256] = [""; 256];
    let mut by_name = dampfr_frontend::collections::HashMap::default();

    let mut op = |code: u8, n: &'static str, cycles: u8, f: u8| {
        if !name[code as usize].is_empty() {
            panic!("opcode {:x} defined twice", code);
        }
        base[code as usize] = cycles;
        flags[code as usize] = f;
        name[code as usize] = n;
    };

    // The 15 addressing modes of the "group 1" instructions (ORA AND EOR ADC STA LDA CMP SBC).
    let group1 = |high: u8, mnemonic: &'static str, store: bool, op: &mut dyn FnMut(u8, &'static str, u8, u8)| {
        // Name strings are interned in a static by expanding the lookup at the call site.
        macro_rules! names {
            ($mn:literal) => {
                [
                    concat!($mn, " (dp,x)"),
                    concat!($mn, " sr,s"),
                    concat!($mn, " dp"),
                    concat!($mn, " [dp]"),
                    concat!($mn, " #imm"),
                    concat!($mn, " abs"),
                    concat!($mn, " long"),
                    concat!($mn, " (dp),y"),
                    concat!($mn, " (dp)"),
                    concat!($mn, " (sr,s),y"),
                    concat!($mn, " dp,x"),
                    concat!($mn, " [dp],y"),
                    concat!($mn, " abs,y"),
                    concat!($mn, " abs,x"),
                    concat!($mn, " long,x"),
                ]
            };
        }
        let ns: [&'static str; 15] = match mnemonic {
            "ora" => names!("ora"),
            "and" => names!("and"),
            "eor" => names!("eor"),
            "adc" => names!("adc"),
            "sta" => names!("sta"),
            "lda" => names!("lda"),
            "cmp" => names!("cmp"),
            "sbc" => names!("sbc"),
            _ => unreachable!(),
        };
        op(high | 0x01, ns[0], 6, M);
        op(high | 0x03, ns[1], 4, M);
        op(high | 0x05, ns[2], 3, M);
        op(high | 0x07, ns[3], 6, M);
        if !store {
            op(high | 0x09, ns[4], 2, M);
        }
        op(high | 0x0D, ns[5], 4, M);
        op(high | 0x0F, ns[6], 5, M);
        op(high | 0x11, ns[7], if store { 6 } else { 5 }, if store { M } else { M | IDX });
        op(high | 0x12, ns[8], 5, M);
        op(high | 0x13, ns[9], 7, M);
        op(high | 0x15, ns[10], 4, M);
        op(high | 0x17, ns[11], 6, M);
        op(high | 0x19, ns[12], if store { 5 } else { 4 }, if store { M } else { M | IDX });
        op(high | 0x1D, ns[13], if store { 5 } else { 4 }, if store { M } else { M | IDX });
        op(high | 0x1F, ns[14], 5, M);
    };

    group1(0x00, "ora", false, &mut op);
    group1(0x20, "and", false, &mut op);
    group1(0x40, "eor", false, &mut op);
    group1(0x60, "adc", false, &mut op);
    group1(0x80, "sta", true, &mut op);
    group1(0xA0, "lda", false, &mut op);
    group1(0xC0, "cmp", false, &mut op);
    group1(0xE0, "sbc", false, &mut op);

    // ASL ROL LSR ROR on A and memory.
    let shift = |high: u8, n_a: &'static str, n_dp: &'static str, n_abs: &'static str, n_dpx: &'static str, n_absx: &'static str, op: &mut dyn FnMut(u8, &'static str, u8, u8)| {
        op(high | 0x0A, n_a, 2, 0);
        op(high | 0x06, n_dp, 5, RMW);
        op(high | 0x0E, n_abs, 6, RMW);
        op(high | 0x16, n_dpx, 6, RMW);
        op(high | 0x1E, n_absx, 7, RMW);
    };
    shift(0x00, "asl a", "asl dp", "asl abs", "asl dp,x", "asl abs,x", &mut op);
    shift(0x20, "rol a", "rol dp", "rol abs", "rol dp,x", "rol abs,x", &mut op);
    shift(0x40, "lsr a", "lsr dp", "lsr abs", "lsr dp,x", "lsr abs,x", &mut op);
    shift(0x60, "ror a", "ror dp", "ror abs", "ror dp,x", "ror abs,x", &mut op);

    op(0x1A, "inc a", 2, 0);
    op(0xE6, "inc dp", 5, RMW);
    op(0xEE, "inc abs", 6, RMW);
    op(0xF6, "inc dp,x", 6, RMW);
    op(0xFE, "inc abs,x", 7, RMW);
    op(0x3A, "dec a", 2, 0);
    op(0xC6, "dec dp", 5, RMW);
    op(0xCE, "dec abs", 6, RMW);
    op(0xD6, "dec dp,x", 6, RMW);
    op(0xDE, "dec abs,x", 7, RMW);
    op(0x04, "tsb dp", 5, RMW);
    op(0x0C, "tsb abs", 6, RMW);
    op(0x14, "trb dp", 5, RMW);
    op(0x1C, "trb abs", 6, RMW);

    op(0x24, "bit dp", 3, M);
    op(0x2C, "bit abs", 4, M);
    op(0x34, "bit dp,x", 4, M);
    op(0x3C, "bit abs,x", 4, M | IDX);
    op(0x89, "bit #imm", 2, M);

    op(0x64, "stz dp", 3, M);
    op(0x74, "stz dp,x", 4, M);
    op(0x9C, "stz abs", 4, M);
    op(0x9E, "stz abs,x", 5, M);

    op(0xA2, "ldx #imm", 2, X);
    op(0xA6, "ldx dp", 3, X);
    op(0xAE, "ldx abs", 4, X);
    op(0xB6, "ldx dp,y", 4, X);
    op(0xBE, "ldx abs,y", 4, X | IDX);
    op(0xA0, "ldy #imm", 2, X);
    op(0xA4, "ldy dp", 3, X);
    op(0xAC, "ldy abs", 4, X);
    op(0xB4, "ldy dp,x", 4, X);
    op(0xBC, "ldy abs,x", 4, X | IDX);
    op(0x86, "stx dp", 3, X);
    op(0x8E, "stx abs", 4, X);
    op(0x96, "stx dp,y", 4, X);
    op(0x84, "sty dp", 3, X);
    op(0x8C, "sty abs", 4, X);
    op(0x94, "sty dp,x", 4, X);
    op(0xE0, "cpx #imm", 2, X);
    op(0xE4, "cpx dp", 3, X);
    op(0xEC, "cpx abs", 4, X);
    op(0xC0, "cpy #imm", 2, X);
    op(0xC4, "cpy dp", 3, X);
    op(0xCC, "cpy abs", 4, X);

    op(0x10, "bpl", 2, BR);
    op(0x30, "bmi", 2, BR);
    op(0x50, "bvc", 2, BR);
    op(0x70, "bvs", 2, BR);
    op(0x90, "bcc", 2, BR);
    op(0xB0, "bcs", 2, BR);
    op(0xD0, "bne", 2, BR);
    op(0xF0, "beq", 2, BR);
    op(0x80, "bra", 3, 0);
    op(0x82, "brl", 4, 0);

    op(0x4C, "jmp abs", 3, 0);
    op(0x5C, "jml long", 4, 0);
    op(0x6C, "jmp (abs)", 5, 0);
    op(0x7C, "jmp (abs,x)", 6, 0);
    op(0xDC, "jml [abs]", 6, 0);
    op(0x20, "jsr abs", 6, 0);
    op(0xFC, "jsr (abs,x)", 8, 0);
    op(0x22, "jsl long", 8, 0);
    op(0x60, "rts", 6, 0);
    op(0x6B, "rtl", 6, 0);
    op(0x40, "rti", 7, 0);
    op(0x00, "brk", 8, 0);
    op(0x02, "cop", 8, 0);

    op(0x18, "clc", 2, 0);
    op(0x38, "sec", 2, 0);
    op(0x58, "cli", 2, 0);
    op(0x78, "sei", 2, 0);
    op(0xB8, "clv", 2, 0);
    op(0xD8, "cld", 2, 0);
    op(0xF8, "sed", 2, 0);
    op(0xC2, "rep #imm", 3, 0);
    op(0xE2, "sep #imm", 3, 0);
    op(0xFB, "xce", 2, 0);

    op(0xCA, "dex", 2, 0);
    op(0x88, "dey", 2, 0);
    op(0xE8, "inx", 2, 0);
    op(0xC8, "iny", 2, 0);
    op(0xAA, "tax", 2, 0);
    op(0xA8, "tay", 2, 0);
    op(0x8A, "txa", 2, 0);
    op(0x98, "tya", 2, 0);
    op(0x9A, "txs", 2, 0);
    op(0xBA, "tsx", 2, 0);
    op(0x9B, "txy", 2, 0);
    op(0xBB, "tyx", 2, 0);
    op(0x5B, "tcd", 2, 0);
    op(0x7B, "tdc", 2, 0);
    op(0x1B, "tcs", 2, 0);
    op(0x3B, "tsc", 2, 0);
    op(0xEB, "xba", 3, 0);

    op(0x48, "pha", 3, M);
    op(0x68, "pla", 4, M);
    op(0xDA, "phx", 3, X);
    op(0xFA, "plx", 4, X);
    op(0x5A, "phy", 3, X);
    op(0x7A, "ply", 4, X);
    op(0x08, "php", 3, 0);
    op(0x28, "plp", 4, 0);
    op(0x8B, "phb", 3, 0);
    op(0xAB, "plb", 4, 0);
    op(0x0B, "phd", 4, 0);
    op(0x2B, "pld", 5, 0);
    op(0x4B, "phk", 3, 0);
    op(0xF4, "pea", 5, 0);
    op(0xD4, "pei (dp)", 6, 0);
    op(0x62, "per", 6, 0);

    op(0x54, "mvn", 7, 0); // per byte moved
    op(0x44, "mvp", 7, 0); // per byte moved
    op(0xEA, "nop", 2, 0);
    op(0x42, "wdm", 2, 0);
    op(0xDB, "stp", 3, 0);
    op(0xCB, "wai", 3, 0);

    for (i, n) in name.iter().enumerate() {
        if n.is_empty() {
            panic!("opcode {:x} missing", i);
        }
    }

    for i in 0..256 {
        by_name.insert(key(name[i], "").expect("a name of 16 letters at most"), i as u8);
    }

    Table { base, flags, name, by_name }
}

/// CPU cycles for one execution.
///
/// * `m16`: 16-bit accumulator (M=0)
/// * `x16`: 16-bit index registers (X=0)
/// * `taken`: for a conditional branch, whether it is taken
pub fn cycles(opcode: u8, m16: bool, x16: bool, taken: bool) -> u32 {
    let t = table();
    let i = opcode as usize;
    let f = t.flags[i];
    let mut c = t.base[i] as u32;
    if m16 && (f & M) != 0 {
        c += 1;
    }
    if m16 && (f & RMW) != 0 {
        c += 2;
    }
    if x16 && (f & X) != 0 {
        c += 1;
    }
    if x16 && (f & IDX) != 0 {
        c += 1;
    }
    if taken && (f & BR) != 0 {
        c += 1;
    }
    c
}

/// Opcode for a mnemonic and an addressing mode, or `None`.
pub fn opcode(mnemonic: &str, mode: &str) -> Option<u8> {
    table().by_name.get(&key(mnemonic, mode)?).copied()
}

/// `"mnemonic mode"` as one number, `None` where it is longer than any name of an instruction.
fn key(mnemonic: &str, mode: &str) -> Option<u128> {
    let mut text = [0u8; 16];
    let end = mnemonic.len();
    text.get_mut(..end)?.copy_from_slice(mnemonic.as_bytes());
    if !mode.is_empty() {
        *text.get_mut(end)? = b' ';
        text.get_mut(end + 1..end + 1 + mode.len())?.copy_from_slice(mode.as_bytes());
    }
    Some(u128::from_le_bytes(text))
}

/// Addressing mode of a ca65 operand as dampf writes it: `#$0001` immediate, `f:x` long,
/// `z:x` direct page, `[dampf_ptr],y`, `x,x`, a plain symbol absolute; branches, JSL and JMP are
/// recognised by their mnemonic.
pub fn mode(mnemonic: &str, operand: Option<&str>) -> &'static str {
    let Some(operand) = operand else {
        return "";
    };
    if mnemonic == "mvn" || mnemonic == "mvp" {
        return ""; // the two-bank operand is not an addressing mode in the cycle table
    }
    let o = operand.trim();
    if o == "a" {
        return "a";
    }
    if o.starts_with('#') {
        return "#imm";
    }
    if mnemonic == "jsl" || mnemonic == "jml" {
        return "long";
    }
    if o.starts_with("f:") {
        return if o.ends_with(",x") { "long,x" } else { "long" };
    }
    if o.starts_with('[') {
        return if o.ends_with(",y") { "[dp],y" } else { "[dp]" };
    }
    if (mnemonic == "jmp" || mnemonic == "jsr") && o.starts_with('(') {
        // A jump table: JMP (table,X).
        return if o.ends_with(",x)") { "(abs,x)" } else { "(abs)" };
    }
    let dp = o.starts_with("z:");
    if o.ends_with(",x") {
        return if dp { "dp,x" } else { "abs,x" };
    }
    if o.ends_with(",y") {
        return if dp { "dp,y" } else { "abs,y" };
    }
    // Branches with no operand text get "" (an instruction can still have an operand label here
    // — a label is not recognised as absolute; mirror Java's test on the flag).
    if is_conditional_branch_mnemonic(mnemonic) || mnemonic == "bra" || mnemonic == "brl" {
        return "";
    }
    if dp { "dp" } else { "abs" }
}

fn is_conditional_branch_mnemonic(mn: &str) -> bool {
    matches!(mn, "bpl" | "bmi" | "bvc" | "bvs" | "bcc" | "bcs" | "bne" | "beq")
}

/// Whether an indexed read that crosses a page costs one cycle more with 8-bit index registers.
pub fn page_crossing(opcode: u8) -> bool {
    (table().flags[opcode as usize] & IDX) != 0
}

pub fn is_conditional_branch(opcode: u8) -> bool {
    (table().flags[opcode as usize] & BR) != 0
}

/// `"mnemonic"` or `"mnemonic mode"`, for reports.
pub fn name(opcode: u8) -> &'static str {
    table().name[opcode as usize]
}

/// Instruction length in bytes. Immediates depend on the processor state.
pub fn length(opcode: u8, m16: bool, x16: bool) -> u32 {
    let n = name(opcode);
    if n.ends_with("#imm") {
        if n.starts_with("rep") || n.starts_with("sep") {
            return 2;
        }
        let index = n.starts_with("ldx") || n.starts_with("ldy") || n.starts_with("cpx") || n.starts_with("cpy");
        let wide = if index { x16 } else { m16 };
        return if wide { 3 } else { 2 };
    }
    if n.ends_with(" long") || n.ends_with(" long,x") || n.starts_with("jsl") {
        return 4;
    }
    if n.contains("abs") || n.starts_with("pea") || n.starts_with("per") || n.starts_with("brl") {
        return 3;
    }
    let f = table().flags[opcode as usize];
    if n.contains("dp")
        || n.contains("sr,s")
        || (n.starts_with('b') && (f & BR) != 0)
        || n == "bra"
        || n == "brk"
        || n == "cop"
        || n == "mvn"
        || n == "mvp"
        || n == "wdm"
    {
        return if n == "mvn" || n == "mvp" { 3 } else { 2 };
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_covers_every_opcode_once() {
        let t = table();
        let mut seen = [false; 256];
        for &op in t.by_name.values() {
            assert!(!seen[op as usize], "opcode {:x} is in by_name twice", op);
            seen[op as usize] = true;
        }
        for (i, &s) in seen.iter().enumerate() {
            assert!(s, "opcode {:x} missing from table", i);
        }
    }

    #[test]
    fn known_opcodes() {
        assert_eq!(opcode("rtl", ""), Some(0x6B));
        assert_eq!(opcode("sep", "#imm"), Some(0xE2));
        assert_eq!(opcode("lda", "#imm"), Some(0xA9));
        assert_eq!(opcode("sta", "abs"), Some(0x8D));
        assert_eq!(opcode("sta", "long"), Some(0x8F));
        assert_eq!(opcode("bra", ""), Some(0x80));
        assert_eq!(opcode("jsl", "long"), Some(0x22));
        assert_eq!(opcode("jml", "long"), Some(0x5C));
        assert_eq!(opcode("mvn", ""), Some(0x54));
    }

    #[test]
    fn cycles_m16_adds_one_for_m_flag() {
        // lda #imm: base 2 + M -> 3 cycles with m16.
        let op = opcode("lda", "#imm").unwrap();
        assert_eq!(cycles(op, false, true, false), 2);
        assert_eq!(cycles(op, true, true, false), 3);
    }

    #[test]
    fn cycles_rmw_adds_two_with_m16() {
        // asl dp: base 5, RMW -> 7 with m16.
        let op = opcode("asl", "dp").unwrap();
        assert_eq!(cycles(op, false, true, false), 5);
        assert_eq!(cycles(op, true, true, false), 7);
    }

    #[test]
    fn cycles_x_adds_one_for_x_flag() {
        // ldx #imm: base 2 + X -> 3 with x16.
        let op = opcode("ldx", "#imm").unwrap();
        assert_eq!(cycles(op, true, false, false), 2);
        assert_eq!(cycles(op, true, true, false), 3);
    }

    #[test]
    fn cycles_idx_always_paid_with_x16() {
        // lda abs,x: base 4 + M + IDX (load, not store).
        let op = opcode("lda", "abs,x").unwrap();
        assert_eq!(cycles(op, false, false, false), 4);
        assert_eq!(cycles(op, true, true, false), 6); // +M +IDX
    }

    #[test]
    fn cycles_branch_plus_one_if_taken() {
        let op = opcode("bne", "").unwrap();
        assert_eq!(cycles(op, true, true, false), 2);
        assert_eq!(cycles(op, true, true, true), 3);
    }

    #[test]
    fn length_immediate_depends_on_width() {
        let op = opcode("lda", "#imm").unwrap();
        assert_eq!(length(op, true, true), 3); // 16-bit A
        assert_eq!(length(op, false, true), 2);
        let opx = opcode("ldx", "#imm").unwrap();
        assert_eq!(length(opx, true, true), 3); // 16-bit X
        assert_eq!(length(opx, true, false), 2);
        // SEP/REP always 2.
        let rep = opcode("rep", "#imm").unwrap();
        assert_eq!(length(rep, true, true), 2);
    }

    #[test]
    fn length_long_absolute_direct_page() {
        assert_eq!(length(opcode("lda", "long").unwrap(), true, true), 4);
        assert_eq!(length(opcode("lda", "abs").unwrap(), true, true), 3);
        assert_eq!(length(opcode("lda", "dp").unwrap(), true, true), 2);
        assert_eq!(length(opcode("rtl", "").unwrap(), true, true), 1);
    }

    #[test]
    fn mode_recognises_the_dampf_forms() {
        assert_eq!(mode("lda", Some("#$0001")), "#imm");
        assert_eq!(mode("lda", Some("z:dampf_frame+2")), "dp");
        assert_eq!(mode("lda", Some("_u8a")), "abs");
        assert_eq!(mode("lda", Some("f:$002100")), "long");
        assert_eq!(mode("lda", Some("f:$002100,x")), "long,x");
        assert_eq!(mode("lda", Some("[dampf_ptr],y")), "[dp],y");
        assert_eq!(mode("lda", Some("_g,x")), "abs,x");
        assert_eq!(mode("jmp", Some("(table,x)")), "(abs,x)");
        assert_eq!(mode("jmp", Some("(h)")), "(abs)");
        assert_eq!(mode("bne", Some("L1")), "");
        assert_eq!(mode("rtl", None), "");
        assert_eq!(mode("jsl", Some("dampf_mul16")), "long");
    }

    #[test]
    fn is_conditional_branch_matches_mnemonic_set() {
        assert!(is_conditional_branch(opcode("bne", "").unwrap()));
        assert!(is_conditional_branch(opcode("beq", "").unwrap()));
        assert!(!is_conditional_branch(opcode("bra", "").unwrap()));
        assert!(!is_conditional_branch(opcode("jmp", "abs").unwrap()));
    }
}
