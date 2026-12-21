//! Shell timer implementation used by the scheduler: one-shot timers driven by a thread.
//!
//! The scheduler only needs `schedule`/`cancel`/`dispose`; sleeping on a thread keeps the UI
//! thread free. A cancelled timer never fires.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use chrono::NaiveDateTime;

use app_core::scheduler::{SchedulerTimer, TimerCallback};

/// A one-shot timer created for a scheduler callback.
pub struct ThreadTimer {
    cancel: Arc<AtomicBool>,
    /// Incremented by every `schedule`; a sleeping thread only fires when its own generation is
    /// still current, so rescheduling never leaves a stale wake-up behind.
    generation: Arc<AtomicU64>,
    callback: TimerCallback,
}

impl ThreadTimer {
    fn new(callback: TimerCallback) -> Self {
        Self {
            cancel: Arc::new(AtomicBool::new(false)),
            generation: Arc::new(AtomicU64::new(0)),
            callback,
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

impl SchedulerTimer for ThreadTimer {
    fn schedule(&self, due: NaiveDateTime) {
        if self.cancelled() {
            return;
        }
        let cancel = self.cancel.clone();
        let generation = self.generation.clone();
        let current = generation.fetch_add(1, Ordering::SeqCst) + 1;
        let callback = self.callback.clone();
        thread::spawn(move || {
            let now = chrono::Local::now().naive_local();
            let diff = due - now;
            let seconds = diff.num_seconds();
            if seconds > 0 {
                thread::sleep(Duration::from_secs(seconds as u64));
            }
            if !cancel.load(Ordering::SeqCst) && generation.load(Ordering::SeqCst) == current {
                callback();
            }
        });
    }

    fn cancel(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    fn dispose(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}

/// Creates a [`ThreadTimer`] for the given callback.
pub fn create_timer(callback: TimerCallback) -> ThreadTimer {
    ThreadTimer::new(callback)
}
