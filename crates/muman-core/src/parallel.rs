//! A fixed number of threads working through a list, for the steps
//! that spend their time waiting on subprocesses, and for work over a
//! whole library that keeps every core busy.
//!
//! A long run hands on its results a chunk at a time ([`chunked`]), so
//! what it has done is kept as it goes. The workers do not wait for a
//! chunk to be handed on before starting the next: one source can take
//! a hundred times another, as an hour-long video and a cover do, and
//! waiting for each chunk's slowest left every other worker idle at
//! every chunk's end. They run at most one chunk ahead of what has been
//! handed on, so the results held and the work done past a step that
//! fails stay a chunk.
//!
//! A panic on either side, in a worker's item or in handing a chunk on,
//! starts no more items, and is raised again with what it said once those
//! under way end: neither side is left waiting for what the other will
//! never do, so a bug ends the run rather than hanging it.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// Concurrent network lookups; more trips YouTube's rate limit sooner
/// than it saves time.
pub const LOOKUPS: usize = 4;

/// One worker per core: a library build is a few short ffmpeg runs.
#[must_use]
pub fn builds() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}

/// `f` over every item, `workers` at a time, results in item order.
pub fn map<T: Sync, U: Send>(items: &[T], workers: usize, f: impl Fn(&T) -> U + Sync) -> Vec<U> {
    let workers = workers.clamp(1, items.len().max(1));
    if workers == 1 {
        return items.iter().map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<U>>> = items.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    let result = f(item);
                    if let Ok(mut slot) = slots[i].lock() {
                        *slot = Some(result);
                    }
                }
            });
        }
    });
    slots
        .into_iter()
        .filter_map(|slot| slot.into_inner().ok().flatten())
        .collect()
}

/// `f` over `items` in chunks of a few per worker, `workers` at a time,
/// each chunk's results handed to `on_chunk` in item order, the workers
/// running on into the chunk after it meanwhile but no further; an error
/// from `on_chunk` starts no more and is returned once those under way
/// end, and a panic in `f` or `on_chunk` starts no more and is raised
/// again once they end.
pub fn chunked<T: Sync, U: Send, E>(
    items: &[T],
    workers: usize,
    f: impl Fn(&T) -> U + Sync,
    mut on_chunk: impl FnMut(&[T], Vec<U>) -> Result<(), E>,
) -> Result<(), E> {
    let size = workers.max(1) * 8;
    let workers = workers.clamp(1, items.len().max(1));
    if workers == 1 {
        for chunk in items.chunks(size) {
            on_chunk(chunk, chunk.iter().map(&f).collect())?;
        }
        return Ok(());
    }
    let next = AtomicUsize::new(0);
    let gate = Gate::new(2 * size);
    std::thread::scope(|scope| {
        let _panicking = gate.stops_on_panic();
        let (sent, received) = std::sync::mpsc::channel();
        let running: Vec<_> = (0..workers)
            .map(|_| {
                let sent = sent.clone();
                let (next, gate, f) = (&next, &gate, &f);
                scope.spawn(move || {
                    let _panicking = gate.stops_on_panic();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(i) else { break };
                        if !gate.wait_for(i) || sent.send((i, f(item))).is_err() {
                            break;
                        }
                    }
                })
            })
            .collect();
        drop(sent);
        let mut done: BTreeMap<usize, U> = BTreeMap::new();
        let mut handed = Ok(());
        // A worker that panicked never sends its item: it stops the others,
        // and the chunk waiting for it ends when every worker has.
        'chunks: for (n, chunk) in items.chunks(size).enumerate() {
            let start = n * size;
            while !(start..start + chunk.len()).all(|i| done.contains_key(&i)) {
                match received.recv() {
                    Ok((i, u)) => {
                        done.insert(i, u);
                    }
                    Err(_) => break 'chunks,
                }
            }
            let results = (start..start + chunk.len())
                .filter_map(|i| done.remove(&i))
                .collect();
            handed = on_chunk(chunk, results);
            if handed.is_err() {
                break;
            }
            gate.open_to(start + chunk.len() + 2 * size);
        }
        gate.stop();
        for worker in running {
            if let Err(panic) = worker.join() {
                std::panic::resume_unwind(panic);
            }
        }
        handed
    })
}

/// How far the workers of [`chunked`] may go: the first item none may
/// start yet, and whether they stop. Both change under one lock, which a
/// worker holds from reading them until it waits, so no change made
/// meanwhile goes unseen.
#[derive(Debug)]
struct Gate {
    open: Mutex<Open>,
    moved: Condvar,
}

#[derive(Debug)]
struct Open {
    /// The first item no worker may start yet.
    limit: usize,
    stop: bool,
}

impl Gate {
    fn new(limit: usize) -> Self {
        Self {
            open: Mutex::new(Open { limit, stop: false }),
            moved: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wait until item `i` may start: whether it may, or the workers stop.
    fn wait_for(&self, i: usize) -> bool {
        let mut open = self.lock();
        while i >= open.limit && !open.stop {
            open = self
                .moved
                .wait(open)
                .unwrap_or_else(PoisonError::into_inner);
        }
        !open.stop
    }

    /// Let the workers start every item before `limit`.
    fn open_to(&self, limit: usize) {
        self.lock().limit = limit;
        self.moved.notify_all();
    }

    /// Let the workers start no more items.
    fn stop(&self) {
        self.lock().stop = true;
        self.moved.notify_all();
    }

    /// What stops the workers once its thread panics, dropped as it unwinds.
    fn stops_on_panic(&self) -> StopsOnPanic<'_> {
        StopsOnPanic(self)
    }
}

/// Stops a [`Gate`]'s workers when dropped by a panic: one side of a
/// [`chunked`] run that panics leaves the other nothing to wait for.
#[derive(Debug)]
struct StopsOnPanic<'a>(&'a Gate);

impl Drop for StopsOnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_keep_the_items_order() {
        let items: Vec<u64> = (0..50).collect();
        let out = map(&items, 8, |n| {
            std::thread::sleep(std::time::Duration::from_millis(50 - n));
            n * 2
        });
        assert_eq!(out, items.iter().map(|n| n * 2).collect::<Vec<_>>());
    }

    #[test]
    fn chunks_are_handed_on_in_order_with_work_at_most_a_chunk_ahead() {
        let items: Vec<u64> = (0..50).collect();
        let started = std::sync::atomic::AtomicUsize::new(0);
        let mut seen = Vec::new();
        let mut sizes = Vec::new();
        chunked(
            &items,
            2,
            |n| {
                started.fetch_add(1, Ordering::Relaxed);
                std::thread::sleep(std::time::Duration::from_millis(n % 3));
                n * 2
            },
            |chunk, done| {
                let ahead = started.load(Ordering::Relaxed) - seen.len() - chunk.len();
                assert!(ahead <= 16, "{ahead} started past the next chunk");
                sizes.push(chunk.len());
                seen.extend(done);
                Ok::<(), ()>(())
            },
        )
        .unwrap();
        assert_eq!(seen, items.iter().map(|n| n * 2).collect::<Vec<_>>());
        assert_eq!(sizes, [16, 16, 16, 2], "the chunks as before");
    }

    #[test]
    fn a_chunk_refused_starts_no_work_past_the_next() {
        let items: Vec<u64> = (0..200).collect();
        let started = std::sync::atomic::AtomicUsize::new(0);
        let refused = chunked(
            &items,
            2,
            |_| {
                started.fetch_add(1, Ordering::Relaxed);
            },
            |chunk, _| if chunk[0] == 16 { Err("full") } else { Ok(()) },
        );
        assert_eq!(refused, Err("full"));
        assert!(started.load(Ordering::Relaxed) <= 48, "{started:?}");
    }

    /// What `run` panicked with, or `None`, failing the test where it
    /// neither panics nor returns within a few seconds.
    fn panic_of(run: impl FnOnce() + Send + 'static) -> Option<String> {
        let (sent, received) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).err();
            let said = panicked.map(|p| {
                p.downcast_ref::<&str>()
                    .map(ToString::to_string)
                    .or_else(|| p.downcast_ref::<String>().cloned())
                    .unwrap_or_default()
            });
            let _ = sent.send(said);
        });
        received
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("chunked still waits after 10 s")
    }

    #[test]
    fn a_task_that_panics_ends_the_run_with_its_panic() {
        let said = panic_of(|| {
            let items: Vec<u64> = (0..200).collect();
            let _ = chunked(
                &items,
                2,
                |&n| assert!(n != 3, "the fourth item gave up"),
                |_, _| Ok::<(), ()>(()),
            );
        });
        assert_eq!(said.as_deref(), Some("the fourth item gave up"));
    }

    #[test]
    fn a_hand_on_that_panics_ends_the_run_with_its_panic() {
        let said = panic_of(|| {
            let items: Vec<u64> = (0..200).collect();
            let _ = chunked(
                &items,
                2,
                |&n| n,
                |chunk, _| {
                    assert!(chunk[0] != 0, "the first chunk could not be kept");
                    Ok::<(), ()>(())
                },
            );
        });
        assert_eq!(said.as_deref(), Some("the first chunk could not be kept"));
    }

    #[test]
    fn work_runs_concurrently() {
        let items = [(); 8];
        let start = std::time::Instant::now();
        map(&items, 8, |()| {
            std::thread::sleep(std::time::Duration::from_millis(100));
        });
        // Eight in a row take 800 ms; a busy CI runner gets some slack.
        assert!(start.elapsed() < std::time::Duration::from_millis(700));
    }
}
