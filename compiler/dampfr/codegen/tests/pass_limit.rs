//! The pass limit (docs/archive/compiler-flaws.md, T3): with the limit n the optimizer stops after n applications
//! that changed something, with 0 it changes nothing, and with the number of applications the passes make anyway it
//! gives what it gives without a limit. `dampf.mir.PassLimitTest`, on the same program.

mod runner;

use dampfr_mir::mir::Module;
use dampfr_mir::optimizer;
use dampfr_mir::pass_limit::PassLimit;
use dampfr_mir::printer::print;

/// A program that inlines, scales index parameters and runs most loop passes.
fn program() -> Module {
    let source = runner::top().join("compiler/dampf/src/test/resources/exec/pair_loops.c");
    dampfr_mir::lower::lower(&runner::front_end(&source).unwrap())
}

fn optimized(limit: &PassLimit) -> String {
    let mut m = program();
    optimizer::run_verified(&mut m, true, limit);
    print(&m)
}

#[test]
fn the_limit_stops_the_passes_where_it_says() {
    let all = PassLimit::none();
    let full = optimized(&all);
    let total = all.applied();
    assert!(total > 20, "pair_loops.c should keep the passes busy, not {total} applications");
    assert_eq!(all.last(), None, "without a limit the last application is not kept");

    assert_eq!(optimized(&PassLimit::new(Some(0), "")), print(&program()), "with the limit 0 no pass changes anything");
    assert_eq!(optimized(&PassLimit::new(Some(total), "")), full, "the limit {total} lets every application run");
    assert_eq!(optimized(&PassLimit::new(Some(total + 10), "")), full);

    for n in [1, total / 2, total - 1] {
        let limit = PassLimit::new(Some(n), "");
        let text = optimized(&limit);
        assert_eq!(limit.applied(), n, "the limit {n}");
        assert!(limit.last().is_some_and(|l| l.contains(" on ")), "the limit {n}: {:?}", limit.last());
        assert_ne!(text, full, "the limit {n} of {total} leaves something undone");
    }
}
