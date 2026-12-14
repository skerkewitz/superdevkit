//! A closed integer interval shared by the Ranges analysis and the MIR itself.
//!
//! The analysis side computes intervals; a few passes (ParamRanges, PointerParams, IndexParams,
//! PointerOffsets, Induction, Inline, Collapse) also carry a per-Param / per-Phi `known`
//! interval that other passes read (SplitWords guards on it; Ranges joins it in). The type
//! has to live outside `analysis::ranges` because `mir.rs` carries the fields.

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Range {
    pub lo: i64,
    pub hi: i64,
}

impl Range {
    pub fn new(lo: i64, hi: i64) -> Self { Range { lo, hi } }

    pub fn within(&self, a: i64, b: i64) -> bool { self.lo >= a && self.hi <= b }

    pub fn join(&self, o: &Range) -> Range {
        Range { lo: self.lo.min(o.lo), hi: self.hi.max(o.hi) }
    }

    pub fn join_opt(&self, o: Option<Range>) -> Range {
        match o { Some(o) => self.join(&o), None => *self }
    }

    pub fn meet(&self, o: &Range) -> Option<Range> {
        let l = self.lo.max(o.lo);
        let h = self.hi.min(o.hi);
        if l > h { None } else { Some(Range { lo: l, hi: h }) }
    }

    pub fn contains(&self, v: i64) -> bool { v >= self.lo && v <= self.hi }
}

impl std::fmt::Display for Range {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.lo == self.hi { write!(f, "{}", self.lo) } else { write!(f, "{}..{}", self.lo, self.hi) }
    }
}
