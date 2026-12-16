//! The colouring of frame places on hand-written LIR whose operands name their owners. The cases are those of
//! `dampf.backend.PlaceColouringTest`. Java's `LCopy`, which dampfr does not model, is the pair of instructions a
//! φ copy is in dampfr: `lda` from the source and `sta` to the destination, both marked as a copy.

use std::sync::Arc;

use dampfr_codegen::backend::place_colouring::{analyse, colour, OwnerLookup};
use dampfr_codegen::lir::{
    DirectiveKind, LDirective, LFunction, LInstr, LItem, LMark, MarkCopy, Name, Owner, FRAME,
};
use dampfr_frontend::collections::{HashMap, HashSet};

const P: &str = "p";
const V: &str = "v";
const W: &str = "w";
const Q: &str = "q";
/// A value computed into a callee's parameter place (fixed, outside the frame).
const A: &str = "a";

fn owner(key: &str, word: i32) -> Owner { Owner { key: Name::new(key), incoming: false, word } }

/// An instruction on word `word` of `key`'s place; the address selection wrote does not matter, the colouring reads
/// the owners.
fn on(mnemonic: &str, key: &str, word: i32) -> LItem {
    LItem::Instr(LInstr::new(mnemonic, Some(format!("z:{FRAME}+0").into()), None, true)
        .with_owner(Some(owner(key, word))))
}

fn ins(mnemonic: &str, key: &str) -> LItem { on(mnemonic, key, 0) }

fn plain(mnemonic: &str, operand: Option<&str>) -> LItem {
    LItem::Instr(LInstr::new(mnemonic, operand.map(Into::into), None, true))
}

/// Java's `LCopy(to, from)`: the two instructions of a φ copy.
fn copy(to: &str, from: &str) -> [LItem; 2] {
    let half = |mnemonic: &str, key: &str| LItem::Instr(LInstr::new(mnemonic, Some(format!("z:{FRAME}+0").into()),
        None, true).with_owner(Some(owner(key, 0))).with_from_copy(true));
    [half("lda", from), half("sta", to)]
}

/// The address of each place, coloured from 2 on.
fn coloured(items: Vec<LItem>) -> HashMap<String, i32> {
    let mut f = LFunction {
        proc: Arc::new(LDirective {
            kind: DirectiveKind::Proc, label: None, args: vec!["f".to_string()], comment: None,
            text: ".proc f".to_string(),
        }),
        endproc: None,
        blocks: vec![],
    };
    let mut all = items;
    all.push(plain("rtl", None));
    f.rebuild(all);
    let keys = [P, V, W, Q, A];
    let lookup = OwnerLookup {
        bytes: keys.iter().map(|&k| ((Name::new(k), false), if k == Q { 4 } else { 2 })).collect(),
        fixed: keys.iter().map(|&k| ((Name::new(k), false), match k { P => Some(0), A => Some(100), _ => None }))
            .collect(),
        external: HashSet::from_iter([(Name::new(A), false)]),
    };
    let tracked = |key: Name, _incoming: bool| keys.contains(&&*key);
    let mut analysis = analyse(&f, &tracked, &lookup);
    let at = colour(&mut analysis, 2, "f");
    keys.iter().filter_map(|&k| {
        let place = analysis.place_info.find(Name::new(k), false)?;
        Some((k.to_string(), at[&place]))
    }).collect()
}

/// `lda p; inc a`: a value made from the parameter.
fn from_p() -> Vec<LItem> { vec![ins("lda", P), plain("inc", Some("a"))] }

#[test]
fn values_live_at_once_get_their_own_places() {
    let mut code = from_p();
    code.extend([ins("sta", V), plain("inc", Some("a")), ins("sta", W), ins("lda", V), ins("adc", W)]);
    let m = coloured(code);
    assert_eq!((m[P], m[V], m[W]), (0, 2, 4));
}

#[test]
fn a_value_dead_before_the_next_is_written_shares_its_place() {
    let mut code = from_p();
    code.extend([ins("sta", V), ins("lda", V), plain("inc", Some("a")), ins("sta", W), ins("lda", W)]);
    let m = coloured(code);
    assert_eq!(m[V], m[W]);
}

#[test]
fn the_two_places_of_a_copy_become_one() {
    // v = p + 1; w = copy of v; v dead after the copy: one place, the copy needs no code
    let mut code = from_p();
    code.push(ins("sta", V));
    code.extend(copy(W, V));
    code.push(ins("lda", W));
    let m = coloured(code);
    assert_eq!(m[V], m[W]);
}

#[test]
fn a_copy_whose_source_stays_live_is_still_one() {
    // the copy's bytes are equal, so v and w may share although v is read after it
    let mut code = from_p();
    code.push(ins("sta", V));
    code.extend(copy(W, V));
    code.extend([ins("lda", W), ins("adc", V)]);
    let m = coloured(code);
    assert_eq!(m[V], m[W]);
}

#[test]
fn a_copy_may_share_exactly_the_same_place_but_not_half_of_it() {
    // q (4 bytes) copied word by word to v and w; q's high word is still read after v is written, so v may not take
    // q's place; w copies q's low word where q is dead
    let mut code = from_p();
    code.extend([ins("sta", Q), on("sta", Q, 2),
        ins("lda", Q), ins("sta", V),
        on("lda", Q, 2), ins("adc", V),
        ins("lda", Q), ins("sta", W),
        ins("lda", W)]);
    let m = coloured(code);
    assert_ne!(m[V], 4); // would overlap q's live high word
    assert_eq!(m[W], 2); // exactly q's place: a copy
}

#[test]
fn places_marked_as_shared_are_one() {
    let mut code = from_p();
    code.push(ins("sta", V));
    code.push(LItem::mark(LMark { copies: vec![MarkCopy { to: owner(W, 0), from: owner(V, 0), bytes: 2 }] }));
    code.extend([ins("inc", W), ins("lda", W)]);
    let m = coloured(code);
    assert_eq!(m[V], m[W]);
}

#[test]
fn a_pointer_read_as_indirect_comes_first() {
    let pointer = LItem::Instr(LInstr::new("lda", Some(format!("[{FRAME}+0],y").into()), None, true)
        .with_owner(Some(owner(Q, 0))));
    let mut code = from_p();
    code.extend([ins("sta", V), ins("sta", Q), on("sta", Q, 2), pointer, ins("adc", V)]);
    let m = coloured(code);
    assert_eq!(m[Q], 2); // first, though the code names v first
    assert_eq!(m[V], 6);
}

#[test]
fn nothing_is_coalesced_with_a_place_outside_the_frame() {
    // a, an argument computed in the callee's parameter place, copied to v: the callee may change its parameter, so v
    // must not live there although the copy would allow it
    let mut code = from_p();
    code.push(ins("sta", A));
    code.extend(copy(V, A));
    code.extend([plain("jsl", Some("callee")), ins("lda", V)]);
    let m = coloured(code);
    assert_eq!(m[A], 100);
    assert_ne!(m[V], 100);
}
