use super::*;

fn p(mn: &str, t: &str) -> LOperand { LOperand::parse(mn, t) }

#[test]
fn parse_acc_imm() {
    assert_eq!(p("asl", "a"), LOperand::Acc(Acc));
    assert_eq!(p("lda", "#$0010"), LOperand::Imm(Imm::new("$0010")));
}

#[test]
fn parse_mem_direct_absolute_long() {
    assert_eq!(p("lda", "z:dampf_frame+0").as_mem().unwrap().width, Width::Dp);
    assert_eq!(p("lda", "a:_g").as_mem().unwrap().width, Width::Abs);
    assert_eq!(p("lda", "f:_g").as_mem().unwrap().width, Width::Long);
    assert_eq!(p("lda", "_g").as_mem().unwrap().width, Width::None);
}

#[test]
fn parse_mem_with_offset_and_index() {
    let m = p("lda", "z:dampf_frame+4,x");
    let mem = m.as_mem().unwrap();
    assert_eq!(mem.base, "dampf_frame");
    assert_eq!(mem.offset, 4);
    assert_eq!(mem.index, Index::X);
    assert!(mem.frame());
    assert_eq!(mem.frame_offset(), -1); // indexed, not a direct frame place
}

#[test]
fn parse_indirect_with_y() {
    let m = p("lda", "[dampf_ptr],y");
    let mem = m.as_mem().unwrap();
    assert_eq!(mem.base, "dampf_ptr");
    assert_eq!(mem.offset, 0);
    assert_eq!(mem.index, Index::Y);
    assert!(mem.indirect);
}

#[test]
fn parse_label_for_branches() {
    assert_eq!(p("bne", "@L0"), LOperand::Label(Label::new("@L0")));
    assert_eq!(p("jsl", "dampf_mul16"), LOperand::Label(Label::new("dampf_mul16")));
}

#[test]
fn roundtrip_text() {
    for (mn, t) in [
        ("lda", "a"),
        ("lda", "#$0010"),
        ("lda", "_g"),
        ("lda", "z:dampf_frame+0"),
        ("lda", "a:_g"),
        ("lda", "f:_g"),
        ("lda", "z:dampf_frame+4,x"),
        ("lda", "_t,y"),
        ("sta", "[dampf_ptr],y"),
        ("bne", "@L0"),
    ] {
        let op = LOperand::parse(mn, t);
        assert_eq!(op.text(), t, "mn={mn} t={t}");
    }
}

#[test]
fn frame_offset_direct_only() {
    let direct = Mem::new(Width::Dp, "dampf_frame", 2, Index::None, false);
    assert_eq!(direct.frame_offset(), 2);
    let indexed = Mem::new(Width::Dp, "dampf_frame", 2, Index::X, false);
    assert_eq!(indexed.frame_offset(), -1);
}

#[test]
fn mem_plus_moves_owner_word() {
    let m = Mem::new(Width::Dp, "dampf_frame", 0, Index::None, false)
        .owned(Owner { key: "v".into(), incoming: false, word: 0 });
    let m2 = m.plus(2);
    assert_eq!(m2.offset, 2);
    assert_eq!(m2.owner.as_ref().unwrap().word, 2);
}

#[test]
fn imm_value() {
    assert_eq!(Imm::new("$00FF").value(), Some(0x00FF));
    assert_eq!(Imm::new(".loword(_x)").value(), None);
}

#[test]
fn eq_ignores_owner() {
    let a = Mem::new(Width::Dp, "dampf_frame", 0, Index::None, false);
    let b = a.clone().owned(Owner { key: "k".into(), incoming: false, word: 0 });
    assert_eq!(a, b);
}

#[test]
fn unparseable_is_raw() {
    let op = LOperand::parse("jmp", "(.loword(table),x)");
    match op {
        LOperand::Raw(r) => assert_eq!(r.text, "(.loword(table),x)"),
        other => panic!("expected Raw, got {other:?}"),
    }
}
