//! Idle unloading for in-process engines.
//!
//! The local TinyASR model is loaded lazily and released after a configurable
//! idle period. The policy runs on one parked thread that only wakes when work
//! starts or ends, or when a deadline expires; there is no periodic polling.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Default delay before an unused local model is released.
pub const DEFAULT_IDLE_UNLOAD_SECS: u64 = 300;

struct State {
    busy: usize,
    timeout: Duration,
    deadline: Option<Instant>,
    shutdown: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Schedules a callback after the last unit of work finishes and the idle
/// timeout passes. A zero timeout runs the callback as soon as work ends.
pub struct IdleUnloader {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

/// Marks work in progress; the idle timer starts when the last guard drops.
pub struct BusyGuard {
    shared: Arc<Shared>,
}

impl IdleUnloader {
    /// `on_idle` runs on the unloader thread while the internal lock is held,
    /// so new work waits for an unload in progress. It must not call back
    /// into this `IdleUnloader`.
    pub fn spawn<F>(timeout: Duration, on_idle: F) -> Self
    where
        F: Fn() + Send + 'static,
    {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                busy: 0,
                timeout,
                deadline: None,
                shutdown: false,
            }),
            wake: Condvar::new(),
        });
        let thread_shared = Arc::clone(&shared);
        let worker = std::thread::Builder::new()
            .name("gooyesh-idle-unloader".into())
            .spawn(move || run(thread_shared, on_idle))
            .expect("failed to spawn idle unloader thread");
        Self {
            shared,
            worker: Mutex::new(Some(worker)),
        }
    }

    pub fn busy(&self) -> BusyGuard {
        let mut state = self.shared.lock();
        state.busy += 1;
        state.deadline = None;
        drop(state);
        self.shared.wake.notify_all();
        BusyGuard {
            shared: Arc::clone(&self.shared),
        }
    }

    /// Starts the idle timer if nothing is running, e.g. after a manual load.
    pub fn schedule(&self) {
        let mut state = self.shared.lock();
        if state.busy == 0 {
            state.deadline = Some(Instant::now() + state.timeout);
        }
        drop(state);
        self.shared.wake.notify_all();
    }

    /// Stops any pending unload, e.g. after a manual unload.
    pub fn cancel(&self) {
        self.shared.lock().deadline = None;
        self.shared.wake.notify_all();
    }

    pub fn timeout(&self) -> Duration {
        self.shared.lock().timeout
    }

    /// Changes the timeout; a pending deadline is recomputed from now.
    pub fn set_timeout(&self, timeout: Duration) {
        let mut state = self.shared.lock();
        state.timeout = timeout;
        if state.deadline.is_some() {
            state.deadline = Some(Instant::now() + timeout);
        }
        drop(state);
        self.shared.wake.notify_all();
    }

    pub fn is_busy(&self) -> bool {
        self.shared.lock().busy > 0
    }

    pub fn shutdown(&self) {
        self.shared.lock().shutdown = true;
        self.shared.wake.notify_all();
        let handle = self
            .worker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Drop for IdleUnloader {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        state.busy = state.busy.saturating_sub(1);
        if state.busy == 0 {
            state.deadline = Some(Instant::now() + state.timeout);
        }
        drop(state);
        self.shared.wake.notify_all();
    }
}

fn run<F: Fn()>(shared: Arc<Shared>, on_idle: F) {
    let mut state = shared.lock();
    loop {
        if state.shutdown {
            return;
        }
        match state.deadline {
            None => {
                state = shared
                    .wake
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
            Some(deadline) => {
                let now = Instant::now();
                if now >= deadline {
                    state.deadline = None;
                    if state.busy == 0 {
                        on_idle();
                    }
                } else {
                    state = shared
                        .wake
                        .wait_timeout(state, deadline - now)
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn counter() -> (Arc<AtomicUsize>, impl Fn() + Send + 'static) {
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        (count, move || {
            c.fetch_add(1, Ordering::SeqCst);
        })
    }

    fn wait_for(count: &AtomicUsize, expected: usize) -> bool {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if count.load(Ordering::SeqCst) == expected {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn unloads_after_last_job_and_timeout() {
        let (count, cb) = counter();
        let unloader = IdleUnloader::spawn(Duration::from_millis(60), cb);
        let a = unloader.busy();
        let b = unloader.busy();
        drop(a);
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(count.load(Ordering::SeqCst), 0, "still busy");
        drop(b);
        assert!(wait_for(&count, 1));
    }

    #[test]
    fn zero_timeout_unloads_immediately() {
        let (count, cb) = counter();
        let unloader = IdleUnloader::spawn(Duration::ZERO, cb);
        drop(unloader.busy());
        assert!(wait_for(&count, 1));
    }

    #[test]
    fn new_work_cancels_pending_unload() {
        let (count, cb) = counter();
        let unloader = IdleUnloader::spawn(Duration::from_millis(80), cb);
        drop(unloader.busy());
        let guard = unloader.busy();
        std::thread::sleep(Duration::from_millis(160));
        assert_eq!(count.load(Ordering::SeqCst), 0);
        drop(guard);
        assert!(wait_for(&count, 1));
    }

    #[test]
    fn nothing_happens_without_work() {
        let (count, cb) = counter();
        let _unloader = IdleUnloader::spawn(Duration::ZERO, cb);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(count.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn schedule_and_cancel_after_manual_load() {
        let (count, cb) = counter();
        let unloader = IdleUnloader::spawn(Duration::from_millis(60), cb);
        unloader.schedule();
        unloader.cancel();
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(count.load(Ordering::SeqCst), 0);
        unloader.schedule();
        assert!(wait_for(&count, 1));
    }

    #[test]
    fn shorter_timeout_applies_to_pending_deadline() {
        let (count, cb) = counter();
        let unloader = IdleUnloader::spawn(Duration::from_secs(3600), cb);
        drop(unloader.busy());
        unloader.set_timeout(Duration::from_millis(20));
        assert!(wait_for(&count, 1));
    }
}
