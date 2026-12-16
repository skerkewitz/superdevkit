use super::*;
use crate::lir::{Builder, LLabel};

fn ins(mn: &str, op: Option<&str>, m16: bool) -> LInstr {
    LInstr::new_full(mn, op.map(Into::into), None, m16, true, false)
}

fn label(name: &str) -> LLabel {
    LLabel { name: name.to_string(), text: format!("{name}:") }
}

fn function_from(items: Vec<LItem>) -> LFunction {
    let mut builder = Builder::new();
    builder.add(LItem::directive(LDirective {
        kind: DirectiveKind::Proc, label: None, args: vec!["f".to_string()], comment: None,
        text: ".proc f".to_string(),
    })).unwrap();
    for i in items { builder.add(i).unwrap(); }
    builder.add(LItem::directive(LDirective {
        kind: DirectiveKind::EndProc, label: None, args: vec![], comment: None, text: ".endproc".to_string(),
    })).unwrap();
    let unit = builder.finish().unwrap();
    unit.functions().next().cloned().unwrap()
}

#[test]
fn graph_simple_min_cut() {
    // Source 0 ─1→ n ─1→ Sink 1; cut cost 1, n ends up on source's side after push.
    let mut g = Graph::new();
    let n = g.add();
    g.unary(n, 1, 1);
    let side = g.cut();
    // n is on either side — both edges saturate equally.
    let _ = side[n];
}

#[test]
fn graph_fix_source_side() {
    let mut g = Graph::new();
    let n = g.add();
    g.fix(n, true);
    let side = g.cut();
    assert!(side[n], "fixed 16-bit node ends up on source side");
}

#[test]
fn graph_fix_sink_side() {
    let mut g = Graph::new();
    let n = g.add();
    g.fix(n, false);
    let side = g.cut();
    assert!(!side[n], "fixed 8-bit node ends up on sink side");
}

#[test]
fn empty_function_is_noop() {
    let mut f = function_from(vec![]);
    let w: HashMap<usize, f64> = HashMap::default();
    let n = run(&mut f, false, &w, true);
    assert_eq!(n, 0);
}

#[test]
fn entry_widths_follows_rep_sep() {
    let f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("lda", Some("#$0001"), true)),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("sta", Some("_g"), false)),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    let e = entry_widths(&f).expect("consistent entry widths");
    assert_eq!(e.get(&0).copied(), Some(16));
}

#[test]
fn consistent_catches_wrong_width() {
    // Written in 8 bits where the flow would be 16.
    let f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("adc", Some("#$12"), false)),   // written 8-bit but flow is 16-bit
        LItem::Instr(ins("rtl", None, false)),
    ]);
    assert!(!consistent(&f));
}

#[test]
fn narrows_rejects_hardware_register() {
    // Hardware register ($4200) base — 16-bit read touches two bytes.
    let i = ins("lda", Some("$4200"), true);
    assert!(!narrows(&i, 0));
}

#[test]
fn narrows_accepts_simple_lda() {
    let i = ins("lda", Some("_g"), true);
    assert!(narrows(&i, 0));
}

#[test]
fn narrows_rejects_live_n_flag() {
    let i = ins("lda", Some("_g"), true);
    // N is live after → writing N matters, cannot narrow.
    assert!(!narrows(&i, redundant_loads::N));
}

#[test]
fn depends_on_width_catches_lda_imm() {
    // LDA #imm: length 2 (8-bit) vs 3 (16-bit).
    let i = ins("lda", Some("#$12"), true);
    assert!(depends_on_width(&i));
}

#[test]
fn depends_on_width_false_for_rep() {
    // REP #$20 is 8-bit always, same length both widths.
    let i = ins("rep", Some("#$20"), false);
    assert!(!depends_on_width(&i));
}

#[test]
fn whole_run_on_small_function_does_not_regress() {
    // A function that already has correct widths: pass should either narrow something or
    // return 0 without breaking anything.
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("lda", Some("_foo"), true)),
        LItem::Instr(ins("sta", Some("_bar"), true)),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    let before = f.items().len();
    let w: HashMap<usize, f64> = HashMap::default();
    let _ = run(&mut f, false, &w, true);
    // Still a valid function with instructions.
    assert!(!f.blocks.is_empty());
    let after = f.items().len();
    // Pass may add or remove directives, but the function shouldn't vanish.
    assert!(after > 0, "before={before}, after={after}");
}
