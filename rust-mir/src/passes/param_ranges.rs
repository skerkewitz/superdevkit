//! ParamRanges. Scaffold port of `dampf.mir.ParamRanges`.
//!
//! Java narrows each parameter's known range from the join of argument ranges at its call
//! sites and stores the result in `Value.Param.known`. The rust-mir [`crate::mir::Param`]
//! has no `known` field yet (the rust-mir [`crate::analysis::ranges::Ranges`] analysis does
//! not read one either), so there is no downstream consumer: the pass would compute ranges
//! nothing would use.
//!
//! The scaffold keeps the pipeline slot and the Java call order right; when `Param.known`
//! and `Phi.known` are added to the rust-mir MIR (deferred to a follow-up slice, noted in
//! `JOURNAL.md`), this stub becomes a direct port of the Java algorithm.

use crate::mir::Module;

/// Runs ParamRanges on `m`. Currently a no-op (see module doc). Returns false.
pub fn run(_m: &mut Module) -> bool {
    false
}
