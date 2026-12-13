//! A limit on pass applications, to find the pass that broke a program. Port of
//! `dampf.util.PassLimit`, which says what counts as an application: the program must be the same as
//! dampf's at every limit, so a pass here says that it changed something exactly where Java's does.

use std::cell::{Cell, RefCell};
use std::io::Write;

/// The limit of a build without `--opt-limit`.
pub const ENV: &str = "DAMPF_OPT_LIMIT";
/// A file to which the message of a limit that is reached is appended.
const LOG_ENV: &str = "DAMPF_OPT_LIMIT_LOG";

pub struct PassLimit {
    /// How many applications may run.
    limit: Option<u64>,
    /// What the limit is applied to, for the report.
    program: String,
    applied: Cell<u64>,
    last: RefCell<String>,
}

impl PassLimit {
    pub fn new(limit: Option<u64>, program: &str) -> PassLimit {
        PassLimit { limit, program: program.to_string(), applied: Cell::new(0), last: RefCell::default() }
    }

    pub fn none() -> PassLimit {
        PassLimit::new(None, "")
    }

    /// Whether there is a limit.
    pub fn limited(&self) -> bool {
        self.limit.is_some()
    }

    /// Whether another application may run.
    pub fn allows(&self) -> bool {
        self.limit.is_none_or(|limit| self.applied.get() < limit)
    }

    /// Runs a pass that says whether it changed something, unless the limit is reached.
    pub fn apply(&self, pass: &str, function: &str, run: impl FnOnce() -> bool) -> bool {
        let changed = self.allows() && run();
        if changed {
            self.count(pass, function);
        }
        changed
    }

    /// Counts an application the caller made, after [`PassLimit::allows`] said it may.
    pub fn count(&self, pass: &str, function: &str) {
        self.applied.set(self.applied.get() + 1);
        if self.limit.is_some() {
            *self.last.borrow_mut() = format!("{pass} on {function}");
        }
        if self.limit == Some(self.applied.get()) {
            self.report();
        }
    }

    /// The applications so far.
    pub fn applied(&self) -> u64 {
        self.applied.get()
    }

    fn report(&self) {
        let program = if self.program.is_empty() { String::new() } else { format!(" in {}", self.program) };
        let line = format!("dampf: pass limit {} reached{program}; the last application: {}", self.applied(), self.last.borrow());
        eprintln!("{line}");
        let Some(log) = std::env::var(LOG_ENV).ok().filter(|l| !l.trim().is_empty()) else { return };
        let file = std::fs::OpenOptions::new().create(true).append(true).open(&log);
        if let Err(e) = file.and_then(|mut f| writeln!(f, "{line}")) {
            eprintln!("dampf: cannot write {log}: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changed_something_counts_and_nothing_runs_after_the_limit() {
        let limit = PassLimit::new(Some(2), "");
        assert!(!limit.apply("A", "f", || false));
        assert!(limit.apply("B", "f", || true) && limit.allows());
        assert!(limit.apply("C", "f", || true) && !limit.allows());
        assert!(!limit.apply("D", "f", || unreachable!()));
        assert_eq!((limit.applied(), limit.last.borrow().as_str()), (2, "C on f"));
        assert!(!PassLimit::new(Some(0), "").allows());
    }
}
