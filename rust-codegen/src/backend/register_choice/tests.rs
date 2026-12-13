//! Unit tests for [`register_choice`](super) — the Rust port of
//! `dampf.backend.RegisterChoice`. The fixtures build an [`Analysis`] and [`LFunction`] by hand:
//! slice-3j is standalone, so no `PlaceColouring::analyse` entry point is called here.

use super::*;
use crate::backend::place_colouring::{Access, BitSet, Group, Place, PlaceKey};
use crate::lir::{
    Builder, DirectiveKind, LDirective, LLabel, LInstr, LItem, LOperand, Mem, Owner,
};

// ---------------------------------------------------------------- helpers

fn dir_proc(name: &str) -> LItem {
    LItem::Directive(LDirective {
        kind: DirectiveKind::Proc, label: None, args: vec![name.to_string()], comment: None,
        text: format!(".proc {name}"),
    })
}

fn dir_endproc() -> LItem {
    LItem::Directive(LDirective {
        kind: DirectiveKind::EndProc, label: None, args: vec![], comment: None,
        text: ".endproc".to_string(),
    })
}

fn label(name: &str) -> LItem {
    LItem::Label(LLabel { name: name.to_string(), text: format!("{name}:") })
}

fn ins(mn: &str, op: Option<&str>) -> LInstr {
    LInstr::new_full(mn, op.map(str::to_string), None, true, true, false)
}

fn ins_i(mn: &str, op: Option<&str>) -> LItem {
    LItem::Instr(ins(mn, op))
}

/// Frame-place operand `z:dampf_frame+<off>` with an owner.
fn frame_mem(key: &str, word: i32, off: i32) -> Mem {
    Mem::new(crate::lir::Width::Dp, crate::lir::FRAME, off, crate::lir::Index::None, false)
        .owned(Owner { key: key.to_string(), incoming: false, word })
}

fn frame_op(key: &str, word: i32, off: i32) -> String {
    frame_mem(key, word, off).text()
}

/// Build a mnemonic+frame-place instruction tagged with the owner.
fn ins_frame(mn: &str, key: &str, word: i32, off: i32) -> LItem {
    // The operand text round-trips through `LOperand::parse`, but the parser does not restore
    // the `owner`. So we attach the owner to the operand by parsing through `Mem` (round-trip
    // is text-only) and handle the owner lookup via `Analysis.owner_group` + `has_group`-style
    // tests. Simpler: set operand text, and have the test's Analysis map `(key, incoming)` to
    // the group index. Owner on the Mem itself is not needed because the port looks up by
    // `LInstr.op()` which re-parses — this is what the real selector produces too.
    LItem::Instr(ins(mn, Some(&frame_op(key, word, off))))
}

fn fn_from(items: Vec<LItem>) -> LFunction {
    let mut b = Builder::new();
    b.add(dir_proc("f")).unwrap();
    for it in items { b.add(it).unwrap(); }
    b.add(dir_endproc()).unwrap();
    let unit = b.finish().unwrap();
    unit.functions().next().cloned().unwrap()
}

/// Build an [`Analysis`] with one 2-byte group whose frame operand text is `"z:dampf_frame+0"`
/// (word 0). Tests pass `_key` unused for now — a future multi-group fixture can grow on this.
/// Populates `access` for every frame operand that mentions `dampf_frame+0`.
fn analysis_one_group(lf: &LFunction, _key: &str) -> Analysis {
    let p0 = Place { key: PlaceKey(0), incoming: false };
    let mut g = Group { members: vec![p0], bytes: 2, index: 0, ..Group::new() };
    g.first = 0;
    let mut group_of = std::collections::HashMap::new();
    group_of.insert(p0, 0);
    let mut place_at_op: std::collections::HashMap<String, (usize, i32)> = std::collections::HashMap::new();
    // Treat `z:dampf_frame+0` as word 0 of group 0 (2-byte group).
    place_at_op.insert("z:dampf_frame+0".to_string(), (0, 0));
    let by_unit = vec![0, 0];
    let mut access: std::collections::HashMap<usize, Access> = std::collections::HashMap::new();
    let mut live_in: std::collections::HashMap<usize, BitSet> = std::collections::HashMap::new();
    let mut flat = 0usize;
    for (bi, b) in lf.blocks.iter().enumerate() {
        live_in.insert(bi, BitSet::new());
        for it in &b.items {
            if let LItem::Instr(i) = it {
                if let Some(LOperand::Mem(m)) = i.op() {
                    if m.frame() && m.base == crate::lir::FRAME
                        && m.index == crate::lir::Index::None && !m.indirect
                        && m.offset == 0
                    {
                        let unit = 0usize;
                        let (reads_v, writes_v): (Vec<usize>, Vec<usize>) = match i.mnemonic.as_str() {
                            "lda" | "ldx" | "ldy" | "adc" | "sbc" | "and" | "ora" | "eor"
                            | "cmp" | "cpx" | "cpy" => (vec![unit], vec![]),
                            "inc" | "dec" => (vec![unit], vec![unit]),
                            "sta" | "stx" | "sty" | "stz" => (vec![], vec![unit]),
                            _ => (vec![], vec![]),
                        };
                        access.insert(flat, Access { reads: reads_v, writes: writes_v, copy_of: None });
                    }
                }
            }
            flat += 1;
        }
    }
    Analysis {
        group_of,
        groups: vec![g],
        by_unit,
        access,
        place_at_op,
        live_in,
        place_info: Vec::new(),
    }
}

fn no_shape() -> ReturnShape { ReturnShape::default() }

// ================================================================ Reg basics

#[test]
fn reg_x_names_x_registers() {
    assert_eq!(Reg::X.name(), "x");
    assert_eq!(Reg::X.load(), "ldx");
    assert_eq!(Reg::X.store(), "stx");
    assert_eq!(Reg::X.inc(), "inx");
    assert_eq!(Reg::X.dec(), "dex");
    assert_eq!(Reg::X.to_a(), "txa");
    assert_eq!(Reg::X.from_a(), "tax");
    assert_eq!(Reg::X.other(), Reg::Y);
    assert_eq!(Reg::X.to_other(), "txy");
}

#[test]
fn reg_y_names_y_registers() {
    assert_eq!(Reg::Y.name(), "y");
    assert_eq!(Reg::Y.load(), "ldy");
    assert_eq!(Reg::Y.store(), "sty");
    assert_eq!(Reg::Y.inc(), "iny");
    assert_eq!(Reg::Y.dec(), "dey");
    assert_eq!(Reg::Y.to_a(), "tya");
    assert_eq!(Reg::Y.from_a(), "tay");
    assert_eq!(Reg::Y.other(), Reg::X);
    assert_eq!(Reg::Y.to_other(), "tyx");
}

// ================================================================ reads / writes tables

#[test]
fn reads_table_detects_indexed_mem_and_mnemonics() {
    let i = ins("sta", Some("z:dampf_frame+0,x"));
    assert!(reads(&i, Reg::X, no_shape()));
    assert!(!reads(&i, Reg::Y, no_shape()));

    let i = ins("txa", None);
    assert!(reads(&i, Reg::X, no_shape()));

    let i = ins("sty", Some("z:dampf_frame+0"));
    assert!(reads(&i, Reg::Y, no_shape()));

    // JSL does not read X or Y.
    let i = ins("jsl", Some("foo"));
    assert!(!reads(&i, Reg::X, no_shape()));
    assert!(!reads(&i, Reg::Y, no_shape()));

    // RTL reads X only when the function returns a high word in X.
    let shape_x = ReturnShape { returns_x: true, returns_a: false };
    assert!(reads(&ins("rtl", None), Reg::X, shape_x));
    assert!(!reads(&ins("rtl", None), Reg::Y, shape_x));
    assert!(!reads(&ins("rtl", None), Reg::X, no_shape()));
}

#[test]
fn writes_table_detects_call_and_rep_sep() {
    assert!(writes(&ins("jsl", Some("foo")), Reg::X, no_shape()));
    assert!(writes(&ins("jsl", Some("foo")), Reg::Y, no_shape()));

    // `rep #$10` toggles X width: writes X and Y.
    assert!(writes(&ins("rep", Some("#$10")), Reg::X, no_shape()));
    assert!(writes(&ins("rep", Some("#$10")), Reg::Y, no_shape()));
    // `rep #$20` toggles only M: does NOT write X/Y.
    assert!(!writes(&ins("rep", Some("#$20")), Reg::X, no_shape()));

    // LDX writes X, not Y.
    assert!(writes(&ins("ldx", Some("#$0001")), Reg::X, no_shape()));
    assert!(!writes(&ins("ldx", Some("#$0001")), Reg::Y, no_shape()));
}

#[test]
fn writes_a_and_reads_a_cover_the_main_cases() {
    assert!(writes_a(&ins("lda", Some("#$0001"))));
    assert!(!writes_a(&ins("ldx", Some("#$0001"))));
    let i = LInstr::new_full("lda", Some("#$00".to_string()), None, false, true, false);
    assert!(!writes_a(&i));

    assert!(reads_a(&ins("sta", Some("_g")), no_shape()));
    assert!(!reads_a(&ins("ldx", Some("#$0001")), no_shape()));
    // RTL/RTS: depends on shape.
    assert!(reads_a(&ins("rtl", None), ReturnShape { returns_a: true, returns_x: false }));
    assert!(!reads_a(&ins("rtl", None), no_shape()));
}

#[test]
fn reads_x_writes_x_writes_y() {
    assert!(reads_x(&ins("txa", None)));
    assert!(reads_x(&ins("sta", Some("z:dampf_frame+0,x"))));
    assert!(!reads_x(&ins("lda", Some("z:dampf_frame+0"))));

    assert!(writes_x(&ins("ldx", Some("#$0001"))));
    assert!(writes_x(&ins("jsl", Some("foo"))));
    assert!(!writes_x(&ins("ldy", Some("#$0001"))));

    assert!(writes_y(&ins("ldy", Some("#$0001"))));
    assert!(writes_y(&ins("txy", None)));
    assert!(!writes_y(&ins("ldx", Some("#$0001"))));
}

// ================================================================ nz_after

#[test]
fn nz_after_ldx_sets_only_x() {
    let i = ins("ldx", Some("#$0001"));
    let st = nz_after(&i, NZ_A | NZ_X | NZ_Y);
    assert_eq!(st, NZ_X);
}

#[test]
fn nz_after_tax_sets_a_and_x() {
    let i = ins("tax", None);
    assert_eq!(nz_after(&i, 0), NZ_A | NZ_X);
}

#[test]
fn nz_after_sta_keeps_flags() {
    // STA does not touch NZ.
    let before = NZ_A | NZ_X;
    let after = nz_after(&ins("sta", Some("z:dampf_frame+0")), before);
    assert_eq!(after, before);
}

#[test]
fn nz_after_rep_resets_all() {
    assert_eq!(nz_after(&ins("rep", Some("#$30")), NZ_A | NZ_X | NZ_Y), 0);
    assert_eq!(nz_after(&ins("sep", Some("#$30")), NZ_A | NZ_X | NZ_Y), 0);
}

// ================================================================ drop_flag_transfers

#[test]
fn drop_flag_transfers_removes_txa_after_ldx_before_bne() {
    // LDX #$0001 ; TXA ; BNE L  — the TXA just sets N/Z from X which LDX already did.
    let mut lf = fn_from(vec![
        label("entry"),
        ins_i("ldx", Some("#$0001")),
        ins_i("txa", None),
        ins_i("bne", Some("L")),
        ins_i("rtl", None),
        label("L"),
        ins_i("rtl", None),
    ]);
    let any = drop_flag_transfers(&mut lf, no_shape());
    assert!(any, "expected the TXA to be dropped");
    let mnems: Vec<_> = lf.instrs().iter().map(|i| i.mnemonic.clone()).collect();
    assert_eq!(mnems, vec!["ldx", "bne", "rtl", "rtl"]);
}

#[test]
fn drop_flag_transfers_keeps_txa_when_a_is_live_after() {
    // LDX ; TXA ; STA — A is read after TXA (via STA), so keep it.
    let mut lf = fn_from(vec![
        label("entry"),
        ins_i("ldx", Some("#$0001")),
        ins_i("txa", None),
        ins_i("sta", Some("_g")),
        ins_i("rtl", None),
    ]);
    let any = drop_flag_transfers(&mut lf, no_shape());
    assert!(!any);
    assert!(lf.instrs().iter().any(|i| i.mnemonic == "txa"));
}

// ================================================================ cycles_of

#[test]
fn cycles_of_lda_immediate_16bit_is_three() {
    // LDA #imm (M16): 3 master cycles per the 65816 table.
    let i = ins("lda", Some("#$0001"));
    assert_eq!(cycles_of(&i), 3);
}

#[test]
fn cycles_of_unknown_is_zero() {
    let i = ins("notanop", None);
    assert_eq!(cycles_of(&i), 0);
}

// ================================================================ comparable / plain_of

#[test]
fn comparable_accepts_imm_and_plain_mem() {
    assert!(comparable(Some(&LOperand::Imm(crate::lir::Imm::new("$0001")))));
    assert!(comparable(Some(&LOperand::Mem(Mem::new(crate::lir::Width::None, "_g", 0, crate::lir::Index::None, false)))));
    assert!(!comparable(Some(&LOperand::Mem(Mem::new(crate::lir::Width::None, "_g", 0, crate::lir::Index::X, false)))));
    assert!(!comparable(Some(&LOperand::Mem(Mem::new(crate::lir::Width::Long, "_g", 0, crate::lir::Index::None, false)))));
}

#[test]
fn plain_of_matches_frame_word_zero() {
    let lf = fn_from(vec![label("entry"), ins_frame("lda", "g", 0, 0), ins_i("rtl", None)]);
    let an = analysis_one_group(&lf, "g");
    let ldai = ins("lda", Some(&frame_op("g", 0, 0)));
    assert!(plain_of(&an, 0, &ldai, "lda"));
    // Word != 0: no match.
    let ldai2 = ins("lda", Some(&frame_op("g", 1, 2)));
    assert!(!plain_of(&an, 0, &ldai2, "lda"));
    // Different mnemonic: no match.
    let staii = ins("sta", Some(&frame_op("g", 0, 0)));
    assert!(!plain_of(&an, 0, &staii, "lda"));
}

// ================================================================ step / step_form

#[test]
fn step_detects_small_adc_with_clc() {
    let a = ins("adc", Some("#$0002"));
    let c = ins("clc", None);
    assert_eq!(step(&a, &c), 2);
}

#[test]
fn step_detects_small_sbc_with_sec() {
    let a = ins("sbc", Some("#$0001"));
    let c = ins("sec", None);
    assert_eq!(step(&a, &c), -1);
}

#[test]
fn step_detects_wraparound_subtract() {
    // ADC #$FFFF with CLC: effectively -1
    let a = ins("adc", Some("#$FFFF"));
    let c = ins("clc", None);
    assert_eq!(step(&a, &c), -1);
}

#[test]
fn step_rejects_large_step() {
    let a = ins("adc", Some("#$0004"));
    let c = ins("clc", None);
    assert_eq!(step(&a, &c), 0);
}

#[test]
fn step_form_detects_lda_clc_adc_sta_sequence() {
    // LDA g ; CLC ; ADC #1 ; STA g
    let lf = fn_from(vec![
        label("entry"),
        ins_frame("lda", "g", 0, 0),
        ins_i("clc", None),
        ins_i("adc", Some("#$0001")),
        ins_frame("sta", "g", 0, 0),
        ins_i("rtl", None),
    ]);
    let an = analysis_one_group(&lf, "g");
    let items = lf.blocks[0].items.clone();
    // The STA is at some index; find it.
    let sta_idx = items.iter().position(|it| matches!(it, LItem::Instr(i) if i.mnemonic == "sta")).unwrap();
    let form = step_form(&an, 0, &items, sta_idx);
    assert!(form.is_some(), "expected step_form to match");
    let f = form.unwrap();
    assert_eq!(f.len(), 4);
}

// ================================================================ replacement

#[test]
fn replacement_lda_to_txa_when_target_is_x() {
    let lf = fn_from(vec![label("entry"), ins_frame("lda", "g", 0, 0), ins_i("rtl", None)]);
    let an = analysis_one_group(&lf, "g");
    let it = lf.blocks[0].items[1].clone(); // the LDA
    let rp = replacement(&an, 0, Reg::X, &it, no_shape()).unwrap();
    // Replacement is a TXA.
    assert_eq!(rp.items.len(), 1);
    let LItem::Instr(ri) = &rp.items[0] else { panic!("expected an instruction") };
    assert_eq!(ri.mnemonic, "txa");
}

#[test]
fn replacement_stz_becomes_ldx_imm_zero() {
    let lf = fn_from(vec![label("entry"), ins_frame("stz", "g", 0, 0), ins_i("rtl", None)]);
    let an = analysis_one_group(&lf, "g");
    let it = lf.blocks[0].items[1].clone();
    let rp = replacement(&an, 0, Reg::X, &it, no_shape()).unwrap();
    assert_eq!(rp.items.len(), 1);
    let LItem::Instr(ri) = &rp.items[0] else { panic!("expected an instruction") };
    assert_eq!(ri.mnemonic, "ldx");
    assert_eq!(ri.operand.as_deref(), Some("#$0000"));
    assert!(rp.flags_changed);
    assert!(rp.writes_reg);
}

#[test]
fn replacement_ldx_target_is_x_keeps_empty() {
    // LDX p with target X: becomes nothing (register already loaded).
    let lf = fn_from(vec![label("entry"), ins_frame("ldx", "g", 0, 0), ins_i("rtl", None)]);
    let an = analysis_one_group(&lf, "g");
    let it = lf.blocks[0].items[1].clone();
    let rp = replacement(&an, 0, Reg::X, &it, no_shape()).unwrap();
    assert!(rp.items.is_empty());
    assert!(rp.flags_changed);
    assert!(!rp.writes_reg);
}

#[test]
fn replacement_ldy_target_is_x_becomes_txy() {
    // LDY p with target X: becomes TXY (the other's load).
    let lf = fn_from(vec![label("entry"), ins_frame("ldy", "g", 0, 0), ins_i("rtl", None)]);
    let an = analysis_one_group(&lf, "g");
    let it = lf.blocks[0].items[1].clone();
    let rp = replacement(&an, 0, Reg::X, &it, no_shape()).unwrap();
    assert_eq!(rp.items.len(), 1);
    let LItem::Instr(ri) = &rp.items[0] else { panic!("expected an instruction") };
    assert_eq!(ri.mnemonic, "txy");
}

// ================================================================ apply

#[test]
fn apply_drops_items_with_empty_replacement() {
    let mut lf = fn_from(vec![
        label("entry"),
        ins_frame("ldx", "g", 0, 0),
        ins_i("rtl", None),
    ]);
    let flat = lf.items();
    let ldx_idx = flat.iter().position(|it| matches!(it, LItem::Instr(i) if i.mnemonic == "ldx")).unwrap();
    let mut replace: HashMap<usize, Vec<LItem>> = HashMap::new();
    replace.insert(ldx_idx, vec![]);
    let block_of = blocks_of_items(&lf);
    apply(&mut lf, &replace, &block_of);
    let mnems: Vec<_> = lf.instrs().iter().map(|i| i.mnemonic.clone()).collect();
    assert_eq!(mnems, vec!["rtl"]);
}

#[test]
fn apply_dedupes_consecutive_transfers() {
    // Two consecutive TAX instructions: the second one is dropped by `apply`.
    let mut lf = fn_from(vec![
        label("entry"),
        ins_i("lda", Some("#$0001")),
        ins_i("rtl", None),
    ]);
    let flat = lf.items();
    let lda_idx = flat.iter().position(|it| matches!(it, LItem::Instr(i) if i.mnemonic == "lda")).unwrap();
    let mut replace: HashMap<usize, Vec<LItem>> = HashMap::new();
    // Replace the LDA with two TAX in a row.
    replace.insert(lda_idx, vec![ins_i("tax", None), ins_i("tax", None)]);
    let block_of = blocks_of_items(&lf);
    apply(&mut lf, &replace, &block_of);
    let mnems: Vec<_> = lf.instrs().iter().map(|i| i.mnemonic.clone()).collect();
    assert_eq!(mnems, vec!["tax", "rtl"]);
}

// ================================================================ convertible / y_indexed

#[test]
fn convertible_rejects_x_live_out() {
    // LDX p ; LDA table,X ; (X live out = true)
    let items = vec![
        ins_frame("ldx", "g", 0, 0),
        ins_i("lda", Some("a:_tbl,x")),
    ];
    assert!(convertible(&items, 0, true).is_none());
}

#[test]
fn convertible_accepts_single_use_followed_by_writer() {
    // LDX p ; LDA table,X ; LDX #0 (writes X: ends the candidate's live range)
    // AND a flag-setting op before X is rewritten so flags_set becomes true.
    let items = vec![
        ins_frame("ldx", "g", 0, 0),
        ins_i("lda", Some("a:_tbl,x")),  // reads X, sets N/Z
        ins_i("ldx", Some("#$0000")),     // writes X
    ];
    let uses = convertible(&items, 0, true);
    assert!(uses.is_some(), "expected convertible to find a single use");
    assert_eq!(uses.unwrap(), vec![1]);
}

#[test]
fn convertible_rejects_y_write() {
    let items = vec![
        ins_frame("ldx", "g", 0, 0),
        ins_i("lda", Some("a:_tbl,x")),
        ins_i("ldy", Some("#$0001")), // writes Y: fatal
        ins_i("ldx", Some("#$0000")),
    ];
    assert!(convertible(&items, 0, true).is_none());
}

// ================================================================ keep_flags

#[test]
fn keep_flags_sta_after_lda_flips_flags_changed() {
    // Items: LDA #imm ; STA g (k=1)
    let items = vec![
        ins_i("lda", Some("#$0001")),
        ins_frame("sta", "g", 0, 0),
    ];
    let rp = Replacement { items: vec![ins_i("tax", None)], before: 4, flags_changed: true, writes_reg: true };
    let kept = keep_flags(rp, Reg::X, &items, 1, N | Z);
    assert!(kept.is_some());
    assert!(!kept.unwrap().flags_changed);
}

#[test]
fn keep_flags_stz_adds_cmp_zero() {
    // Items: LDA #imm ; STZ g (k=1), flags N|Z live, no carry live.
    let items = vec![
        ins_i("lda", Some("#$0001")),
        ins_frame("stz", "g", 0, 0),
    ];
    // STZ becomes LDX #$0000 then CMP #$0000 to keep flags.
    let rp = Replacement {
        items: vec![ins_i("ldx", Some("#$0000"))],
        before: 4, flags_changed: true, writes_reg: true,
    };
    let kept = keep_flags(rp, Reg::X, &items, 1, N | Z);
    assert!(kept.is_some());
    let kept = kept.unwrap();
    let mnems: Vec<_> = kept.items.iter().filter_map(|it| if let LItem::Instr(i) = it { Some(i.mnemonic.clone()) } else { None }).collect();
    assert_eq!(mnems, vec!["ldx", "cmp"]);
}

#[test]
fn keep_flags_rejects_when_carry_live() {
    // STZ with carry live: cannot CMP (CMP sets C).
    let items = vec![
        ins_i("lda", Some("#$0001")),
        ins_frame("stz", "g", 0, 0),
    ];
    let rp = Replacement {
        items: vec![ins_i("ldx", Some("#$0000"))],
        before: 4, flags_changed: true, writes_reg: true,
    };
    let kept = keep_flags(rp, Reg::X, &items, 1, N | Z | CARRY);
    assert!(kept.is_none());
}

// ================================================================ nz_from_a

#[test]
fn nz_from_a_detects_lda_before_sta() {
    let items = vec![
        ins_i("lda", Some("#$0001")),
        ins_frame("sta", "g", 0, 0),
    ];
    assert!(nz_from_a(&items, 1));
}

#[test]
fn nz_from_a_false_after_ldx() {
    let items = vec![
        ins_i("ldx", Some("#$0001")),
        ins_frame("sta", "g", 0, 0),
    ];
    assert!(!nz_from_a(&items, 1));
}

// ================================================================ a_holds

#[test]
fn a_holds_after_lda_of_the_place() {
    let lf = fn_from(vec![
        label("entry"),
        ins_frame("lda", "g", 0, 0),
        ins_frame("sta", "g", 0, 0),
        ins_i("rtl", None),
    ]);
    let an = analysis_one_group(&lf, "g");
    let items = lf.blocks[0].items.clone();
    // STA g at index 2: before it, A holds g (loaded at index 1).
    assert!(a_holds(&an, 0, &items, 2, false));
}

#[test]
fn a_holds_false_after_unrelated_store() {
    // Java's `aHolds` is conservative: an STA that is not of g breaks the chain of "A holds g"
    // (even though the STA does not change A). Matches `RegisterChoice.aHolds`'s sta branch.
    let lf = fn_from(vec![
        label("entry"),
        ins_frame("lda", "g", 0, 0),
        ins_i("sta", Some("_other")),
        ins_frame("sta", "g", 0, 0),
        ins_i("rtl", None),
    ]);
    let an = analysis_one_group(&lf, "g");
    let items = lf.blocks[0].items.clone();
    assert!(!a_holds(&an, 0, &items, 3, false));
}

// ================================================================ end-to-end small run

#[test]
fn run_promotes_simple_lda_sta_sequence_to_x() {
    // A function that loads g, stores g, loads g (twice): trivial, taking g to X saves cycles.
    //
    // Note: `run()` with no loops and no `partWeights` only checks the whole-function candidates.
    // We hand-build an Analysis that marks the two frame ops as reads/writes of unit 0.
    let lf_before = fn_from(vec![
        label("entry"),
        ins_frame("lda", "g", 0, 0),
        ins_frame("sta", "g", 0, 0),
        ins_frame("lda", "g", 0, 0),
        ins_i("rtl", None),
    ]);
    let analyse = |lf: &LFunction| analysis_one_group(lf, "g");
    let mut lf = lf_before.clone();
    let tracked = |_: &Owner| true;
    let weights: HashMap<usize, f64> = HashMap::new();
    let loops: Vec<HashSet<usize>> = Vec::new();
    let n = run(&mut lf, &analyse, &tracked, &weights, &loops, no_shape());
    assert!(n >= 1, "expected at least one group to go to a register (got {n})");
    // After `run`, no plain LDA / STA of the frame slot should remain.
    for i in lf.instrs() {
        if let Some(LOperand::Mem(m)) = i.op() {
            if m.frame() && m.index == crate::lir::Index::None && !m.indirect
                && m.offset == 0 && matches!(i.mnemonic.as_str(), "lda" | "sta")
            {
                panic!("expected the frame place to leave the LDA/STA; kept {i:?}");
            }
        }
    }
}

#[test]
fn run_leaves_untracked_groups_alone() {
    let lf_before = fn_from(vec![
        label("entry"),
        ins_frame("lda", "g", 0, 0),
        ins_frame("sta", "g", 0, 0),
        ins_i("rtl", None),
    ]);
    let analyse = |lf: &LFunction| analysis_one_group(lf, "g");
    let mut lf = lf_before.clone();
    // `tracked` returns false → nothing goes.
    let tracked = |_: &Owner| false;
    let weights: HashMap<usize, f64> = HashMap::new();
    let loops: Vec<HashSet<usize>> = Vec::new();
    let n = run(&mut lf, &analyse, &tracked, &weights, &loops, no_shape());
    assert_eq!(n, 0);
    let mnems: Vec<_> = lf.instrs().iter().map(|i| i.mnemonic.clone()).collect();
    assert_eq!(mnems, vec!["lda", "sta", "rtl"]);
}

// ================================================================ places by owner (real analysis)

/// `mn z:dampf_frame+<off>` that names word 0 of the value `key`.
fn ins_own(mn: &str, key: &str, incoming: bool, off: i32) -> LInstr {
    ins(mn, Some(&frame_op(key, 0, off)))
        .with_owner(Some(Owner { key: key.to_string(), incoming, word: 0 }))
}

/// The two halves of a φ copy as `Selection::copy` writes them.
fn copy_items(to: (&str, bool, i32), from: (&str, bool, i32)) -> Vec<LItem> {
    let mut ld = ins_own("lda", from.0, from.1, from.2);
    let mut st = ins_own("sta", to.0, to.1, to.2);
    ld.from_copy = true;
    st.from_copy = true;
    vec![LItem::Instr(ld), LItem::Instr(st)]
}

/// `PlaceColouring::analyse` for two-byte values, none of them fixed.
fn analyse_values(lf: &LFunction, keys: &[(&str, bool)]) -> Analysis {
    let lookup = crate::backend::place_colouring::OwnerLookup {
        bytes: keys.iter().map(|(k, i)| ((k.to_string(), *i), 2)).collect(),
        fixed: HashMap::new(),
        external: HashSet::new(),
    };
    crate::backend::place_colouring::analyse(lf, &|_, _| true, &lookup)
}

fn mnemonics(lf: &LFunction) -> Vec<String> {
    lf.instrs().iter().map(|i| i.mnemonic.clone()).collect()
}

#[test]
fn place_at_tells_values_with_the_same_text_apart() {
    // Before the colouring two values may share a frame offset; the owner says which one is meant.
    let lf = fn_from(vec![
        label("entry"),
        LItem::Instr(ins_own("sta", "i1", false, 4)),
        LItem::Instr(ins_own("sta", "i2", false, 4)),
        ins_i("rtl", None),
    ]);
    let an = analyse_values(&lf, &[("i1", false), ("i2", false)]);
    let code = lf.instrs();
    let a = place_at(&an, &code[0]).unwrap().0;
    let b = place_at(&an, &code[1]).unwrap().0;
    assert_ne!(a, b);
    // no owner, no place: the text is not asked
    assert_eq!(place_at(&an, &ins("lda", Some(&frame_op("i1", 0, 4)))), None);
}

#[test]
fn follow_moves_weights_and_loops_with_their_code() {
    // Two items go from the first block: every later position shifts, the blocks' weights do not.
    let mut lf = fn_from(vec![
        label("entry"),
        ins_i("lda", Some("#$0001")),
        ins_i("sta", Some("_x")),
        label("loop"),
        ins_i("lda", Some("_x")),
        ins_i("bne", Some("loop")),
        label("end"),
        ins_i("rtl", None),
    ]);
    let names = |lf: &LFunction| -> Vec<Option<String>> {
        lf.blocks.iter().map(|b| b.label().map(|l| l.name.clone())).collect()
    };
    let before = names(&lf);
    let mut weights: HashMap<usize, f64> = (0..lf.blocks.len()).map(|k| (k, k as f64 * 10.0)).collect();
    let in_loop = before.iter().position(|n| n.as_deref() == Some("loop")).unwrap();
    let mut loops = vec![HashSet::from([in_loop])];
    let expected = weights.clone();
    let block_of = blocks_of_items(&lf);
    let gone: HashMap<usize, Vec<LItem>> = lf.items().iter().enumerate()
        .filter(|(_, it)| matches!(it, LItem::Instr(i) if i.operand.as_deref() == Some("#$0001") || i.mnemonic == "sta"))
        .map(|(k, _)| (k, vec![]))
        .collect();
    assert_eq!(gone.len(), 2);
    let origin = apply(&mut lf, &gone, &block_of);
    follow(&lf, &origin, &mut weights, &mut loops);
    assert_eq!(names(&lf), before);
    assert_eq!(weights, expected);
    assert_eq!(loops, vec![HashSet::from([in_loop])]);
}

#[test]
fn a_copy_from_a_value_in_x_is_one_stx() {
    // %2 := %1 with %1 in X is STX (as Java's LCopy), not TXA / STA; %2 cannot go to X itself:
    // the call takes the register while %2 is live.
    let mut items = vec![label("entry"), LItem::Instr(ins("ldx", Some("_p"))), LItem::Instr(ins_own("stx", "i1", false, 0))];
    items.extend([LItem::Instr(ins_own("lda", "i1", false, 0)), ins_i("sta", Some("_a"))]);
    items.extend(copy_items(("i2", true, 2), ("i1", false, 0)));
    items.extend([ins_i("jsl", Some("_f")), LItem::Instr(ins_own("lda", "i2", true, 2)), ins_i("sta", Some("_b")), ins_i("rtl", None)]);
    // (%1 is live over a second use, so the copy's two places are not one)
    let mut lf = fn_from(items);
    let analyse = |lf: &LFunction| {
        let mut an = analyse_values(lf, &[("i1", false), ("i2", true)]);
        for g in &mut an.groups { g.into = None; } // judged as two places
        an
    };
    let n = run(&mut lf, &analyse, &|_: &Owner| true, &HashMap::new(), &[], no_shape());
    assert_eq!(n, 1);
    assert_eq!(mnemonics(&lf), ["ldx", "txa", "sta", "stx", "jsl", "lda", "sta", "rtl"]);
    // the store keeps its owner: the colouring gives it its address by it
    let stx = lf.instrs().into_iter().find(|i| i.mnemonic == "stx").unwrap().clone();
    assert_eq!(stx.owner, Some(Owner { key: "i2".to_string(), incoming: true, word: 0 }));
}

#[test]
fn loads_on_the_way_into_a_loop_name_their_place() {
    // %1 is read in the loop only, and the call before it takes X: X gets %1 for the loop, by a
    // load before its head. Without an owner the load would keep an address from before the
    // colouring.
    let mut lf = fn_from(vec![
        label("entry"),
        LItem::Instr(ins_own("sta", "i1", false, 0)),
        ins_i("jsl", Some("_f")),
        label("loop"),
        LItem::Instr(ins_own("lda", "i1", false, 0)),
        ins_i("eor", Some("_c")),
        ins_i("bne", Some("loop")),
        label("end"),
        ins_i("rtl", None),
    ]);
    let in_loop = lf.blocks.iter().position(|b| b.label().is_some_and(|l| l.name == "loop")).unwrap();
    let weights = HashMap::from([(in_loop, 64.0)]);
    let analyse = |lf: &LFunction| analyse_values(lf, &[("i1", false)]);
    let n = run(&mut lf, &analyse, &|_: &Owner| true, &weights, &[HashSet::from([in_loop])], no_shape());
    assert_eq!(n, 1);
    let ldx = lf.instrs().into_iter().find(|i| i.mnemonic == "ldx").expect("a load before the loop").clone();
    assert_eq!(ldx.owner, Some(Owner { key: "i1".to_string(), incoming: false, word: 0 }));
}

// ================================================================ marks

fn mark(to: &str, from: &str) -> LItem {
    let o = |key: &str| Owner { key: key.to_string(), incoming: false, word: 0 };
    LItem::Mark(LMark { copies: vec![crate::lir::MarkCopy { to: o(to), from: o(from), bytes: 2 }] })
}

#[test]
fn a_stepped_value_goes_to_x_with_its_mark() {
    // %2 := %1 + 1 in %1's place. The group takes X: INC is INX and the mark is gone with the
    // place it spoke of.
    let mut lf = fn_from(vec![
        label("entry"),
        LItem::Instr(ins("lda", Some("_p"))),
        LItem::Instr(ins_own("sta", "i1", false, 0)),
        label("loop"),
        mark("i2", "i1"),
        LItem::Instr(ins_own("inc", "i2", false, 0)),
        LItem::Instr(ins_own("lda", "i2", false, 0)),
        ins_i("sta", Some("_a")),
        label("end"),
        ins_i("rtl", None),
    ]);
    let analyse = |lf: &LFunction| analyse_values(lf, &[("i1", false), ("i2", false)]);
    let n = run(&mut lf, &analyse, &|_: &Owner| true, &HashMap::new(), &[], no_shape());
    assert_eq!(n, 1);
    assert!(mnemonics(&lf).contains(&"inx".to_string()), "{:?}", mnemonics(&lf));
    assert!(lf.instrs().iter().all(|i| i.owner.is_none()), "a place is left");
    assert!(lf.items().iter().all(|it| !matches!(it, LItem::Mark(_))));
}

#[test]
fn a_mark_names_its_places() {
    // A block with nothing but the mark uses the group as any instruction would.
    let lf = fn_from(vec![label("entry"), LItem::Instr(ins_own("sta", "i1", false, 0)), label("next"), mark("i2", "i1"),
        label("end"), LItem::Instr(ins_own("lda", "i2", false, 0)), ins_i("rtl", None)]);
    let an = analyse_values(&lf, &[("i1", false), ("i2", false)]);
    let named = named_groups(&lf, &an);
    let gi = place_at(&an, &ins_own("lda", "i1", false, 0)).unwrap().0;
    let next = lf.blocks.iter().position(|b| b.label().is_some_and(|l| l.name == "next")).unwrap();
    assert!(named[&next].contains(&gi));
    assert!(touches(&an, gi, &mark("i2", "i1")));
    assert!(!touches(&an, gi + 1, &mark("i2", "i1")));
}

#[test]
fn forms_do_not_reach_across_a_mark() {
    let items = vec![ins_i("lda", Some("_x")), mark("i2", "i1"), ins_i("sta", Some("_y"))];
    assert_eq!(prev_instr(&items, 2), -1);
    assert_eq!(next_instr(&items, 0), -1);
    assert!(last_instr(&items[..2]).is_none());
    assert!(!nz_from_a(&items, 2));
    let plain = [items[0].clone(), items[2].clone()];
    assert_eq!((prev_instr(&plain, 1), next_instr(&plain, 0)), (0, 1));
    assert!(last_instr(&plain[..1]).is_some() && nz_from_a(&plain, 1));
}

// ================================================================ positions

fn directive(kind: DirectiveKind, text: &str) -> LItem {
    LItem::Directive(LDirective { kind, label: None, args: vec![], comment: None, text: text.to_string() })
}

fn blank() -> LItem {
    LItem::Directive(LDirective::blank_line())
}

#[test]
fn all_blank_lines_have_one_position() {
    let note = || directive(DirectiveKind::Comment, "; a comment");
    let lf = fn_from(vec![
        label("entry"), blank(), note(), ins_i("lda", Some("_a")), blank(), note(), blank(), note(), ins_i("rtl", None),
    ]);
    // What Java's `position.put(item, position.size())` leaves in its map: the blank lines have the
    // number of the last of them, and so has the item after that one.
    assert_eq!(positions(&lf), [0, 5, 2, 3, 5, 4, 5, 5, 6]);
}

#[test]
fn a_single_blank_line_and_other_equal_lines_keep_their_own_position() {
    let note = || directive(DirectiveKind::Comment, "; the same text");
    let lf = fn_from(vec![label("entry"), note(), blank(), note(), ins_i("nop", None), ins_i("nop", None), ins_i("rtl", None)]);
    assert_eq!(positions(&lf), [0, 1, 2, 3, 4, 5, 6]);
}

#[test]
fn the_halves_of_a_copy_have_one_position() {
    let mut items = vec![label("entry")];
    items.extend(copy_items(("i2", true, 2), ("i1", false, 0)));
    items.push(ins_i("rtl", None));
    assert_eq!(positions(&fn_from(items)), [0, 1, 1, 2]);
}

#[test]
fn a_block_that_starts_with_a_blank_line_follows_the_last_one() {
    // The code after the loop of a small block copy has no label, and a C line starts it. Java
    // looks its first line up in a map and finds the last blank line's block ("end").
    let mut lf = fn_from(vec![
        label("copy"), ins_i("bpl", Some("copy")), blank(), ins_i("bra", Some("copy")), label("end"), blank(), ins_i("rtl", None),
    ]);
    let mut weights: HashMap<usize, f64> = HashMap::from([(0, 8.0), (1, 8.0), (2, 1.0)]);
    let mut loops = vec![HashSet::from([0, 1])];
    let block_of = blocks_of_items(&lf);
    let origin = apply(&mut lf, &HashMap::new(), &block_of);
    follow(&lf, &origin, &mut weights, &mut loops);
    assert_eq!(weights, HashMap::from([(0, 8.0), (1, 1.0), (2, 1.0)]));
    assert_eq!(loops, vec![HashSet::from([0])]);
}

/// How many rounds the choice takes for two values that both go to X and are never live at the
/// same time; `first` and `second`: a line while each is live.
fn rounds_for_two_values(first: LItem, second: LItem) -> usize {
    let mut items = vec![label("entry")];
    for (key, at, line) in [("i1", 0, first), ("i2", 2, second)] {
        items.extend([
            LItem::Instr(ins("ldx", Some("_p"))),
            LItem::Instr(ins_own("stx", key, false, at)),
            line,
            LItem::Instr(ins_own("ldx", key, false, at)),
            ins_i("stx", Some("_q")),
        ]);
    }
    items.push(ins_i("rtl", None));
    let mut lf = fn_from(items);
    let n_rounds = std::cell::Cell::new(0);
    let analyse = |lf: &LFunction| {
        n_rounds.set(n_rounds.get() + 1);
        analyse_values(lf, &[("i1", false), ("i2", false)])
    };
    let n = run(&mut lf, &analyse, &|_: &Owner| true, &HashMap::new(), &[], no_shape());
    assert_eq!(n, 2, "{:?}", mnemonics(&lf));
    assert_eq!(mnemonics(&lf), ["ldx", "stx", "ldx", "stx", "rtl"]);
    n_rounds.get()
}

#[test]
fn plans_with_a_blank_line_in_each_do_not_share_a_round() {
    let note = || directive(DirectiveKind::Comment, "; a comment");
    let apart = rounds_for_two_values(note(), note());
    assert_eq!(rounds_for_two_values(blank(), note()), apart);
    // Java's regions meet in the one blank line: the second value waits for the next round
    assert_eq!(rounds_for_two_values(blank(), blank()), apart + 1);
}

#[test]
fn a_store_at_a_blank_line_goes_to_that_line_only() {
    // The loop is left to a block that starts with a blank line. Java, which finds the line by
    // object, puts the store before every blank line of the function, where X is not %1's.
    let mut lf = fn_from(vec![
        label("entry"),
        blank(),
        LItem::Instr(ins_own("sta", "i1", false, 0)),
        ins_i("jsl", Some("_f")),
        blank(),
        label("loop"),
        LItem::Instr(ins_own("lda", "i1", false, 0)),
        ins_i("eor", Some("_c")),
        LItem::Instr(ins_own("sta", "i1", false, 0)),
        ins_i("bne", Some("loop")),
        blank(),
        ins_i("jsl", Some("_f")),
        blank(),
        LItem::Instr(ins_own("lda", "i1", false, 0)),
        ins_i("sta", Some("_b")),
        ins_i("rtl", None),
    ]);
    let in_loop = lf.blocks.iter().position(|b| b.label().is_some_and(|l| l.name == "loop")).unwrap();
    let analyse = |lf: &LFunction| analyse_values(lf, &[("i1", false)]);
    let weights = HashMap::from([(in_loop, 64.0)]);
    let n = run(&mut lf, &analyse, &|_: &Owner| true, &weights, &[HashSet::from([in_loop])], no_shape());
    assert_eq!(n, 1);
    assert_eq!(mnemonics(&lf), ["sta", "jsl", "ldx", "txa", "eor", "tax", "bne", "stx", "jsl", "lda", "sta", "rtl"]);
    assert_eq!(lf.items().iter().filter(|it| is_blank(it)).count(), 4);
}
