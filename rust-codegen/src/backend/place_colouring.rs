//! Rust port of `dampf.backend.PlaceColouring`: gives the frame places of one function their
//! addresses after selection (B2 of docs/archive/compiler-flaws.md, ADR-6F8NBG4P and
//! ADR-6F8NBHZ6).
//!
//! What ships this slice: the data types (`Place`, `Group`, `Frame`, `Access`, `Analysis`) and
//! the two algorithms that only consult them — `coalesce` and `colour`. Enough to test on a
//! hand-crafted interference graph and prove the colouring rules match Java.
//!
//! What waits for the selector slice: the `analyse(LFunction, tracked, Frame)` entry point that
//! walks post-selection LIR, builds the interference graph, and feeds it to `colour`. That path
//! needs the typed `LOperand` representation (`LOperand.Mem`, `LOperand.Imm`, `LOperand.Owner`)
//! which the current Rust LIR keeps only as text — extending it will land with the selector
//! that produces the first post-selection LIR.

use crate::snes;
use std::collections::HashMap;

// --------------------------------------------------- Place

/// A place: a value's, a parameter's or a slot's, or a φ's incoming place. Compared by the key's
/// identity (the caller owns the key arena). `incoming` marks the predecessor-side copy of a φ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    pub key: PlaceKey,
    pub incoming: bool,
}

/// Opaque identity for a place: paired with [`Place::incoming`] it indexes the colouring map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlaceKey(pub usize);

// --------------------------------------------------- Frame

/// What the colouring is told about the places.
pub trait Frame {
    /// The address of a place that is not coloured (parameters, slots, callee params), or `None`.
    fn fixed(&self, p: Place) -> Option<i32>;

    /// The bytes of a place.
    fn bytes(&self, p: Place) -> i32;

    /// Whether a fixed place lies outside the function's frame (a callee's parameter): the
    /// callee may change it, so nothing coalesces with it. Default `false`.
    fn external(&self, p: Place) -> bool { let _ = p; false }
}

// --------------------------------------------------- Group and Analysis

/// A set of places that share one address: the members of a mark, and the places coalesced with
/// them.
#[derive(Debug, Clone)]
pub struct Group {
    pub members: Vec<Place>,
    pub fixed: Option<i32>,
    pub external: bool,
    pub bytes: i32,
    /// Read as `[place],y`: must lie in the direct page.
    pub direct: bool,
    /// First byte's index in the liveness bit sets.
    pub first: usize,
    /// `-1` before colouring; the assigned address afterwards.
    pub at: i32,
    /// The group this one was coalesced into, or `None`.
    pub into: Option<usize>,
    pub conflicts: BitSet,
    /// Groups a copy goes between: may share exactly the same address, but not overlap otherwise.
    pub same_place_only: BitSet,
    pub index: usize,
}

impl Group {
    pub fn new() -> Self {
        Group {
            members: Vec::new(), fixed: None, external: false, bytes: 0, direct: false,
            first: 0, at: -1, into: None,
            conflicts: BitSet::new(), same_place_only: BitSet::new(),
            index: 0,
        }
    }
}

impl Default for Group {
    fn default() -> Self { Group::new() }
}

/// What an item of LIR reads and writes: byte indexes in the per-byte liveness bitset. `copy_of`:
/// the group whose byte at the same offset each written byte copies (A was loaded from it or
/// stored to it), or `None`.
#[derive(Clone, Debug)]
pub struct Access {
    pub reads: Vec<usize>,
    pub writes: Vec<usize>,
    pub copy_of: Option<usize>,
}

/// Keys for addressing an item inside `Analysis.access`. The flat index into
/// `LFunction::items()` (the function's items walked in block + item order); the register-choice
/// port builds this on the fly from an `LFunction` because the Rust `LItem` is not identity-typed
/// the way Java's is.
pub type ItemKey = usize;

/// What the colouring and the register choice know of lf's places: the groups (marked places as
/// one, coalesced), the bitmap structure used by the liveness analysis, plus the per-item access
/// map and per-block live-in sets used by [`register_choice`](crate::backend::register_choice).
///
/// `access` and `live_in` carry the post-selection view a full `analyse(LFunction, tracked, Frame)`
/// would compute. Until that entry point lands they are optional (empty by default); tests build
/// them by hand.
#[derive(Debug, Default)]
pub struct Analysis {
    pub group_of: HashMap<Place, usize>,
    pub groups: Vec<Group>,
    /// Per-byte group assignment: `by_unit[i]` is the group index whose byte `i - group.first` this
    /// position in the liveness bitset belongs to.
    pub by_unit: Vec<usize>,
    /// What each item reads and writes of the groups' bytes. Keyed by flat item index
    /// into `LFunction::items()`.
    pub access: HashMap<ItemKey, Access>,
    /// The group and word an operand text names, when it names a frame place. Keyed by the ca65
    /// operand text (e.g. `"z:dampf_frame+0"`). Value is `(group_rep_index, word)`.
    ///
    /// The Rust `LInstr` stores operands as text and `LInstr::op()` re-parses on demand, which
    /// loses the `Owner` that Java carries. This map is the register-choice port's bridge: tests
    /// fill it, and the production `analyse` entry point (when it lands) will fill it the same
    /// way from the typed operand it just built.
    pub place_at_op: HashMap<String, (usize, i32)>,
    /// Bytes live at the start of each block. Keyed by block index.
    pub live_in: HashMap<usize, BitSet>,
}

impl Analysis {
    /// The group a place is in after coalescing (follow `into` to the representative).
    pub fn of(&self, p: Place) -> Option<&Group> {
        let g = *self.group_of.get(&p)?;
        Some(&self.groups[rep(&self.groups, g)])
    }

    /// The bytes live at the end of block `bi`: union of `live_in` at every successor
    /// (matches `PlaceColouring.Analysis.liveOut`). Returns an empty set if nothing is known.
    pub fn live_out(&self, successors: &[usize]) -> BitSet {
        let mut out = BitSet::new();
        for &s in successors {
            if let Some(li) = self.live_in.get(&s) {
                out.or(li);
            }
        }
        out
    }
}

// --------------------------------------------------- BitSet

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BitSet(Vec<u64>);

impl BitSet {
    pub fn new() -> Self { BitSet(Vec::new()) }

    pub fn set(&mut self, i: usize) {
        while self.0.len() <= i / 64 { self.0.push(0); }
        self.0[i / 64] |= 1u64 << (i % 64);
    }

    pub fn get(&self, i: usize) -> bool {
        self.0.get(i / 64).map_or(false, |w| (w >> (i % 64)) & 1 != 0)
    }

    pub fn or(&mut self, other: &BitSet) {
        while self.0.len() < other.0.len() { self.0.push(0); }
        for (a, b) in self.0.iter_mut().zip(other.0.iter()) { *a |= *b; }
    }

    /// Clears bit `i`.
    pub fn clear(&mut self, i: usize) {
        if let Some(w) = self.0.get_mut(i / 64) {
            *w &= !(1u64 << (i % 64));
        }
    }

    /// Whether any bit is set in both this set and `other`.
    pub fn intersects(&self, other: &BitSet) -> bool {
        self.0.iter().zip(other.0.iter()).any(|(a, b)| a & b != 0)
    }

    /// Set bits in `[from, to)`.
    pub fn set_range(&mut self, from: usize, to: usize) {
        for i in from..to {
            self.set(i);
        }
    }

    /// Clear every bit of `other` in this set (Java `BitSet.andNot`).
    pub fn and_not(&mut self, other: &BitSet) {
        for (a, b) in self.0.iter_mut().zip(other.0.iter()) {
            *a &= !*b;
        }
    }

    /// Whether no bit is set.
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|w| *w == 0)
    }

    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        let mut w = 0usize;
        let mut bit = 0u32;
        std::iter::from_fn(move || {
            while w < self.0.len() {
                let word = self.0[w];
                while bit < 64 {
                    if (word >> bit) & 1 != 0 {
                        let idx = w * 64 + bit as usize;
                        bit += 1;
                        return Some(idx);
                    }
                    bit += 1;
                }
                w += 1;
                bit = 0;
            }
            None
        })
    }
}

// --------------------------------------------------- rep

/// Follow the chain of `into` pointers to the group's representative.
pub fn rep(groups: &[Group], mut g: usize) -> usize {
    while let Some(next) = groups[g].into { g = next; }
    g
}

/// The group a place is in after coalescing.
pub fn rep_of(analysis: &Analysis, p: Place) -> Option<usize> {
    analysis.group_of.get(&p).copied().map(|g| rep(&analysis.groups, g))
}

// --------------------------------------------------- blocker / partner

/// A placed group `g` at `o` would overlap, or `None`. A `same_place_only` partner at the same
/// address doesn't block (the copy between them needs no code).
pub fn blocker(g: &Group, groups: &[Group], o: i32) -> Option<usize> {
    for x in g.conflicts.iter() {
        let n = &groups[x];
        if n.at >= 0 && n.at < o + g.bytes && o < n.at + n.bytes {
            return Some(x);
        }
    }
    for x in g.same_place_only.iter() {
        let n = &groups[x];
        if n.at >= 0 && n.at < o + g.bytes && o < n.at + n.bytes && n.at != o {
            return Some(x);
        }
    }
    None
}

/// The address of a placed group a copy goes between with `g`, where `g` fits (exactly on it),
/// or `None`.
pub fn partner(g: &Group, groups: &[Group]) -> Option<i32> {
    for x in g.same_place_only.iter() {
        let n = &groups[x];
        if n.at >= 0 && !n.external && !g.conflicts.get(x) && blocker(g, groups, n.at).is_none() {
            return Some(n.at);
        }
    }
    None
}

// --------------------------------------------------- coalesce

/// Aggressive coalescing: the two places of each copy, in the order of the code, become one if
/// they do not conflict (the copy is then no code). A conflict with a coalesced member becomes
/// a conflict with the coalesced group.
///
/// Returns the number of coalescings applied. Mutates the group slice in place.
pub fn coalesce(copies: &[(usize, usize)], groups: &mut Vec<Group>) -> usize {
    let mut applied = 0usize;
    for &(ai, bi) in copies {
        let mut a = rep(groups, ai);
        let mut b = rep(groups, bi);
        if a == b { continue; }
        let (ga, gb) = (&groups[a], &groups[b]);
        if ga.conflicts.get(b) || gb.conflicts.get(a) || ga.external || gb.external
            || (ga.fixed.is_some() && gb.fixed.is_some() && ga.fixed != gb.fixed)
            || (ga.fixed.is_some() && gb.bytes > ga.bytes)
            || (gb.fixed.is_some() && ga.bytes > gb.bytes)
        {
            continue;
        }
        // The fixed one stays; else the one the code names first.
        if groups[b].fixed.is_some() || (groups[a].fixed.is_none() && groups[b].index < groups[a].index) {
            std::mem::swap(&mut a, &mut b);
        }
        applied += 1;
        groups[b].into = Some(a);
        let b_bytes = groups[b].bytes;
        groups[a].bytes = groups[a].bytes.max(b_bytes);
        let b_direct = groups[b].direct;
        groups[a].direct |= b_direct;
        // Fold b's conflicts/same_place_only into a, and add a to every neighbour's set.
        let b_conflicts = groups[b].conflicts.clone();
        let b_same = groups[b].same_place_only.clone();
        for x in b_conflicts.iter() {
            let xr = rep(groups, x);
            groups[xr].conflicts.set(a);
            groups[x].conflicts.set(a);
        }
        for x in b_same.iter() {
            let xr = rep(groups, x);
            groups[xr].same_place_only.set(a);
            groups[x].same_place_only.set(a);
        }
        groups[a].conflicts.or(&b_conflicts);
        groups[a].same_place_only.or(&b_same);
    }
    // Final pass: every rep's conflicts/same_place_only picks up the reps of its members.
    let n = groups.len();
    for i in 0..n {
        if groups[i].into.is_some() { continue; }
        let mut reps_c = BitSet::new();
        for x in groups[i].conflicts.iter() {
            reps_c.set(rep(groups, x));
        }
        groups[i].conflicts.or(&reps_c);
        let mut reps_s = BitSet::new();
        for x in groups[i].same_place_only.iter() {
            reps_s.set(rep(groups, x));
        }
        groups[i].same_place_only.or(&reps_s);
    }
    applied
}

// --------------------------------------------------- colour

/// A pointer's three bytes at this address are in the direct page (`[dp],y`).
pub fn in_direct_page(at: i32) -> bool {
    snes::in_direct_page(at, 4)
}

/// The address of every place the code names: fixed places keep their address; the rest are
/// coloured at or above `start`. Direct-page groups are placed first (stable sort by direct
/// first).
///
/// Panics if a direct-page group cannot be placed in the direct page.
pub fn colour(analysis: &mut Analysis, start: i32, name_for_errors: &str) -> HashMap<Place, i32> {
    let groups = &mut analysis.groups;

    // Fix placed groups first (their address is in Group.fixed), queue the rest.
    let mut order: Vec<usize> = Vec::new();
    for i in 0..groups.len() {
        if groups[i].into.is_some() { continue; }
        if let Some(a) = groups[i].fixed {
            if groups[i].direct && !in_direct_page(a) {
                panic!("a pointer of {name_for_errors} read as [place],y is not in the direct page");
            }
            groups[i].at = a;
        } else {
            order.push(i);
        }
    }
    order.sort_by(|&a, &b| groups[b].direct.cmp(&groups[a].direct));

    for &i in &order {
        let (o, from_partner) = match partner(&groups[i], groups) {
            Some(p) if p >= start && (!groups[i].direct || in_direct_page(p)) => (p, true),
            _ => {
                let mut o = start;
                loop {
                    match blocker(&groups[i], groups, o) {
                        Some(ni) => o = groups[ni].at + groups[ni].bytes,
                        None => break,
                    }
                }
                if groups[i].direct && !in_direct_page(o) {
                    panic!("no place in the direct page is left for a pointer of {name_for_errors}");
                }
                (o, false)
            }
        };
        let _ = from_partner;
        groups[i].at = o;
    }

    let mut out: HashMap<Place, i32> = HashMap::new();
    let groups_ro: &[Group] = groups;
    for g in groups_ro {
        let at_rep = groups_ro[rep(groups_ro, g.index)].at;
        for p in &g.members {
            out.insert(*p, at_rep);
        }
    }
    out
}

// --------------------------------------------------- tests

#[cfg(test)]
mod tests {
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
        let mut group_of = HashMap::new();
        group_of.insert(p0, 0);
        group_of.insert(p1, 1);
        let mut an = Analysis { group_of, groups: std::mem::take(&mut groups), by_unit: Vec::new(), access: Default::default(), live_in: Default::default(), place_at_op: Default::default() };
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
        let mut group_of = HashMap::new();
        group_of.insert(p0, 0);
        group_of.insert(p1, 1);
        let mut an = Analysis { group_of, groups: std::mem::take(&mut groups), by_unit: Vec::new(), access: Default::default(), live_in: Default::default(), place_at_op: Default::default() };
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
        let mut group_of = HashMap::new();
        group_of.insert(p0, 0);
        let mut an = Analysis { group_of, groups: std::mem::take(&mut groups), by_unit: Vec::new(), access: Default::default(), live_in: Default::default(), place_at_op: Default::default() };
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
        let applied = coalesce(&[(0, 1)], &mut groups);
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
        let mut group_of = HashMap::new();
        group_of.insert(p0, 0);
        let mut an = Analysis { group_of, groups: std::mem::take(&mut groups), by_unit: Vec::new(), access: Default::default(), live_in: Default::default(), place_at_op: Default::default() };
        let addrs = colour(&mut an, 0, "t");
        let a = addrs[&p0];
        assert!(in_direct_page(a), "{a} is not in the direct page");
    }
}
