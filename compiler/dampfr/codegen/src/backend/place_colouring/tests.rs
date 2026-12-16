use super::*;

/// Two non-fixed groups that do not conflict share the start address.
#[test]
fn two_free_groups_share_start_when_no_conflict() {
    let p0 = Place { key: PlaceKey(0), incoming: false };
    let p1 = Place { key: PlaceKey(1), incoming: false };
    let mut groups = vec![
        Group { members: vec![p0], bytes: 2, index: 0, ..Group::new() },
        Group { members: vec![p1], bytes: 2, index: 1, ..Group::new() },
    ];
    let mut group_of = HashMap::default();
    group_of.insert(p0, 0);
    group_of.insert(p1, 1);
    let mut an = Analysis { group_of, groups: std::mem::take(&mut groups), by_unit: Vec::new(), access: Default::default(), live_in: Default::default(), place_at_op: Default::default(), place_info: Default::default() };
    let addrs = colour(&mut an, 0x10, "t");
    assert_eq!(addrs.get(&p0), Some(&0x10));
    assert_eq!(addrs.get(&p1), Some(&0x10));
}

/// Two conflicting groups land at different addresses.
#[test]
fn conflicting_groups_land_at_disjoint_addresses() {
    let p0 = Place { key: PlaceKey(0), incoming: false };
    let p1 = Place { key: PlaceKey(1), incoming: false };
    let mut groups = vec![
        Group { members: vec![p0], bytes: 2, index: 0, ..Group::new() },
        Group { members: vec![p1], bytes: 2, index: 1, ..Group::new() },
    ];
    groups[0].conflicts.set(1);
    groups[1].conflicts.set(0);
    let mut group_of = HashMap::default();
    group_of.insert(p0, 0);
    group_of.insert(p1, 1);
    let mut an = Analysis { group_of, groups: std::mem::take(&mut groups), by_unit: Vec::new(), access: Default::default(), live_in: Default::default(), place_at_op: Default::default(), place_info: Default::default() };
    let addrs = colour(&mut an, 0x10, "t");
    let a0 = addrs[&p0];
    let a1 = addrs[&p1];
    assert_ne!(a0, a1);
    assert!(a0.max(a1) >= a0.min(a1) + 2);
}

/// A fixed place keeps its address, and does not block neighbours' colouring above it.
#[test]
fn fixed_place_keeps_its_address() {
    let p0 = Place { key: PlaceKey(0), incoming: false };
    let mut groups = vec![
        Group { members: vec![p0], bytes: 2, fixed: Some(0x4321), index: 0, ..Group::new() },
    ];
    let mut group_of = HashMap::default();
    group_of.insert(p0, 0);
    let mut an = Analysis { group_of, groups: std::mem::take(&mut groups), by_unit: Vec::new(), access: Default::default(), live_in: Default::default(), place_at_op: Default::default(), place_info: Default::default() };
    let addrs = colour(&mut an, 0x10, "t");
    assert_eq!(addrs.get(&p0), Some(&0x4321));
}

/// Coalescing merges two groups whose copy has no conflict.
#[test]
fn coalesce_merges_two_copyable_groups() {
    let p0 = Place { key: PlaceKey(0), incoming: false };
    let p1 = Place { key: PlaceKey(1), incoming: false };
    let mut groups = vec![
        Group { members: vec![p0], bytes: 2, index: 0, ..Group::new() },
        Group { members: vec![p1], bytes: 2, index: 1, ..Group::new() },
    ];
    let applied = coalesce(&[(0, 1)], &mut groups, &PassLimit::none(), "f");
    assert_eq!(applied, 1);
    // After coalescing one group becomes a representative, the other points into it.
    let r0 = rep(&groups, 0);
    let r1 = rep(&groups, 1);
    assert_eq!(r0, r1);
}

/// A direct-page group lands at a direct-page address when free. snes::in_direct_page
/// uses the DAMPF_DP constant (direct page base + size = 4-byte-safe region).
#[test]
fn direct_group_lands_in_direct_page() {
    let p0 = Place { key: PlaceKey(0), incoming: false };
    let mut groups = vec![
        Group { members: vec![p0], bytes: 4, direct: true, index: 0, ..Group::new() },
    ];
    let mut group_of = HashMap::default();
    group_of.insert(p0, 0);
    let mut an = Analysis { group_of, groups: std::mem::take(&mut groups), by_unit: Vec::new(), access: Default::default(), live_in: Default::default(), place_at_op: Default::default(), place_info: Default::default() };
    let addrs = colour(&mut an, 0, "t");
    let a = addrs[&p0];
    assert!(in_direct_page(a), "{a} is not in the direct page");
}

// ------------------------------------------------------------ marks

use crate::lir::{LBlock, LDirective};

fn owner(key: &str, word: i32) -> crate::lir::Owner {
    crate::lir::Owner { key: key.into(), incoming: false, word }
}

fn ins(mn: &str, key: &str, word: i32) -> LItem {
    LItem::Instr(LInstr::new(mn, Some(format!("z:{}+0", crate::lir::FRAME).into()), None, true).with_owner(Some(owner(key, word))))
}

fn mark(to: &str, from: &str, word: i32) -> LItem {
    LItem::mark(LMark { copies: vec![MarkCopy { to: owner(to, word), from: owner(from, word), bytes: 2 }] })
}

fn code(items: Vec<LItem>) -> LFunction {
    let mut lf = LFunction { proc: LDirective::blank_line().into(), endproc: None, blocks: vec![LBlock { items: vec![] }] };
    lf.rebuild(items);
    lf
}

fn lookup(values: &[(&str, i32)]) -> OwnerLookup {
    OwnerLookup {
        bytes: values.iter().map(|(k, n)| (((*k).into(), false), *n)).collect(),
        fixed: HashMap::default(),
        external: HashSet::default(),
    }
}

/// The frame offsets in `lf` after the colouring, one per instruction that names the frame.
fn offsets(mut lf: LFunction, look: &OwnerLookup) -> Vec<String> {
    let mut an = analyse(&lf, &|_, _| true, look);
    colour(&mut an, 0, "t");
    assign_places(&mut lf, &an, crate::lir::FRAME);
    lf.drop_marks();
    lf.instrs().iter().filter_map(|i| i.operand.clone()).map(|o| o.rsplit('+').next().unwrap().to_string()).collect()
}

#[test]
fn marked_places_are_one_group() {
    // `b` is `a`, stepped: without the mark nothing says that INC reads what STA wrote.
    let look = lookup(&[("a", 2), ("b", 2), ("c", 2)]);
    let stepped = |m: Vec<LItem>| {
        let mut v = vec![ins("sta", "a", 0), ins("stx", "c", 0)];
        v.extend(m);
        v.extend([ins("inc", "b", 0), ins("lda", "b", 0), ins("ldx", "c", 0)]);
        offsets(code(v), &look)
    };
    let with = stepped(vec![mark("b", "a", 0)]);
    assert_eq!([&with[0], &with[2]], [&with[2], &with[3]]);
    assert_ne!(with[0], with[1]);
    assert_eq!(with[1], with[4]);
}

#[test]
fn mark_reads_the_place_it_copies_from() {
    // Nothing reads `a` or `b` after the mark; as in Java the mark itself is a read of `a`, so
    // `c`, stored while `a` waits for it, lies elsewhere.
    let look = lookup(&[("a", 2), ("b", 2), ("c", 2)]);
    let stored = |m: Vec<LItem>| {
        offsets(code([vec![ins("sta", "a", 0), ins("stx", "c", 0)], m, vec![ins("ldx", "c", 0)]].concat()), &look)
    };
    let with = stored(vec![mark("b", "a", 0)]);
    assert_ne!(with[0], with[1]);
    let without = stored(vec![]);
    assert_eq!(without[0], without[1]);
}

#[test]
fn marked_group_stays_where_the_place_written_was_named() {
    // Named a, c, b; the mark makes b of a. The group stays at b's position, behind c (Java's
    // `merge(to, from)`), so c gets the first address. All are live at once.
    let lf = code(vec![ins("sta", "a", 0), ins("stx", "c", 0), mark("b", "a", 0), ins("inc", "b", 0),
        ins("lda", "b", 0), ins("ldx", "c", 0)]);
    let look = lookup(&[("a", 2), ("b", 2), ("c", 2)]);
    let an = analyse(&lf, &|_, _| true, &look);
    assert_eq!(an.groups.len(), 2);
    assert!(an.groups.iter().enumerate().all(|(k, g)| g.index == k));
    assert_eq!(an.groups[1].members.len(), 2);
    assert_eq!(offsets(lf, &look), ["2", "0", "2", "2", "0"]);
}

#[test]
fn pointer_stepped_in_place_keeps_its_bank_word() {
    // q = p + 1 in p's place: the low word is written, the bank word is only marked. q must
    // be p's group for its bank word to be there.
    let lf = code(vec![ins("sta", "p", 0), ins("stx", "p", 2), ins("sty", "n", 0),
        ins("lda", "p", 0), ins("sta", "q", 0), mark("q", "p", 2),
        ins("lda", "q", 0), ins("ldx", "q", 2), ins("ldy", "n", 0)]);
    let at = offsets(lf, &lookup(&[("p", 4), ("q", 4), ("n", 2)]));
    let num: Vec<i32> = at.iter().map(|s| s.parse().unwrap()).collect();
    assert_eq!(num[1], num[0] + 2);
    assert_eq!((num[4], num[5], num[6]), (num[0], num[0], num[1]));
    assert!(num[2] >= num[0] + 4 || num[2] + 2 <= num[0], "n at {} over the pointer at {}", num[2], num[0]);
    assert_eq!(num[2], num[7]);
}

#[test]
#[should_panic(expected = "between different bytes")]
fn mark_between_different_words_is_refused() {
    let m = LItem::mark(LMark { copies: vec![MarkCopy { to: owner("b", 2), from: owner("a", 0), bytes: 2 }] });
    analyse(&code(vec![ins("sta", "a", 0), m]), &|_, _| true, &lookup(&[("a", 4), ("b", 4)]));
}

#[test]
#[should_panic(expected = "two fixed places")]
fn mark_between_two_fixed_places_is_refused() {
    let mut look = lookup(&[("a", 2), ("b", 2)]);
    look.fixed = HashMap::from_iter([(("a".into(), false), Some(0)), (("b".into(), false), Some(4))]);
    analyse(&code(vec![ins("sta", "a", 0), mark("b", "a", 0)]), &|_, _| true, &look);
}
