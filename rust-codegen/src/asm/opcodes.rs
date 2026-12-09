//! 65816 opcode table. Ported from `dampf.target.Cycles65816` — only the `(mnemonic, mode) →
//! opcode` map and the instruction length. Cycle counts are not needed for byte-identity.

use std::sync::OnceLock;

fn table() -> &'static [(&'static str, u8)] {
    static TABLE: OnceLock<Vec<(&'static str, u8)>> = OnceLock::new();
    TABLE.get_or_init(build).as_slice()
}

fn build() -> Vec<(&'static str, u8)> {
    let mut v: Vec<(&'static str, u8)> = Vec::new();
    let mut add = |name: &'static str, op: u8| v.push((name, op));

    // group1: ora/and/eor/adc/sta/lda/cmp/sbc (low 5 bits = mode)
    let g1 = |add: &mut dyn FnMut(&'static str, u8), high: u8, names: [&'static str; 15], store: bool| {
        let (ora_dpx, sr_s, dp, idpdp, imm, abs, long, dpy, ind, srsy, dpx, idpdpy, absy, absx, longx) = (
            names[0], names[1], names[2], names[3], names[4], names[5], names[6], names[7],
            names[8], names[9], names[10], names[11], names[12], names[13], names[14],
        );
        add(ora_dpx, high | 0x01);
        add(sr_s, high | 0x03);
        add(dp, high | 0x05);
        add(idpdp, high | 0x07);
        if !store { add(imm, high | 0x09); }
        add(abs, high | 0x0D);
        add(long, high | 0x0F);
        add(dpy, high | 0x11);
        add(ind, high | 0x12);
        add(srsy, high | 0x13);
        add(dpx, high | 0x15);
        add(idpdpy, high | 0x17);
        add(absy, high | 0x19);
        add(absx, high | 0x1D);
        add(longx, high | 0x1F);
    };
    g1(&mut add, 0x00,
       ["ora (dp,x)", "ora sr,s", "ora dp", "ora [dp]", "ora #imm", "ora abs", "ora long",
        "ora (dp),y", "ora (dp)", "ora (sr,s),y", "ora dp,x", "ora [dp],y", "ora abs,y",
        "ora abs,x", "ora long,x"], false);
    g1(&mut add, 0x20,
       ["and (dp,x)", "and sr,s", "and dp", "and [dp]", "and #imm", "and abs", "and long",
        "and (dp),y", "and (dp)", "and (sr,s),y", "and dp,x", "and [dp],y", "and abs,y",
        "and abs,x", "and long,x"], false);
    g1(&mut add, 0x40,
       ["eor (dp,x)", "eor sr,s", "eor dp", "eor [dp]", "eor #imm", "eor abs", "eor long",
        "eor (dp),y", "eor (dp)", "eor (sr,s),y", "eor dp,x", "eor [dp],y", "eor abs,y",
        "eor abs,x", "eor long,x"], false);
    g1(&mut add, 0x60,
       ["adc (dp,x)", "adc sr,s", "adc dp", "adc [dp]", "adc #imm", "adc abs", "adc long",
        "adc (dp),y", "adc (dp)", "adc (sr,s),y", "adc dp,x", "adc [dp],y", "adc abs,y",
        "adc abs,x", "adc long,x"], false);
    g1(&mut add, 0x80,
       ["sta (dp,x)", "sta sr,s", "sta dp", "sta [dp]", "sta #imm", "sta abs", "sta long",
        "sta (dp),y", "sta (dp)", "sta (sr,s),y", "sta dp,x", "sta [dp],y", "sta abs,y",
        "sta abs,x", "sta long,x"], true);
    g1(&mut add, 0xA0,
       ["lda (dp,x)", "lda sr,s", "lda dp", "lda [dp]", "lda #imm", "lda abs", "lda long",
        "lda (dp),y", "lda (dp)", "lda (sr,s),y", "lda dp,x", "lda [dp],y", "lda abs,y",
        "lda abs,x", "lda long,x"], false);
    g1(&mut add, 0xC0,
       ["cmp (dp,x)", "cmp sr,s", "cmp dp", "cmp [dp]", "cmp #imm", "cmp abs", "cmp long",
        "cmp (dp),y", "cmp (dp)", "cmp (sr,s),y", "cmp dp,x", "cmp [dp],y", "cmp abs,y",
        "cmp abs,x", "cmp long,x"], false);
    g1(&mut add, 0xE0,
       ["sbc (dp,x)", "sbc sr,s", "sbc dp", "sbc [dp]", "sbc #imm", "sbc abs", "sbc long",
        "sbc (dp),y", "sbc (dp)", "sbc (sr,s),y", "sbc dp,x", "sbc [dp],y", "sbc abs,y",
        "sbc abs,x", "sbc long,x"], false);

    // shift group: asl/rol/lsr/ror
    let shift = |add: &mut dyn FnMut(&'static str, u8), high: u8, names: [&'static str; 5]| {
        add(names[0], high | 0x0A);
        add(names[1], high | 0x06);
        add(names[2], high | 0x0E);
        add(names[3], high | 0x16);
        add(names[4], high | 0x1E);
    };
    shift(&mut add, 0x00, ["asl a", "asl dp", "asl abs", "asl dp,x", "asl abs,x"]);
    shift(&mut add, 0x20, ["rol a", "rol dp", "rol abs", "rol dp,x", "rol abs,x"]);
    shift(&mut add, 0x40, ["lsr a", "lsr dp", "lsr abs", "lsr dp,x", "lsr abs,x"]);
    shift(&mut add, 0x60, ["ror a", "ror dp", "ror abs", "ror dp,x", "ror abs,x"]);

    // inc / dec
    add("inc a", 0x1A); add("inc dp", 0xE6); add("inc abs", 0xEE); add("inc dp,x", 0xF6); add("inc abs,x", 0xFE);
    add("dec a", 0x3A); add("dec dp", 0xC6); add("dec abs", 0xCE); add("dec dp,x", 0xD6); add("dec abs,x", 0xDE);
    add("tsb dp", 0x04); add("tsb abs", 0x0C); add("trb dp", 0x14); add("trb abs", 0x1C);

    // bit
    add("bit dp", 0x24); add("bit abs", 0x2C); add("bit dp,x", 0x34); add("bit abs,x", 0x3C); add("bit #imm", 0x89);

    // stz
    add("stz dp", 0x64); add("stz dp,x", 0x74); add("stz abs", 0x9C); add("stz abs,x", 0x9E);

    // index registers
    add("ldx #imm", 0xA2); add("ldx dp", 0xA6); add("ldx abs", 0xAE); add("ldx dp,y", 0xB6); add("ldx abs,y", 0xBE);
    add("ldy #imm", 0xA0); add("ldy dp", 0xA4); add("ldy abs", 0xAC); add("ldy dp,x", 0xB4); add("ldy abs,x", 0xBC);
    add("stx dp", 0x86); add("stx abs", 0x8E); add("stx dp,y", 0x96);
    add("sty dp", 0x84); add("sty abs", 0x8C); add("sty dp,x", 0x94);
    add("cpx #imm", 0xE0); add("cpx dp", 0xE4); add("cpx abs", 0xEC);
    add("cpy #imm", 0xC0); add("cpy dp", 0xC4); add("cpy abs", 0xCC);

    // branches
    add("bpl", 0x10); add("bmi", 0x30); add("bvc", 0x50); add("bvs", 0x70);
    add("bcc", 0x90); add("bcs", 0xB0); add("bne", 0xD0); add("beq", 0xF0);
    add("bra", 0x80); add("brl", 0x82);

    // jumps + subroutines
    add("jmp abs", 0x4C); add("jml long", 0x5C); add("jmp (abs)", 0x6C); add("jmp (abs,x)", 0x7C);
    add("jml [abs]", 0xDC); add("jsr abs", 0x20); add("jsr (abs,x)", 0xFC); add("jsl long", 0x22);
    add("rts", 0x60); add("rtl", 0x6B); add("rti", 0x40);
    add("brk", 0x00); add("cop", 0x02);

    // status bits + rep/sep
    add("clc", 0x18); add("sec", 0x38); add("cli", 0x58); add("sei", 0x78);
    add("clv", 0xB8); add("cld", 0xD8); add("sed", 0xF8);
    add("rep #imm", 0xC2); add("sep #imm", 0xE2); add("xce", 0xFB);

    // transfers
    add("dex", 0xCA); add("dey", 0x88); add("inx", 0xE8); add("iny", 0xC8);
    add("tax", 0xAA); add("tay", 0xA8); add("txa", 0x8A); add("tya", 0x98);
    add("txs", 0x9A); add("tsx", 0xBA); add("txy", 0x9B); add("tyx", 0xBB);
    add("tcd", 0x5B); add("tdc", 0x7B); add("tcs", 0x1B); add("tsc", 0x3B);
    add("xba", 0xEB);

    // push / pull
    add("pha", 0x48); add("pla", 0x68); add("phx", 0xDA); add("plx", 0xFA);
    add("phy", 0x5A); add("ply", 0x7A); add("php", 0x08); add("plp", 0x28);
    add("phb", 0x8B); add("plb", 0xAB); add("phd", 0x0B); add("pld", 0x2B);
    add("phk", 0x4B); add("pea", 0xF4); add("pei (dp)", 0xD4); add("per", 0x62);

    // block moves and oddments
    add("mvn", 0x54); add("mvp", 0x44);
    add("nop", 0xEA); add("wdm", 0x42); add("stp", 0xDB); add("wai", 0xCB);

    v
}

/// Look up `(mnemonic, mode)` → opcode. `mode` is as in `dampf.target.Cycles65816`:
/// empty for implied/branch, `"a"` for accumulator, `"#imm"`, `"dp"`, `"abs"`, `"long"`,
/// `"dp,x"`, `"abs,x"`, `"long,x"`, `"dp,y"`, `"abs,y"`, `"(dp)"`, `"(dp,x)"`, `"(dp),y"`,
/// `"[dp]"`, `"[dp],y"`, `"(abs)"`, `"(abs,x)"`, `"[abs]"`, `"sr,s"`, `"(sr,s),y"`.
/// Returns `None` if no such form exists.
pub fn opcode(mnemonic: &str, mode: &str) -> Option<u8> {
    let key = if mode.is_empty() { mnemonic.to_string() } else { format!("{mnemonic} {mode}") };
    table().iter().find_map(|&(n, op)| if n == key { Some(op) } else { None })
}

/// Check that the 256-entry table is complete (sanity for tests).
pub fn table_is_complete() -> bool {
    let mut seen = [false; 256];
    for &(_, op) in table() {
        if seen[op as usize] { return false; }
        seen[op as usize] = true;
    }
    seen.iter().all(|&x| x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_covers_all_256_opcodes() {
        assert!(table_is_complete(), "opcode table missing or duplicate");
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
}
