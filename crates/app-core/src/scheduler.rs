//! Keeps one pending event (the next prayer or its reminder) and recalculates after it fires.
//! A separate timer fires shortly after local midnight for the daily refresh.
//!
//! Missed events (after sleep, hibernation or a late timer) are skipped, never played late. The
//! scheduler only deals with policy and time; the real timer is supplied by the shell crate.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, Weak};

use chrono::{Duration, NaiveDateTime};
use prayer_engine::DailySchedule;

use crate::planner::{AlertPlan, EventKind, ScheduledEvent, due_time, find_next_event};

/// Local clock abstraction so the scheduler is testable without real time.
pub trait Clock: Send + Sync {
    fn local_now(&self) -> NaiveDateTime;
}

/// One-shot timer abstraction.
pub trait SchedulerTimer: Send + Sync {
    fn schedule(&self, due_local: NaiveDateTime);
    fn cancel(&self);
    fn dispose(&self);
}

/// Callback invoked by a timer when it elapses.
pub type TimerCallback = Arc<dyn Fn() + Send + Sync>;
/// Creates a one-shot timer bound to the given callback.
pub type TimerFactory = Box<dyn Fn(TimerCallback) -> Box<dyn SchedulerTimer> + Send + Sync>;
/// Listener for `EventDue`.
pub type EventHandler = Arc<dyn Fn(ScheduledEvent) + Send + Sync>;
/// Listener without arguments (`DayRollover`, `StateChanged`).
pub type SimpleHandler = Arc<dyn Fn() + Send + Sync>;

const FIRE_GRACE_SECONDS: i64 = 90;
const ADVANCE_AFTER_FIRE_MS: i64 = 500;

struct State {
    today: Option<DailySchedule>,
    tomorrow: Option<DailySchedule>,
    plan: AlertPlan,
    next_event: Option<ScheduledEvent>,
    fired: HashSet<String>,
    disposed: bool,
}

struct Inner {
    clock: Arc<dyn Clock>,
    state: Mutex<State>,
    event_timer: Mutex<Option<Box<dyn SchedulerTimer>>>,
    midnight_timer: Mutex<Option<Box<dyn SchedulerTimer>>>,
    event_due: Mutex<Vec<EventHandler>>,
    day_rollover: Mutex<Vec<SimpleHandler>>,
    state_changed: Mutex<Vec<SimpleHandler>>,
}

/// Scheduler policy with injectable clock and timers.
pub struct PrayerScheduler {
    inner: Arc<Inner>,
}

impl PrayerScheduler {
    pub fn new(clock: Arc<dyn Clock>, timer_factory: TimerFactory) -> Self {
        let inner = Arc::new(Inner {
            clock,
            state: Mutex::new(State {
                today: None,
                tomorrow: None,
                plan: AlertPlan::default(),
                next_event: None,
                fired: HashSet::new(),
                disposed: false,
            }),
            event_timer: Mutex::new(None),
            midnight_timer: Mutex::new(None),
            event_due: Mutex::new(Vec::new()),
            day_rollover: Mutex::new(Vec::new()),
            state_changed: Mutex::new(Vec::new()),
        });

        let event_timer = {
            let weak: Weak<Inner> = Arc::downgrade(&inner);
            let callback: TimerCallback = Arc::new(move || {
                if let Some(inner) = weak.upgrade() {
                    on_event_timer_elapsed(&inner);
                }
            });
            timer_factory(callback)
        };
        *inner.event_timer.lock().expect("event timer slot") = Some(event_timer);

        let midnight_timer = {
            let weak: Weak<Inner> = Arc::downgrade(&inner);
            let callback: TimerCallback = Arc::new(move || {
                if let Some(inner) = weak.upgrade() {
                    on_midnight_timer_elapsed(&inner);
                }
            });
            timer_factory(callback)
        };
        *inner.midnight_timer.lock().expect("midnight timer slot") = Some(midnight_timer);

        Self { inner }
    }

    /// Raised when a prayer or reminder is due.
    pub fn on_event_due(&self, handler: EventHandler) {
        self.inner
            .event_due
            .lock()
            .expect("event handlers")
            .push(handler);
    }

    /// Raised shortly after local midnight.
    pub fn on_day_rollover(&self, handler: SimpleHandler) {
        self.inner
            .day_rollover
            .lock()
            .expect("rollover handlers")
            .push(handler);
    }

    /// Raised when the pending event changed.
    pub fn on_state_changed(&self, handler: SimpleHandler) {
        self.inner
            .state_changed
            .lock()
            .expect("state handlers")
            .push(handler);
    }

    pub fn next_event(&self) -> Option<ScheduledEvent> {
        self.inner.state.lock().expect("scheduler state").next_event
    }

    /// Arms the midnight timer. Called once after subscribing to events.
    pub fn start(&self) {
        let mut state = self.inner.state.lock().expect("scheduler state");
        if state.disposed {
            return;
        }
        arm_midnight(&self.inner, &state);
        let _ = &mut state;
    }

    /// Replaces today's and tomorrow's schedules and recomputes the single pending event.
    pub fn set_schedules(
        &self,
        today: Option<DailySchedule>,
        tomorrow: Option<DailySchedule>,
        plan: AlertPlan,
    ) {
        {
            let mut state = self.inner.state.lock().expect("scheduler state");
            if state.disposed {
                return;
            }
            state.today = today;
            state.tomorrow = tomorrow;
            state.plan = plan;
            state.next_event = find_next_event(
                state.today.as_ref(),
                state.tomorrow.as_ref(),
                self.inner.clock.local_now(),
                state.plan,
            );
            arm_event(&self.inner, &state);
            arm_midnight(&self.inner, &state);
        }
        notify_simple(&self.inner.state_changed);
    }

    /// Recomputes from the current clock. Used after resume from sleep, clock changes and timezone
    /// changes. Events that passed while the computer was asleep are skipped.
    pub fn recalculate(&self) {
        {
            let mut state = self.inner.state.lock().expect("scheduler state");
            if state.disposed {
                return;
            }
            state.next_event = find_next_event(
                state.today.as_ref(),
                state.tomorrow.as_ref(),
                self.inner.clock.local_now(),
                state.plan,
            );
            arm_event(&self.inner, &state);
            arm_midnight(&self.inner, &state);
        }
        notify_simple(&self.inner.state_changed);
    }

    /// Cancels and releases both timers. Late callbacks are ignored.
    pub fn dispose(&self) {
        {
            let mut state = self.inner.state.lock().expect("scheduler state");
            if state.disposed {
                return;
            }
            state.disposed = true;
        }
        if let Some(timer) = self
            .inner
            .event_timer
            .lock()
            .expect("event timer slot")
            .take()
        {
            timer.dispose();
        }
        if let Some(timer) = self
            .inner
            .midnight_timer
            .lock()
            .expect("midnight timer slot")
            .take()
        {
            timer.dispose();
        }
    }
}

impl Drop for PrayerScheduler {
    fn drop(&mut self) {
        // Only dispose timers when this handle is the last owner of the shared state.
        if Arc::strong_count(&self.inner) == 1 {
            self.dispose();
        }
    }
}

fn grace() -> Duration {
    Duration::seconds(FIRE_GRACE_SECONDS)
}

fn on_event_timer_elapsed(inner: &Arc<Inner>) {
    let mut to_fire: Option<ScheduledEvent> = None;
    {
        let mut state = inner.state.lock().expect("scheduler state");
        if state.disposed {
            return;
        }
        let now = inner.clock.local_now();
        if let Some(next) = state.next_event {
            let due = due_time(&next, state.plan);
            if now >= due && now <= due + grace() {
                let key = build_key(&next);
                if state.fired.insert(key) {
                    to_fire = Some(next);
                }
                state.next_event = find_next_event(
                    state.today.as_ref(),
                    state.tomorrow.as_ref(),
                    now + Duration::milliseconds(ADVANCE_AFTER_FIRE_MS),
                    state.plan,
                );
            } else if now > due + grace() {
                // Missed while asleep or blocked: skip it, do not play it late.
                state.next_event = find_next_event(
                    state.today.as_ref(),
                    state.tomorrow.as_ref(),
                    now,
                    state.plan,
                );
            }
            arm_event(inner, &state);
        }
    }

    if let Some(event) = to_fire {
        let handlers: Vec<EventHandler> = inner.event_due.lock().expect("event handlers").clone();
        for handler in handlers {
            handler(event);
        }
        notify_simple(&inner.state_changed);
    }
}

fn on_midnight_timer_elapsed(inner: &Arc<Inner>) {
    {
        let state = inner.state.lock().expect("scheduler state");
        if state.disposed {
            return;
        }
        arm_midnight(inner, &state);
    }
    notify_simple(&inner.day_rollover);
}

fn arm_event(inner: &Inner, state: &State) {
    let slot = inner.event_timer.lock().expect("event timer slot");
    let Some(timer) = slot.as_ref() else {
        return;
    };
    if let Some(next) = state.next_event {
        timer.schedule(due_time(&next, state.plan));
    } else {
        timer.cancel();
    }
}

fn arm_midnight(inner: &Inner, _state: &State) {
    let slot = inner.midnight_timer.lock().expect("midnight timer slot");
    let Some(timer) = slot.as_ref() else {
        return;
    };
    let now = inner.clock.local_now();
    let next_midnight = (now + Duration::days(1))
        .date()
        .and_time(chrono::NaiveTime::MIN)
        + Duration::minutes(1);
    timer.schedule(next_midnight);
}

fn notify_simple(handlers: &Mutex<Vec<SimpleHandler>>) {
    let snapshot: Vec<SimpleHandler> = handlers.lock().expect("handlers").clone();
    for handler in snapshot {
        handler();
    }
}

fn build_key(event: &ScheduledEvent) -> String {
    let stage = match event.kind {
        EventKind::Prayer => "prayer",
        EventKind::Reminder => "reminder",
        EventKind::After => "after",
    };
    format!(
        "{}|{}|{}",
        event.prayer.as_str(),
        event.prayer_time.format("%Y-%m-%d %H:%M"),
        stage
    )
}
