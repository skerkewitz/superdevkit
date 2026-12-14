//! Whole-program dead-code elimination. Direct port of `dampf.mir.Reachable`.
//!
//! The roots are the entry, the interrupt handlers and what hand-written assembly names; from
//! them a function reaches what it calls and every symbol whose address it takes, and a global
//! what its initial contents point to. [`run`] comes before the optimizer, so a function that is
//! called stays in the module even where every call is inlined; after the optimizer [`need_code`]
//! tells which functions need code of their own in the ROM. A global that no function names at
//! all stays: a test or a debugger may read it by its name.

use crate::mir::*;
use dampfr_frontend::collections::{HashMap, HashSet};

/// Removes from `m` what `roots` do not reach; returns how many functions and globals went.
pub fn run(m: &mut Module, roots: &[&str]) -> usize {
    let before = m.functions.len() + m.globals.len();
    let reached = reached(m, roots.iter().map(|r| r.to_string()).collect());
    let used_by_dropped: HashSet<String> = m.functions.iter()
        .filter(|f| !reached.contains(&f.name))
        .flat_map(addresses)
        .collect();
    let kept = std::mem::take(&mut m.functions).into_iter().filter(|f| reached.contains(&f.name));
    m.by_name.clear();
    for f in kept {
        m.push_function(f);
    }
    m.globals.retain(|g| reached.contains(&g.symbol) || !used_by_dropped.contains(&g.symbol));
    before - m.functions.len() - m.globals.len()
}

/// The functions of `m` that need code of their own in the ROM, after the optimizer: those the
/// roots, and every global the module keeps, reach through calls and taken addresses. The others
/// are inlined at every call (or their calls went with dead code).
pub fn need_code(m: &Module, roots: &[&str]) -> HashSet<String> {
    let all = roots.iter().map(|r| r.to_string()).chain(m.globals.iter().map(|g| g.symbol.clone())).collect();
    let reached = reached(m, all);
    m.functions.iter().map(|f| f.name.clone()).filter(|n| reached.contains(n)).collect()
}

/// Every symbol `work` reaches through calls, taken addresses and the globals' initial contents.
fn reached(m: &Module, mut work: Vec<String>) -> HashSet<String> {
    let globals: HashMap<&str, &Global> = m.globals.iter().map(|g| (g.symbol.as_str(), g)).collect();
    let mut reached: HashSet<String> = HashSet::default();
    while let Some(s) = work.pop() {
        if reached.contains(&s) {
            continue;
        }
        if let Some(f) = m.function(&s) {
            work.extend(addresses(f));
            work.extend(instrs(f).filter_map(|i| match &i.op {
                Op::Call { callee } => Some(callee.clone()),
                _ => None,
            }));
        }
        if let Some(g) = globals.get(s.as_str()) {
            work.extend(g.init.iter().filter_map(|d| d.symbol.clone()));
        }
        reached.insert(s);
    }
    reached
}

fn instrs(f: &Function) -> impl Iterator<Item = &Instr> {
    f.blocks.iter().flat_map(|b| &b.instrs).map(|i| &f.nodes[i.0])
}

/// The symbols whose addresses `f` takes.
fn addresses(f: &Function) -> impl Iterator<Item = String> + '_ {
    instrs(f).flat_map(|i| &i.ops).filter_map(|v| match v {
        Value::GlobalAddr(s) => Some(s.clone()),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    const PROGRAM: &str = "\
global @_used : 2
global @_dropped : 2
global @_unnamed : 2
global @_shared : 2
func @_main() -> void {
entry:
    call void @_callee()
    ret
}
func @_callee() -> void {
entry:
    store i16 @_used, 1
    store i16 @_shared, 1
    ret
}
func @_library() -> void {
entry:
    store i16 @_dropped, 1
    store i16 @_shared, 2
    ret
}
";

    #[test]
    fn drops_what_the_entry_does_not_reach_and_the_globals_only_that_used() {
        let mut m = parse(PROGRAM);
        assert_eq!(run(&mut m, &["_main"]), 2);
        let names: Vec<&str> = m.functions.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["_main", "_callee"]);
        assert_eq!(m.function("_callee").unwrap().name, "_callee"); // the lookup by name follows
        assert!(m.function("_library").is_none());
        let globals: Vec<&str> = m.globals.iter().map(|g| g.symbol.as_str()).collect();
        assert_eq!(globals, ["_used", "_unnamed", "_shared"]);
    }

    #[test]
    fn a_function_nothing_calls_any_more_needs_no_code() {
        let m = parse(PROGRAM);
        let need = need_code(&m, &["_main"]);
        assert!(need.contains("_main") && need.contains("_callee") && !need.contains("_library"));
    }
}
