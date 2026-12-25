//! The threads a [`VecEnv`](pikapro_rl::env::VecEnv) step runs on when it
//! writes straight into numpy's memory: a rayon-core pool, whose threads
//! outlive the call and may borrow the arrays. (pikapro-rl, without
//! dependencies or `unsafe` code, can only start threads for each call,
//! which costs more.)

use std::sync::OnceLock;

use pikapro_rl::env::{StartThreads, StepThreads};
use rayon_core::{ThreadPool, ThreadPoolBuilder};

/// The pool, started by the first call that needs it.
#[derive(Debug, Default)]
pub struct LastingThreads {
    pool: OnceLock<Started>,
}

impl LastingThreads {
    /// The bytes per thread from which a step runs on these threads rather
    /// than on the environment's workers, whose outputs the calling thread
    /// then copies
    /// ([`EnvConfig::direct_bytes_per_thread`](pikapro_rl::env::EnvConfig)):
    /// about where the two take the same time stepping back to back (n = 128
    /// on 4 threads, championsvgc). With a policy's turn between steps these
    /// threads win earlier.
    pub const BYTES_PER_THREAD: usize = 384 << 10;
}

#[derive(Debug)]
struct Started {
    /// `None` if the system won't start its threads.
    pool: Option<ThreadPool>,
    /// The process it runs in: after a fork the child has none of its
    /// threads, and would wait for them for ever.
    process: u32,
}

impl StepThreads for LastingThreads {
    fn run(&self, threads: usize, job: &(dyn Fn(usize) + Sync)) {
        let started = self.pool.get_or_init(|| Started {
            // (At least one: rayon reads 0 as one thread per core.)
            pool: ThreadPoolBuilder::new()
                .num_threads(threads.saturating_sub(1).max(1))
                .thread_name(|_| "pikapro-step".into())
                .build()
                .ok(),
            process: std::process::id(),
        });
        match &started.pool {
            Some(pool) if started.process == std::process::id() && pool.current_num_threads() + 1 == threads => {
                pool.in_place_scope(|scope| {
                    scope.spawn_broadcast(|_, thread| job(thread.index() + 1));
                    job(0);
                });
            }
            // No pool, a forked child, or another number of threads.
            _ => StartThreads.run(threads, job),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Every thread number once, and only once all are through, call after
    /// call; another number of threads than the pool's works too.
    #[test]
    fn every_thread_runs_the_job_once() {
        let threads = LastingThreads::default();
        for n in [4, 4, 2, 1, 4] {
            for _ in 0..50 {
                let ran = Mutex::new(Vec::new());
                threads.run(n, &|t| ran.lock().unwrap().push(t));
                let mut ran = ran.into_inner().unwrap();
                ran.sort_unstable();
                assert_eq!(ran, (0..n).collect::<Vec<_>>());
            }
        }
    }
}
