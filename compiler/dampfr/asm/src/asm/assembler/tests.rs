use super::*;

#[test]
fn tiny_section() {
    let src = "        .segment \"CODE\"\nfoo:\n        rtl\n";
    let obj = assemble("t.s", src, &[]).unwrap();
    assert_eq!(obj.section("CODE").unwrap().bytes, vec![0x6B]);
    assert!(obj.has_symbol("foo"));
}

#[test]
fn immediate_8_and_16() {
    let src = "        .segment \"CODE\"\n        sep #$20\n        .a8\n        lda #$2A\n        .a16\n        lda #$1234\n";
    let obj = assemble("t.s", src, &[]).unwrap();
    // sep #$20 → E2 20; lda #$2A → A9 2A; lda #$1234 → A9 34 12
    assert_eq!(obj.section("CODE").unwrap().bytes, vec![0xE2, 0x20, 0xA9, 0x2A, 0xA9, 0x34, 0x12]);
}

#[test]
fn store_abs() {
    let src = "        .segment \"CODE\"\nfoo:\n        sta $7E0000\n";
    let obj = assemble("t.s", src, &[]).unwrap();
    // long store
    assert_eq!(obj.section("CODE").unwrap().bytes, vec![0x8F, 0x00, 0x00, 0x7E]);
}

#[test]
fn errors_name_the_line() {
    let fails = |line: &str| assemble("t.s", &format!("        .segment \"C_f\"\n{line}\n"), &[]).unwrap_err();
    assert_eq!(fails("        sep #$123"), "t.s:2: the value 291 does not fit into 1 byte(s) (immediate) (sep #$123)");
    assert_eq!(fails("        lda (1"), "t.s:2: missing ')': (1 (lda (1)");
    assert_eq!(fails("        .segment C_g"), "t.s:2: expected a string: C_g (.segment C_g)");
    assert_eq!(fails("        .include \"x.s\""), "t.s:2: unknown directive .include (.include \"x.s\")");
    assert_eq!(fails("        .segment \"BSS\"\n        .res 2\n        .byte 1"),
        "t.s:4: data after .res without contents in BSS (.byte 1)");
}

#[test]
fn the_bytes_of_each_line() {
    let obj = assemble("t.s", "        .segment \"C_f\"\nf:\n@a:     lda #1\n        rtl\n", &[]).unwrap();
    let line = |line, offset, size| AsmLine { line, section: "C_f".to_string(), offset, size };
    assert_eq!(obj.asm_lines, vec![line(3, 0, 3), line(4, 3, 1)]);
}

#[test]
fn label_and_code_same_line() {
    assert_eq!(split_label_and_code("@bss:   sep     #$20"),
        Some(("@bss".to_string(), "sep     #$20".to_string())));
    assert_eq!(split_label_and_code("reset:"), None);
    assert_eq!(split_label_and_code("foo:   bar"), Some(("foo".to_string(), "bar".to_string())));
}
