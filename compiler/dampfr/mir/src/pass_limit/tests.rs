use super::*;

#[test]
fn only_what_changed_something_counts_and_nothing_runs_after_the_limit() {
    let limit = PassLimit::new(Some(2), "");
    assert!(!limit.apply("A", "f", || false));
    assert!(limit.apply("B", "f", || true) && limit.allows());
    assert!(limit.apply("C", "f", || true) && !limit.allows());
    assert!(!limit.apply("D", "f", || unreachable!()));
    assert_eq!((limit.applied(), limit.last.lock().unwrap().as_str()), (2, "C on f"));
    assert!(!PassLimit::new(Some(0), "").allows());
}
