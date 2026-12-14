//! Rust port of `dampf.backend.PlaceColouring`: gives the frame places of one function their
//! addresses after selection (B2 of docs/archive/compiler-flaws.md, ADR-6F8NBG4P and
//! ADR-6F8NBHZ6).
//!
//! The data types ([`Place`], [`Group`], [`Frame`], [`Access`], [`Analysis`]) and the two
//! algorithms that only consult them ([`coalesce`], [`colour`]) landed in slice-3j.
//! Slice-3l adds [`analyse`] — the entry point that walks post-selection LIR, resolves each
//! frame operand to its owning [`Place`] (via [`OwnerLookup`], built from the MIR function's
//! frame layout), coalesces LCopy-equivalent edges and builds the interference graph that
//! [`crate::backend::register_choice`] consumes.
//!
//! The places of a mark ([`crate::lir::LMark`]) are one group. Java's `LCopy` is a pair of
//! instructions here (see [`crate::lir::LInstr::from_copy`]).

use rust_mir::pass_limit::PassLimit;
use crate::backend::frame_layout::{self, FrameKey, FrameLayout};
use crate::backend::module_layout::{CalleeParam, ModuleLayout, PlacedFrames};
use crate::lir::{LFunction, LInstr, LItem, LMark, LOperand, MarkCopy, FRAME};
use crate::snes;
use rust_mir::mir::{Function, InstrId, MType, ParamId, SlotId};
use dampf_rs::collections::{HashMap, HashSet};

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
    /// Reverse of the analyse-time interner: `place_info[Place.key.0]` is the
    /// `(owner_key, incoming)` pair for that Place. Empty for hand-built analyses in tests;
    /// filled in by [`analyse`].
    pub place_info: Vec<(String, bool)>,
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
/// Every two places coalesced are one application of `limit` in the code of `function`. Returns the
/// number of coalescings applied. Mutates the group slice in place.
pub fn coalesce(copies: &[(usize, usize)], groups: &mut Vec<Group>, limit: &PassLimit, function: &str) -> usize {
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
        if !limit.allows() {
            break;
        }
        limit.count("Coalesce", function);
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

    let mut out: HashMap<Place, i32> = HashMap::default();
    let groups_ro: &[Group] = groups;
    for g in groups_ro {
        let at_rep = groups_ro[rep(groups_ro, g.index)].at;
        for p in &g.members {
            out.insert(*p, at_rep);
        }
    }
    out
}

// --------------------------------------------------- analyse: owner lookup

/// What `analyse` needs to answer the colouring's `Frame` questions about the places an operand's
/// `Owner` names (bytes, fixed address, external). Built once per function, after the frames of all
/// it calls are placed: every fixed address in it is a final one.
pub struct OwnerLookup {
    /// `(owner_key, incoming)` → byte size of the place.
    pub bytes: HashMap<(String, bool), i32>,
    /// `(owner_key, incoming)` → Some(address) if the place is fixed (parameter, slot, callee
    /// argument), else None.
    pub fixed: HashMap<(String, bool), Option<i32>>,
    /// `(owner_key, incoming)` pairs whose place is external (callee's parameter or callee
    /// argument). Members cannot coalesce.
    pub external: HashSet<(String, bool)>,
}

impl OwnerLookup {
    /// Build the lookup for one function's own-frame places, its frame beginning at `base`:
    /// parameters and slots are fixed at their frame-layout offset from there, instruction values
    /// and φ-incoming places are not fixed.
    pub fn from_mir(func: &Function, layout: &FrameLayout, base: i32) -> Self {
        let mut this = OwnerLookup {
            bytes: HashMap::default(),
            fixed: HashMap::default(),
            external: HashSet::default(),
        };
        for (pi, p) in func.params.iter().enumerate() {
            if let Some(&off) = layout.offset.get(&FrameKey::Param(ParamId(pi))) {
                let key = (format!("p{}", pi), false);
                this.bytes.insert(key.clone(), frame_layout::bytes(p.ty));
                this.fixed.insert(key, Some(base + off));
            }
        }
        // Slots: size is at least 1.
        for (si, s) in func.slots.iter().enumerate() {
            if let Some(&off) = layout.offset.get(&FrameKey::Slot(SlotId(si))) {
                let key = (format!("s{}", si), false);
                this.bytes.insert(key.clone(), s.size.max(1));
                this.fixed.insert(key, Some(base + off));
            }
        }
        // Instructions: not fixed; both the own place and the φ-incoming place if any.
        for b in &func.blocks {
            for &iid in &b.instrs {
                let node = &func.nodes[iid.0];
                if node.ty == MType::Void {
                    continue;
                }
                let w = frame_layout::bytes(node.ty);
                for (incoming, has_place) in [
                    (false, layout.offset.contains_key(&FrameKey::Instr(iid))),
                    (true, layout.incoming.contains_key(&iid)),
                ] {
                    if has_place {
                        let key = (format!("i{}", iid.0), incoming);
                        this.bytes.insert(key.clone(), w);
                        this.fixed.insert(key, None);
                    }
                }
            }
        }
        this
    }

    /// Pin the values listed in `argument_of` as external+fixed. Java's
    /// `argumentsInPlace` (`MirCodeGen.layout()`): a value computed directly into a callee's
    /// parameter place lives at that slot, in the callee's frame as placed, and must not be moved
    /// by colouring.
    pub fn with_arguments_in_place(
        mut self,
        argument_of: &HashMap<InstrId, CalleeParam>,
        module_layout: &ModuleLayout,
        placed: &PlacedFrames,
    ) -> Self {
        for (&iid, p) in argument_of {
            let key = (format!("i{}", iid.0), false);
            // The place's own entries already exist (added during `from_mir`); flip them
            // from "loose" to "fixed + external".
            self.fixed.insert(key.clone(), Some(placed.of(&p.callee).base + module_layout.param_offset(p)));
            self.external.insert(key);
        }
        self
    }

    /// Register the parameter places of every function this one calls as external+fixed
    /// places. A call's `sta` lands on the callee's own param slot (where the callee's frame was
    /// placed, plus the parameter's offset); without this registration, [`analyse`] would see the
    /// `Owner` the selector attaches and invent a fresh local place to colour, moving the
    /// operand off the callee's frame.
    ///
    /// Java handles this through `PlaceColouring.Frame.fixed`/`external` callbacks keyed by
    /// `Value.Param` identity; the Rust port keys the same information by the `Owner.key`
    /// the selector emits (`c_<callee>_p<pi>`), so the pre-population here must use that key.
    pub fn with_callee_params(
        mut self,
        func: &Function,
        module: &rust_mir::mir::Module,
        module_layout: &ModuleLayout,
        placed: &PlacedFrames,
    ) -> Self {
        for callee in module_layout.callees.get(&func.name).into_iter().flatten() {
            let c = module.function(callee).expect("a callee of the call graph has MIR");
            let base = placed.of(callee).base;
            for (pi, p) in c.params.iter().enumerate() {
                let at = CalleeParam { callee: callee.clone(), param: ParamId(pi) };
                let key = (format!("c_{}_p{}", callee, pi), false);
                self.bytes.insert(key.clone(), frame_layout::bytes(p.ty));
                self.fixed.insert(key.clone(), Some(base + module_layout.param_offset(&at)));
                self.external.insert(key);
            }
        }
        self
    }
}

// --------------------------------------------------- analyse: place interning

struct Interner {
    map: HashMap<(String, bool), usize>,
    list: Vec<(String, bool)>,
}

impl Interner {
    fn new() -> Self { Self { map: HashMap::default(), list: Vec::new() } }
    fn intern(&mut self, key: &str, incoming: bool) -> Place {
        let k = (key.to_string(), incoming);
        let idx = match self.map.get(&k) {
            Some(&i) => i,
            None => {
                let i = self.list.len();
                self.list.push(k.clone());
                self.map.insert(k, i);
                i
            }
        };
        Place { key: PlaceKey(idx), incoming }
    }
}

// --------------------------------------------------- analyse: operand resolution

/// What an LIR instruction's operand reads/writes of the frame places (matches
/// `dampf.lir.PlaceCheck.Touches`): the owner's key, the starting byte in the place (`word`),
/// the width in bytes, whether the operand reads and whether it writes.
#[derive(Debug, Clone)]
struct Touches {
    key: String,
    incoming: bool,
    word: i32,
    width: i32,
    reads: bool,
    writes: bool,
}

fn resolve_touches(i: &LInstr, tracked: &dyn Fn(&str, bool) -> bool) -> Option<Touches> {
    let op = i.op()?;
    let indirect = matches!(&op, LOperand::Mem(m) if m.indirect);
    let indexed = matches!(&op, LOperand::Mem(m) if m.index != crate::lir::Index::None);
    // For Mem: only direct or indirect-no-index operands touch a place (matches Java).
    if let LOperand::Mem(m) = &op {
        if !m.frame() {
            return None;
        }
        if indexed && !m.indirect {
            return None;
        }
    } else if !matches!(&op, LOperand::Imm(_)) {
        return None;
    }
    let owner = i.owner.as_ref()?;
    if !tracked(&owner.key, owner.incoming) {
        return None;
    }
    let width = if indirect {
        3
    } else {
        match i.mnemonic.as_str() {
            "ldx" | "ldy" | "stx" | "sty" | "cpx" | "cpy" => if i.x16 { 2 } else { 1 },
            _ => if i.m16 { 2 } else { 1 },
        }
    };
    let (reads, writes) = if indirect {
        (true, false)
    } else {
        match i.mnemonic.as_str() {
            "sta" | "stx" | "sty" | "stz" => (false, true),
            "inc" | "dec" | "asl" | "lsr" | "rol" | "ror" | "tsb" | "trb" => (true, true),
            _ => (true, false),
        }
    };
    Some(Touches { key: owner.key.clone(), incoming: owner.incoming, word: owner.word, width, reads, writes })
}

/// The owners an item names, in the order their places are made (Java's `PlaceColouring.owners`).
fn owners(it: &LItem) -> Vec<(String, bool, i32)> {
    match it {
        LItem::Instr(i) => operand_owner(i).into_iter().collect(),
        LItem::Mark(m) => m.copies.iter()
            .flat_map(|c| [&c.to, &c.from])
            .map(|o| (o.key.clone(), o.incoming, o.word))
            .collect(),
        _ => Vec::new(),
    }
}

/// The owner an instruction's operand names, if any (matches `PlaceColouring.owners` for the
/// `LInstr` path).
fn operand_owner(i: &LInstr) -> Option<(String, bool, i32)> {
    let owner = i.owner.as_ref()?;
    // Only operands that reference the frame: Mem.frame(), indexed or not, or `.loword(FRAME..)`.
    let op = i.op()?;
    match &op {
        LOperand::Mem(m) => {
            if !m.frame() { return None; }
        }
        LOperand::Imm(k) => {
            if !k.expr.contains(FRAME) { return None; }
        }
        _ => return None,
    }
    Some((owner.key.clone(), owner.incoming, owner.word))
}

// --------------------------------------------------- analyse

/// Matches Java's `PlaceColouring.analyse`: walks the post-selection LIR of `lf`, builds the
/// groups (one per distinct place the code names, marked groups merged), fills
/// `access`/`live_in`/`by_unit`/`place_at_op`, builds the
/// interference graph and coalesces copies.
///
/// Returns the analysis ready to feed into [`crate::backend::register_choice::run`] and
/// afterwards into [`colour`].
pub fn analyse(
    lf: &LFunction,
    tracked: &dyn Fn(&str, bool) -> bool,
    lookup: &OwnerLookup,
) -> Analysis {
    analyse_limited(lf, tracked, lookup, &PassLimit::none())
}

/// [`analyse`], where `limit` counts the places coalesced and stops that at its limit.
pub fn analyse_limited(
    lf: &LFunction,
    tracked: &dyn Fn(&str, bool) -> bool,
    lookup: &OwnerLookup,
    limit: &PassLimit,
) -> Analysis {
    let mut interner = Interner::new();
    let mut group_of: HashMap<Place, usize> = HashMap::default();
    let mut groups: Vec<Group> = Vec::new();
    let mut named_at_op: HashMap<String, (Place, i32)> = HashMap::default();

    // Pass 1: walk every item, create a group for each distinct Place the code names,
    // in the order the code names it. Also build place_at_op from operand text.
    // Java's LCopy names the place it writes before the one it reads, so a φ copy's `sta` goes
    // before its `lda` here.
    let mut named = lf.items();
    for k in 1..named.len() {
        if is_copy_pair(&named[k - 1], &named[k]) {
            named.swap(k - 1, k);
        }
    }
    for it in named {
        for (key, incoming, word) in owners(&it) {
            let place = interner.intern(&key, incoming);
            group_of.entry(place).or_insert_with(|| {
                let mut g = Group::new();
                g.members.push(place);
                g.bytes = lookup.bytes.get(&(key.clone(), incoming)).copied().unwrap_or(0);
                g.fixed = lookup.fixed.get(&(key.clone(), incoming)).copied().flatten();
                g.external = lookup.external.contains(&(key.clone(), incoming));
                groups.push(g);
                groups.len() - 1
            });
            if let LItem::Instr(LInstr { operand: Some(text), .. }) = &it {
                named_at_op.insert(text.clone(), (place, word));
            }
        }
    }
    merge_marked(lf, &mut interner, &mut group_of, &mut groups);
    let place_at_op = named_at_op.into_iter().map(|(text, (p, word))| (text, (group_of[&p], word))).collect();

    // Pass 2: compute each group's first-byte offset in the per-byte liveness bitset.
    let mut units = 0usize;
    for g in groups.iter_mut() {
        g.first = units;
        units += g.bytes as usize;
    }

    // Pass 3: mark groups referenced by an indirect `[place],y` operand as direct-page.
    for b in &lf.blocks {
        for it in &b.items {
            let LItem::Instr(i) = it else { continue; };
            let Some(op) = i.op() else { continue; };
            if let LOperand::Mem(m) = &op {
                if m.indirect && m.frame() {
                    if let Some(owner) = &i.owner {
                        let p = interner.intern(&owner.key, owner.incoming);
                        if let Some(&gi) = group_of.get(&p) {
                            groups[gi].direct = true;
                        }
                    }
                }
            }
        }
    }

    // Build the Analysis shell, then run interfere + coalesce.
    let place_info = interner.list;
    let mut an = Analysis {
        group_of,
        groups,
        by_unit: Vec::new(),
        access: HashMap::default(),
        place_at_op,
        live_in: HashMap::default(),
        place_info,
    };
    let copies = interfere(lf, tracked, &mut an, units);
    coalesce(&copies, &mut an.groups, limit, lf.name());
    an
}

/// Makes the places of every mark one group, in the order of the code. The group of the place a
/// copy writes stays where it is in the order and takes the members of the other, whose position
/// goes: colouring gives out the addresses in this order, so which of the two stays decides where
/// the places after them lie. Gives every group its final index.
fn merge_marked(
    lf: &LFunction,
    interner: &mut Interner,
    group_of: &mut HashMap<Place, usize>,
    groups: &mut Vec<Group>,
) {
    let mut gone = vec![false; groups.len()];
    for m in lf.blocks.iter().flat_map(|b| &b.items) {
        let LItem::Mark(m) = m else { continue };
        for c in &m.copies {
            if c.to.word != c.from.word {
                panic!("a copy between different bytes of two places in {}", lf.name());
            }
            let a = group_of[&interner.intern(&c.to.key, c.to.incoming)];
            let b = group_of[&interner.intern(&c.from.key, c.from.incoming)];
            if a == b {
                continue;
            }
            let from = std::mem::take(&mut groups[b]);
            let to = &mut groups[a];
            if to.fixed.is_some() && from.fixed.is_some() && to.fixed != from.fixed {
                panic!("a copy without code between two fixed places in {}", lf.name());
            }
            for &p in &from.members {
                group_of.insert(p, a);
            }
            to.members.extend(from.members);
            to.fixed = to.fixed.or(from.fixed);
            to.external |= from.external;
            to.bytes = to.bytes.max(from.bytes);
            gone[b] = true;
        }
    }
    let mut index = vec![0usize; groups.len()];
    let mut n = 0;
    for (k, gone) in gone.iter().enumerate() {
        index[k] = n;
        n += usize::from(!gone);
    }
    let mut k = 0;
    groups.retain(|_| {
        k += 1;
        !gone[k - 1]
    });
    for (k, g) in groups.iter_mut().enumerate() {
        g.index = k;
    }
    for g in group_of.values_mut() {
        *g = index[*g];
    }
}

/// Build the interference graph: `access` per item, `live_in` per block (backward dataflow),
/// `by_unit` (per-byte group index). Returns the list of coalescable copy edges
/// (`(group_a_index, group_b_index)`).
fn interfere(
    lf: &LFunction,
    tracked: &dyn Fn(&str, bool) -> bool,
    an: &mut Analysis,
    units: usize,
) -> Vec<(usize, usize)> {
    // by_unit: for each byte in the function-wide space, the group index that owns it.
    let mut by_unit: Vec<usize> = vec![0; units];
    for g in &an.groups {
        for k in 0..(g.bytes as usize) {
            by_unit[g.first + k] = g.index;
        }
    }

    let mut access: HashMap<usize, Access> = HashMap::default();
    let mut copies: Vec<(usize, usize)> = Vec::new();

    // Pass 1: per-block, left-to-right: determine each item's Access + record STA-of-A as copy.
    let mut flat = 0usize;
    for b in &lf.blocks {
        // A's known contents: the group and byte it was last loaded from / stored to; m16 width.
        let mut a_from: Option<usize> = None; // group index
        let mut a_byte: i32 = -1;
        let mut a_wide: bool = false;
        for it in &b.items {
            if let LItem::Mark(m) = it {
                // the bytes are read as one value's and written as the other's, in the same group
                let mut acc = Access { reads: Vec::new(), writes: Vec::new(), copy_of: None };
                for c in &m.copies {
                    let (gi, _) = owner_group(an, Some(&c.from)).expect("group for a marked place");
                    let first = an.groups[gi].first;
                    for k in 0..c.bytes {
                        if tracked(&c.from.key, c.from.incoming) {
                            acc.reads.push(first + (c.from.word + k) as usize);
                        }
                        if tracked(&c.to.key, c.to.incoming) {
                            acc.writes.push(first + (c.to.word + k) as usize);
                        }
                    }
                }
                access.insert(flat, acc);
            }
            if let LItem::Instr(i) = it {
                let t = resolve_touches(i, tracked);
                let mut copy_of: Option<usize> = None;
                if let Some(t) = &t {
                    let place = Place { key: PlaceKey(interner_lookup(&an.place_info, &t.key, t.incoming)), incoming: t.incoming };
                    let gi = *an.group_of.get(&place).expect("group for a tracked owner must exist");
                    if t.word + t.width > an.groups[gi].bytes {
                        panic!("instr reaches past its place in {}", lf.name());
                    }
                    let base = an.groups[gi].first + t.word as usize;
                    let at: Vec<usize> = (0..t.width as usize).map(|k| base + k).collect();
                    if i.mnemonic == "sta" && a_from.is_some() && a_wide == i.m16 && a_byte == t.word {
                        copy_of = a_from;
                    }
                    let reads_v = if t.reads { at.clone() } else { Vec::new() };
                    let writes_v = if t.writes { at.clone() } else { Vec::new() };
                    access.insert(flat, Access { reads: reads_v, writes: writes_v, copy_of });
                    if t.writes && a_from == Some(gi) {
                        a_from = None;
                    }
                }

                // Track A's contents the way Java's `interfere` does.
                match i.mnemonic.as_str() {
                    "lda" => {
                        let plain = t.is_some() && matches!(i.op(), Some(LOperand::Mem(ref m)) if !m.indirect);
                        if let (true, Some(t)) = (plain, &t) {
                            let place = Place { key: PlaceKey(interner_lookup(&an.place_info, &t.key, t.incoming)), incoming: t.incoming };
                            let gi = *an.group_of.get(&place).expect("group for tracked owner");
                            a_from = Some(gi);
                            a_byte = t.word;
                            a_wide = i.m16;
                        } else {
                            a_from = None;
                            a_byte = -1;
                            a_wide = i.m16;
                        }
                    }
                    "sta" => {
                        if let Some(t) = &t {
                            if t.writes && a_from.is_none() {
                                let place = Place { key: PlaceKey(interner_lookup(&an.place_info, &t.key, t.incoming)), incoming: t.incoming };
                                let gi = *an.group_of.get(&place).expect("group for tracked owner");
                                a_from = Some(gi);
                                a_byte = t.word;
                                a_wide = i.m16;
                            }
                        }
                    }
                    "stx" | "sty" | "stz" | "ldx" | "ldy" | "cpx" | "cpy" | "cmp" | "clc" | "sec"
                    | "inx" | "dex" | "iny" | "dey" | "tax" | "tay" | "txy" | "tyx" | "nop" => { }
                    _ => { a_from = None; }
                }
                if i.from_copy && i.m16 && i.mnemonic == "sta" {
                    a_from = None; // the copy may become no code: what A holds is not known
                }
            }
            flat += 1;
        }
    }

    // Pass 2: backward liveness to a fixed point.
    let successors = lf.successors();
    let mut preds: HashMap<usize, Vec<usize>> = HashMap::default();
    for bi in 0..lf.blocks.len() {
        for &s in &successors[bi] {
            preds.entry(s).or_default().push(bi);
        }
    }
    let mut live_in: HashMap<usize, BitSet> = HashMap::default();
    for bi in 0..lf.blocks.len() {
        live_in.insert(bi, BitSet::new());
    }
    use std::collections::VecDeque;
    let mut work: VecDeque<usize> = (0..lf.blocks.len()).rev().collect();
    let flat_start = block_flat_starts(lf);
    while let Some(bi) = work.pop_front() {
        let mut live = live_out_from(bi, &successors, &live_in);
        let items = &lf.blocks[bi].items;
        for k in (0..items.len()).rev() {
            let flat_k = flat_start[bi] + k;
            transfer(access.get(&flat_k), &mut live);
        }
        if live != *live_in.get(&bi).unwrap() {
            live_in.insert(bi, live);
            if let Some(ps) = preds.get(&bi) {
                for &p in ps {
                    if !work.contains(&p) { work.push_back(p); }
                }
            }
        }
    }

    // Pass 3: interference — a write that happens while another group's byte is live after the
    // write conflicts, unless the write stores what A was loaded from at that byte of that
    // group (copy_of mark).
    for bi in 0..lf.blocks.len() {
        let mut live = live_out_from(bi, &successors, &live_in);
        let items = &lf.blocks[bi].items;
        for k in (0..items.len()).rev() {
            let flat_k = flat_start[bi] + k;
            if let Some(a) = access.get(&flat_k).cloned() {
                // Bytes this access writes, by their offset within the writer's group.
                let mut copied = BitSet::new();
                for &w in &a.writes {
                    copied.set(w - an.groups[by_unit[w]].first);
                }
                for &w in &a.writes {
                    let gi = by_unit[w];
                    if let Some(cop) = a.copy_of {
                        if cop != gi {
                            an.groups[gi].same_place_only.set(cop);
                            an.groups[cop].same_place_only.set(gi);
                            copies.push((gi, cop));
                        }
                    }
                    for x in live.iter() {
                        let ni = by_unit[x];
                        if ni != gi && !(Some(ni) == a.copy_of && copied.get(x - an.groups[ni].first)) {
                            an.groups[gi].conflicts.set(ni);
                            an.groups[ni].conflicts.set(gi);
                        }
                    }
                }
                transfer(Some(&a), &mut live);
            }
        }
    }

    an.access = access;
    an.live_in = live_in;
    an.by_unit = by_unit;
    copies
}

fn block_flat_starts(lf: &LFunction) -> Vec<usize> {
    let mut out = Vec::with_capacity(lf.blocks.len());
    let mut n = 0usize;
    for b in &lf.blocks {
        out.push(n);
        n += b.items.len();
    }
    out
}

fn live_out_from(bi: usize, successors: &[Vec<usize>], live_in: &HashMap<usize, BitSet>) -> BitSet {
    let mut out = BitSet::new();
    for &s in &successors[bi] {
        if let Some(l) = live_in.get(&s) {
            out.or(l);
        }
    }
    out
}

fn transfer(a: Option<&Access>, live: &mut BitSet) {
    let Some(a) = a else { return; };
    for &w in &a.writes { live.clear(w); }
    for &r in &a.reads { live.set(r); }
}

/// Look up the PlaceKey index of a given `(key, incoming)` in the pre-built place_info list.
/// Panics if not found (analyse already interned every Place it builds a group for).
fn interner_lookup(place_info: &[(String, bool)], key: &str, incoming: bool) -> usize {
    place_info.iter().position(|(k, i)| k == key && *i == incoming)
        .unwrap_or_else(|| panic!("unknown place ({}, {})", key, incoming))
}

// --------------------------------------------------- assign_places

/// Rewrites every frame operand of `lf` to use the real address its group got after
/// [`colour`], and puts marks in the place of φ copies that became no code. Mirrors Java's
/// `MirCodeGen.assignPlaces`.
///
/// `abs_frame` is the base symbol the operand keeps as a prefix (`dampf_frame` for main code,
/// `dampf_frame_irq` for IRQ handlers). The operand's current offset is the group's placed
/// address (`.at`) plus the owner's word byte offset, re-rendered with the right size prefix.
pub fn assign_places(lf: &mut LFunction, an: &Analysis, abs_frame: &str) {
    for b in &mut lf.blocks {
        for it in &mut b.items {
            let LItem::Instr(i) = it else { continue; };
            let Some(text) = i.operand.clone() else { continue; };
            // Prefer the LInstr.owner (precise, per-operand): text-identical operands from
            // different values get distinct groups. Fall back to the text-indexed
            // `place_at_op` for operands the selector did not stamp with an owner.
            let (gi, word) = match owner_group(an, i.owner.as_ref()) {
                Some((g, w)) => (g, w),
                None => match an.place_at_op.get(&text) {
                    Some(&(g, w)) => (g, w),
                    None => continue,
                },
            };
            let rep_gi = rep(&an.groups, gi);
            let at = an.groups[rep_gi].at;
            if at < 0 { continue; }
            let new_text = rewrite_frame_operand(&text, at + word, abs_frame);
            if let Some(nt) = new_text {
                i.operand = Some(nt);
            }
        }
    }
    mark_coalesced_copies(lf);
}

/// Puts a mark in the place of each `lda X / sta X` pair [`crate::backend::selection::Selection::copy`]
/// emits for a φ copy when colouring placed both sides at the same address. Java models those as a
/// single `dampf.lir.LCopy` node, expanded during `MirCodeGen.assignPlaces` to `lda from /
/// sta to` where the two sides differ and to an `LMark` where they do not; the Rust LIR has no
/// `LCopy` node, so `Selection::copy` writes both halves pre-flagged with `from_copy`. The mark says
/// for [`crate::lir::place_check`] that the bytes are the other owner's now.
fn mark_coalesced_copies(lf: &mut LFunction) {
    for b in &mut lf.blocks {
        let items = &mut b.items;
        let mut k = 0usize;
        while k < items.len() {
            let Some(j) = next_instr(items, k) else { break };
            let Some(l) = next_instr(items, j + 1) else { break };
            if is_coalesced_copy_pair(&items[j], &items[l]) {
                let copies = match (&items[j], &items[l]) {
                    (LItem::Instr(LInstr { owner: Some(from), .. }), LItem::Instr(LInstr { owner: Some(to), .. })) =>
                        vec![MarkCopy { to: to.clone(), from: from.clone(), bytes: 2 }],
                    _ => Vec::new(),
                };
                items[j] = LItem::Mark(LMark { copies });
                items.remove(l);
                k = l;
            } else {
                k = j + 1;
            }
        }
    }
}

/// Index of the next `LItem::Instr` at or after `from`, or `None`.
fn next_instr(items: &[LItem], from: usize) -> Option<usize> {
    (from..items.len()).find(|&k| matches!(items[k], LItem::Instr(_)))
}

/// Whether `a` and `b` are the two halves of one φ copy (`Selection::copy`, 16 bits).
fn is_copy_pair(a: &LItem, b: &LItem) -> bool {
    let (LItem::Instr(ai), LItem::Instr(bi)) = (a, b) else { return false };
    ai.from_copy && bi.from_copy && ai.m16 && bi.m16 && ai.mnemonic == "lda" && bi.mnemonic == "sta"
}

fn is_coalesced_copy_pair(a: &LItem, b: &LItem) -> bool {
    let (LItem::Instr(ai), LItem::Instr(bi)) = (a, b) else { return false };
    is_copy_pair(a, b) && ai.operand.is_some() && ai.operand == bi.operand
}

/// Look up `(group index, byte offset within owner)` from an `Owner`. Resolves the owner's
/// `(key, incoming)` to its interned [`PlaceKey`], then follows the `group_of` map — so a
/// place whose group was coalesced into another (its `into` is `Some`) still maps to its
/// original (coalesced) group. `assign_places` then calls [`rep`] on that index to get the
/// placement representative.
pub(crate) fn owner_group(an: &Analysis, owner: Option<&crate::lir::Owner>) -> Option<(usize, i32)> {
    let owner = owner?;
    let pk = an
        .place_info
        .iter()
        .position(|(k, i)| k == &owner.key && *i == owner.incoming)?;
    let place = Place { key: PlaceKey(pk), incoming: owner.incoming };
    let &gi = an.group_of.get(&place)?;
    Some((gi, owner.word))
}

/// Rewrites a frame-place operand text to use byte address `new_off`. Preserves the operand's
/// shape (`z:` / `a:` prefix, index, indirect brackets). Returns `None` if `text` does not
/// parse as a frame operand.
fn rewrite_frame_operand(text: &str, new_off: i32, abs_frame: &str) -> Option<String> {
    // Direct frame operand (`z:dampf_frame+N`, `a:dampf_frame+N,x`, etc).
    if let LOperand::Mem(op) = LOperand::parse("lda", text) {
        if op.frame() {
            let dp = snes::in_direct_page(new_off, 2);
            let (base, width) = if dp {
                (FRAME.to_string(), crate::lir::Width::Dp)
            } else {
                (abs_frame.to_string(), crate::lir::Width::Abs)
            };
            let new_mem = crate::lir::Mem {
                width: if op.indirect { crate::lir::Width::None } else { width },
                base: if op.indirect { FRAME.to_string() } else { base },
                offset: new_off,
                index: op.index,
                indirect: op.indirect,
                owner: None,
            };
            return Some(new_mem.text());
        }
    }
    // Immediate reference (`.loword(dampf_frame+N)`).
    if let Some(rest) = text.strip_prefix("#.loword(") {
        if let Some(inner) = rest.strip_suffix(')') {
            if inner.starts_with(FRAME) || inner.starts_with(&format!("{FRAME}_")) {
                return Some(format!("#.loword({abs_frame}+{new_off})"));
            }
        }
    }
    None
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
        let mut group_of = HashMap::default();
        group_of.insert(p0, 0);
        group_of.insert(p1, 1);
        let mut an = Analysis { group_of, groups: std::mem::take(&mut groups), by_unit: Vec::new(), access: Default::default(), live_in: Default::default(), place_at_op: Default::default(), place_info: Vec::new() };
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
        let mut an = Analysis { group_of, groups: std::mem::take(&mut groups), by_unit: Vec::new(), access: Default::default(), live_in: Default::default(), place_at_op: Default::default(), place_info: Vec::new() };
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
        let mut an = Analysis { group_of, groups: std::mem::take(&mut groups), by_unit: Vec::new(), access: Default::default(), live_in: Default::default(), place_at_op: Default::default(), place_info: Vec::new() };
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
        let mut an = Analysis { group_of, groups: std::mem::take(&mut groups), by_unit: Vec::new(), access: Default::default(), live_in: Default::default(), place_at_op: Default::default(), place_info: Vec::new() };
        let addrs = colour(&mut an, 0, "t");
        let a = addrs[&p0];
        assert!(in_direct_page(a), "{a} is not in the direct page");
    }

    // ------------------------------------------------------------ marks

    use crate::lir::{LBlock, LDirective};

    fn owner(key: &str, word: i32) -> crate::lir::Owner {
        crate::lir::Owner { key: key.to_string(), incoming: false, word }
    }

    fn ins(mn: &str, key: &str, word: i32) -> LItem {
        LItem::Instr(LInstr::new(mn, Some(format!("z:{}+0", crate::lir::FRAME)), None, true).with_owner(Some(owner(key, word))))
    }

    fn mark(to: &str, from: &str, word: i32) -> LItem {
        LItem::Mark(LMark { copies: vec![MarkCopy { to: owner(to, word), from: owner(from, word), bytes: 2 }] })
    }

    fn code(items: Vec<LItem>) -> LFunction {
        let mut lf = LFunction { proc: LDirective::blank_line(), endproc: None, blocks: vec![LBlock { items: vec![] }] };
        lf.rebuild(items);
        lf
    }

    fn lookup(values: &[(&str, i32)]) -> OwnerLookup {
        OwnerLookup {
            bytes: values.iter().map(|(k, n)| ((k.to_string(), false), *n)).collect(),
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
        let m = LItem::Mark(LMark { copies: vec![MarkCopy { to: owner("b", 2), from: owner("a", 0), bytes: 2 }] });
        analyse(&code(vec![ins("sta", "a", 0), m]), &|_, _| true, &lookup(&[("a", 4), ("b", 4)]));
    }

    #[test]
    #[should_panic(expected = "two fixed places")]
    fn mark_between_two_fixed_places_is_refused() {
        let mut look = lookup(&[("a", 2), ("b", 2)]);
        look.fixed = HashMap::from_iter([(("a".to_string(), false), Some(0)), (("b".to_string(), false), Some(4))]);
        analyse(&code(vec![ins("sta", "a", 0), mark("b", "a", 0)]), &|_, _| true, &look);
    }
}
