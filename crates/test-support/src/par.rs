//! A small ordered parallel map for the corpus sweeps.
//!
//! The corpus tests run one independent process per fixture (`tn check`, `tn fmt`,
//! `opt`), so the work is process-bound and a plain thread pool is enough. The
//! result vector keeps the input order, so a report never depends on scheduling.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Number of workers for a corpus sweep: `TN_TEST_JOBS` when set to a positive
/// number, otherwise `min(cores, 16)`. The cap is where the measured
/// gain stops (16 cores: 3 workers 175 s, 4 workers 158 s, 16 workers 116 s, 24 or 32
/// workers no better).
pub fn jobs() -> usize {
    std::env::var("TN_TEST_JOBS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map_or(4, |n| n.get())
                .min(16)
        })
}

/// Applies `f` to every item on [`jobs`] worker threads and returns the results in
/// the order of `items`. `f` receives the item's index too, for a name that must
/// be unique among concurrent calls. A panic in `f` propagates once the other
/// workers finish.
pub fn par_map<T, R, F>(items: &[T], f: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(usize, &T) -> R + Sync,
{
    let workers = jobs().min(items.len().max(1));
    let next = AtomicUsize::new(0);
    let slots: Mutex<Vec<Option<R>>> = Mutex::new((0..items.len()).map(|_| None).collect());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(index) else {
                    break;
                };
                let result = f(index, item);
                slots.lock().unwrap_or_else(|e| e.into_inner())[index] = Some(result);
            });
        }
    });
    slots
        .into_inner()
        .unwrap_or_else(|e| e.into_inner())
        .into_iter()
        .map(|slot| slot.expect("every item is mapped"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_keep_the_input_order() {
        let items: Vec<usize> = (0..200).collect();
        let out = par_map(&items, |i, v| {
            assert_eq!(i, *v);
            v * 2
        });
        assert_eq!(out, (0..200).map(|v| v * 2).collect::<Vec<_>>());
    }

    #[test]
    fn an_empty_input_is_an_empty_output() {
        let items: Vec<u8> = Vec::new();
        assert!(par_map(&items, |_, v| *v).is_empty());
    }
}
