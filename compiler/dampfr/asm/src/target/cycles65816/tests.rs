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
