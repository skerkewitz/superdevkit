//! The functions of a program are compiled on all processors: each step that treats one function at a time
//! runs for several functions at once. The result is the same as in order, for any number of threads,
//! because a function sees only what its callees left, and they are done before it starts.
//!
//! `DAMPFR_THREADS` sets the number of threads; without it, there are as many as processors. With a limit of
//! the passes (`--opt-limit`) there is one: the limit counts their applications in dampf's order.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::{Condvar, Mutex};
use std::thread;

/// How many threads compile at once.
pub fn threads() -> usize {
    std::env::var("DAMPFR_THREADS").ok().and_then(|n| n.trim().parse().ok()).filter(|&n| n > 0)
        .unwrap_or_else(|| thread::available_parallelism().map_or(1, usize::from))
}

/// `work` for each of `items`, on up to `threads` threads; the results in the order of the items.
pub fn map<T: Sync, R: Send>(threads: usize, items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let results: Vec<Mutex<Option<R>>> = items.iter().map(|_| Mutex::new(None)).collect();
    let next = Mutex::new(0);
    let worker = || loop {
        let i = {
            let mut next = next.lock().expect("no thread panicked while it held the counter");
            let i = *next;
            *next += 1;
            i
        };
        let Some(item) = items.get(i) else { return };
        *results[i].lock().expect("one thread writes each result") = Some(work(item));
    };
    run_threads(threads, items.len(), &worker);
    results.into_iter().map(|r| r.into_inner().expect("no thread panicked").expect("every item was done")).collect()
}

/// `work` for each item of `order`, on up to `threads` threads, an item only after the ones `before` names,
/// which come earlier in `order`. Of the items that are ready, the one earliest in `order` starts first: on one
/// thread they run in that order. The result is each item's, by item, `None` for one that was not done.
///
/// An error ends it as it would end the items in order: the first error in `order` is the result, and no item
/// after it starts (the ones that wait for it never could).
pub fn in_order_of_need<R: Send, E: Send>(
    threads: usize,
    order: &[usize],
    before: impl Fn(usize) -> Vec<usize>,
    work: impl Fn(usize) -> Result<R, E> + Sync,
) -> Result<Vec<Option<R>>, E> {
    let size = order.iter().max().map_or(0, |m| m + 1);
    let mut waiting_for = vec![0usize; size];
    let mut after: Vec<Vec<usize>> = vec![Vec::new(); size];
    let mut position = vec![usize::MAX; size];
    for (p, &i) in order.iter().enumerate() {
        position[i] = p;
    }
    for &i in order {
        for b in before(i) {
            assert!(position[b] < position[i], "{b} comes before {i} in the order");
            waiting_for[i] += 1;
            after[b].push(i);
        }
    }
    let ready = order.iter().copied().filter(|&i| waiting_for[i] == 0).map(|i| Reverse((position[i], i))).collect();
    let state = Mutex::new(State { ready, waiting_for, running: 0, first_error: usize::MAX, stopped: false });
    let changed = Condvar::new();
    let results: Vec<Mutex<Option<Result<R, E>>>> = (0..size).map(|_| Mutex::new(None)).collect();

    let worker = || loop {
        let i = {
            let mut s = state.lock().expect("no thread panicked while it held the state");
            loop {
                if s.stopped {
                    return;
                }
                if let Some(Reverse((p, i))) = s.ready.pop() {
                    if p > s.first_error {
                        continue; // its result would not count
                    }
                    s.running += 1;
                    break i;
                }
                if s.running == 0 {
                    return; // nothing runs that could make another item ready
                }
                s = changed.wait(s).expect("no thread panicked while it held the state");
            }
        };
        // a panic in `work` stops the others: they would wait for this item
        let stop_on_panic = StopOnPanic { state: &state, changed: &changed };
        let result = work(i);
        std::mem::forget(stop_on_panic);
        let ok = result.is_ok();
        *results[i].lock().expect("one thread writes each result") = Some(result);
        let mut s = state.lock().expect("no thread panicked while it held the state");
        s.running -= 1;
        if !ok {
            s.first_error = s.first_error.min(position[i]);
        } else {
            for &a in &after[i] {
                s.waiting_for[a] -= 1;
                if s.waiting_for[a] == 0 {
                    s.ready.push(Reverse((position[a], a)));
                }
            }
        }
        changed.notify_all();
    };
    run_threads(threads, order.len(), &worker);

    let mut results: Vec<Option<Result<R, E>>> =
        results.into_iter().map(|r| r.into_inner().expect("no thread panicked")).collect();
    let mut out = Vec::with_capacity(size);
    out.resize_with(size, || None);
    for &i in order {
        match results[i].take() {
            Some(Ok(r)) => out[i] = Some(r),
            Some(Err(e)) => return Err(e),
            None => {}
        }
    }
    Ok(out)
}

struct State {
    /// By position in the order, the earliest first.
    ready: BinaryHeap<Reverse<(usize, usize)>>,
    waiting_for: Vec<usize>,
    running: usize,
    /// The position of the earliest item whose work failed.
    first_error: usize,
    stopped: bool,
}

/// Dropped only when the work panics (it is forgotten otherwise): then no thread starts another item, and the
/// panic goes on to the caller of the threads.
struct StopOnPanic<'a> {
    state: &'a Mutex<State>,
    changed: &'a Condvar,
}

impl Drop for StopOnPanic<'_> {
    fn drop(&mut self) {
        if let Ok(mut s) = self.state.lock() {
            s.stopped = true;
        }
        self.changed.notify_all();
    }
}

/// Runs `worker` on up to `threads` threads, no more than there are `items`, this one among them. A panic in any
/// of them is passed on.
fn run_threads(threads: usize, items: usize, worker: &(impl Fn() + Sync)) {
    let count = threads.min(items).max(1);
    if count == 1 {
        worker();
        return;
    }
    thread::scope(|scope| {
        for _ in 1..count {
            scope.spawn(worker);
        }
        worker();
    });
}

#[cfg(test)]
mod tests;
