use super::*;
use crate::lir::{LBlock, LDirective, LLabel};

fn mk_fn(blocks: Vec<Vec<LItem>>) -> LFunction {
    LFunction {
        proc: LDirective::blank_line().into(),
        endproc: None,
        blocks: blocks.into_iter().map(|items| LBlock { items }).collect(),
    }
}

fn label(name: &str) -> LItem {
    LItem::label(LLabel { name: name.into(), text: format!("{name}:") })
}

fn instr(mn: &str, op: Option<&str>, m16: bool) -> LItem {
    LItem::Instr(LInstr::new(mn, op.map(Into::into), None, m16))
}

fn own_range(lo: usize, hi: usize) -> BitSet {
    let mut b = BitSet::new();
    b.set_range(lo, hi);
    b
}

#[test]
fn removes_sta_to_own_place_with_no_reader() {
    // lda #$1; sta <own>; rtl — store to own place, nothing reads afterward → dead.
    let mut f = mk_fn(vec![vec![
        label("a"),
        instr("lda", Some("#$1"), true),
        instr("sta", Some("dampf_frame+0"), true),
        instr("rtl", None, true),
    ]]);
    let ds = DeadStores::new(own_range(0, 8));
    assert_eq!(ds.run(&mut f), 1);
}

#[test]
fn keeps_sta_if_reader_follows() {
    // lda #$1; sta <own>; lda <own>; rtl — second LDA reads it → keep.
    let mut f = mk_fn(vec![vec![
        label("a"),
        instr("lda", Some("#$1"), true),
        instr("sta", Some("dampf_frame+0"), true),
        instr("lda", Some("dampf_frame+0"), true),
        instr("rtl", None, true),
    ]]);
    let ds = DeadStores::new(own_range(0, 8));
    assert_eq!(ds.run(&mut f), 0);
}

#[test]
fn keeps_sta_to_non_own_place() {
    // sta <global> — not in own set, stays.
    let mut f = mk_fn(vec![vec![
        label("a"),
        instr("lda", Some("#$1"), true),
        instr("sta", Some("my_global"), true),
        instr("rtl", None, true),
    ]]);
    let ds = DeadStores::new(own_range(0, 8));
    assert_eq!(ds.run(&mut f), 0);
}

#[test]
fn removes_two_dead_stores_in_sequence() {
    let mut f = mk_fn(vec![vec![
        label("a"),
        instr("lda", Some("#$1"), true),
        instr("sta", Some("dampf_frame+0"), true),
        instr("sta", Some("dampf_frame+2"), true),
        instr("rtl", None, true),
    ]]);
    let ds = DeadStores::new(own_range(0, 8));
    assert_eq!(ds.run(&mut f), 2);
}

#[test]
fn both_dead_when_nothing_reads_place() {
    // Both the 16-bit and the 8-bit store go to own bytes nothing reads → both dead.
    let mut f = mk_fn(vec![vec![
        label("a"),
        instr("lda", Some("#$1"), true),
        instr("sta", Some("dampf_frame+0"), true),
        instr("sep", Some("#$20"), true),
        instr("sta", Some("dampf_frame+1"), false),
        instr("rtl", None, true),
    ]]);
    let ds = DeadStores::new(own_range(0, 8));
    assert_eq!(ds.run(&mut f), 2);
}

#[test]
fn reader_at_block_exit_keeps_store() {
    // Store at end of block, reader in a successor → not dead.
    let mut f = mk_fn(vec![
        vec![
            label("a"),
            instr("lda", Some("#$1"), true),
            instr("sta", Some("dampf_frame+0"), true),
            instr("bra", Some("b"), true),
        ],
        vec![
            label("b"),
            instr("lda", Some("dampf_frame+0"), true),
            instr("rtl", None, true),
        ],
    ]);
    let ds = DeadStores::new(own_range(0, 8));
    assert_eq!(ds.run(&mut f), 0);
}

#[test]
fn nothing_moves_across_a_mark() {
    let o = |key: &str| crate::lir::Owner { key: key.into(), incoming: false, word: 0 };
    let mark = LItem::mark(crate::lir::LMark { copies: vec![crate::lir::MarkCopy { to: o("i2"), from: o("i1"), bytes: 2 }] });
    let st = LInstr::new("sta", Some("z:dampf_frame+0".into()), None, true);
    let ds = DeadStores::new(own_range(0, 8));
    let after = |m: Vec<LItem>| [vec![LItem::Instr(st.clone())], m, vec![instr("bra", Some("a"), true)]].concat();
    assert!(ds.between(&st, &after(vec![]), 0));
    assert!(!ds.between(&st, &after(vec![mark]), 0));
}

/// A chain of tests (a `switch`) after three stores, one for each way out. Each round moves the
/// stores one test further, so the second test gets one and gives one away at the same time.
/// `name`: the label of the block of the second test, or none.
fn chain(name: Option<&str>) -> LFunction {
    let stz = |at: i32| instr("stz", Some(&format!("z:dampf_frame+{at}")), true);
    let way = |l: &str, at: i32| vec![label(l), instr("lda", Some(&format!("z:dampf_frame+{at}")), true), instr("rtl", None, true)];
    let mut second: Vec<LItem> = name.map(label).into_iter().collect();
    second.extend([instr("cpx", Some("#$0001"), true), instr("beq", Some("two"), true)]);
    mk_fn(vec![
        vec![label("a"), stz(0), stz(2), stz(4), instr("cpx", Some("#$0000"), true), instr("beq", Some("one"), true)],
        second,
        way("three", 4),
        way("one", 0),
        way("two", 2),
    ])
}

/// The stores left in each block.
fn stores(f: &LFunction) -> Vec<Vec<String>> {
    f.blocks.iter().map(|b| b.instrs().iter().filter(|i| i.mnemonic == "stz").map(|i| i.operand.as_deref().unwrap().to_string()).collect()).collect()
}

#[test]
fn a_block_that_gets_a_store_and_gives_one_away_loses_none() {
    for name in [Some("next"), None] {
        let mut f = chain(name);
        DeadStores::new(own_range(0, 8)).sink(&mut f);
        let at = |k: i32| vec![format!("z:dampf_frame+{k}")];
        assert_eq!(stores(&f), vec![vec![], vec![], at(4), at(0), at(2)], "second block: {name:?}");
    }
}
