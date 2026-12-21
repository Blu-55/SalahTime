//! Mirrors the original `PrayerSchedulerTests` with a fake clock and fake timers.

mod support;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use app_core::planner::{AlertPlan, EventKind, ScheduledEvent};
use app_core::scheduler::{Clock, PrayerScheduler, SchedulerTimer, SimpleHandler, TimerCallback};
use chrono::{Duration, NaiveDate, NaiveDateTime};
use prayer_engine::{DailySchedule, PrayerName};
use support::*;

struct FakeClock {
    now: Mutex<NaiveDateTime>,
}

impl FakeClock {
    fn get(&self) -> NaiveDateTime {
        *self.now.lock().unwrap()
    }

    fn set(&self, value: NaiveDateTime) {
        *self.now.lock().unwrap() = value;
    }
}

impl Clock for FakeClock {
    fn local_now(&self) -> NaiveDateTime {
        self.get()
    }
}

#[derive(Default)]
struct FakeTimerState {
    due: Mutex<Option<NaiveDateTime>>,
    disposed: AtomicBool,
    callback: Mutex<Option<TimerCallback>>,
}

impl FakeTimerState {
    fn due(&self) -> Option<NaiveDateTime> {
        *self.due.lock().unwrap()
    }

    fn fire(&self) {
        let callback = self.callback.lock().unwrap().clone();
        if let Some(callback) = callback {
            callback();
        }
    }

    fn disposed(&self) -> bool {
        self.disposed.load(Ordering::SeqCst)
    }
}

struct SharedTimer(Arc<FakeTimerState>);

impl SchedulerTimer for SharedTimer {
    fn schedule(&self, due_local: NaiveDateTime) {
        *self.0.due.lock().unwrap() = Some(due_local);
    }

    fn cancel(&self) {
        *self.0.due.lock().unwrap() = None;
    }

    fn dispose(&self) {
        self.0.disposed.store(true, Ordering::SeqCst);
        *self.0.callback.lock().unwrap() = None;
    }
}

struct Harness {
    clock: Arc<FakeClock>,
    event_timer: Arc<FakeTimerState>,
    midnight_timer: Arc<FakeTimerState>,
    scheduler: PrayerScheduler,
    fired: Arc<Mutex<Vec<ScheduledEvent>>>,
    day_rollovers: Arc<Mutex<u32>>,
    state_changes: Arc<Mutex<u32>>,
}

impl Harness {
    fn new(start: NaiveDateTime) -> Self {
        let clock = Arc::new(FakeClock {
            now: Mutex::new(start),
        });
        let timers: Arc<Mutex<Vec<Arc<FakeTimerState>>>> = Arc::new(Mutex::new(Vec::new()));
        let timers_for_factory = timers.clone();
        let factory = Box::new(move |callback: TimerCallback| -> Box<dyn SchedulerTimer> {
            let state = Arc::new(FakeTimerState::default());
            *state.callback.lock().unwrap() = Some(callback);
            timers_for_factory.lock().unwrap().push(state.clone());
            Box::new(SharedTimer(state))
        });
        let scheduler = PrayerScheduler::new(clock.clone(), factory);
        let event_timer = timers.lock().unwrap()[0].clone();
        let midnight_timer = timers.lock().unwrap()[1].clone();

        let fired = Arc::new(Mutex::new(Vec::new()));
        let fired_for_handler = fired.clone();
        scheduler.on_event_due(Arc::new(move |event| {
            fired_for_handler.lock().unwrap().push(event)
        }));

        let day_rollovers = Arc::new(Mutex::new(0));
        let rollovers_for_handler = day_rollovers.clone();
        let rollover: SimpleHandler = Arc::new(move || *rollovers_for_handler.lock().unwrap() += 1);
        scheduler.on_day_rollover(rollover);

        let state_changes = Arc::new(Mutex::new(0));
        let changes_for_handler = state_changes.clone();
        let changed: SimpleHandler = Arc::new(move || *changes_for_handler.lock().unwrap() += 1);
        scheduler.on_state_changed(changed);

        scheduler.start();

        Self {
            clock,
            event_timer,
            midnight_timer,
            scheduler,
            fired,
            day_rollovers,
            state_changes,
        }
    }

    fn fired(&self) -> Vec<ScheduledEvent> {
        self.fired.lock().unwrap().clone()
    }

    fn next_event(&self) -> Option<ScheduledEvent> {
        self.scheduler.next_event()
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.scheduler.dispose();
    }
}

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 19).unwrap()
}

fn at(date: NaiveDate, hour: u32, minute: u32) -> NaiveDateTime {
    date.and_time(hm(hour, minute))
}

fn at_second(date: NaiveDate, hour: u32, minute: u32, second: u32) -> NaiveDateTime {
    date.and_time(chrono::NaiveTime::from_hms_opt(hour, minute, second).unwrap())
}

fn schedule(date: NaiveDate) -> DailySchedule {
    make_schedule(date)
}

fn reminder_plan(minutes: i32) -> AlertPlan {
    AlertPlan {
        reminder_minutes: minutes,
        ..AlertPlan::default()
    }
}

fn after_plan(minutes: i32) -> AlertPlan {
    AlertPlan {
        after_minutes: minutes,
        ..AlertPlan::default()
    }
}

#[test]
fn set_schedules_arms_single_timer_for_next_prayer() {
    let h = Harness::new(at(day(), 10, 0));
    h.scheduler.set_schedules(
        Some(schedule(day())),
        Some(schedule(day() + Duration::days(1))),
        AlertPlan::default(),
    );

    assert_eq!(h.next_event().unwrap().prayer, PrayerName::Dhuhr);
    assert_eq!(h.event_timer.due(), Some(at(day(), 11, 58)));
    // Midnight timer fires shortly after local midnight.
    assert_eq!(
        h.midnight_timer.due(),
        Some(at(day() + Duration::days(1), 0, 1))
    );
}

#[test]
fn prayer_due_fires_once_and_advances_to_next_prayer() {
    let h = Harness::new(at(day(), 11, 0));
    h.scheduler.set_schedules(
        Some(schedule(day())),
        Some(schedule(day() + Duration::days(1))),
        AlertPlan::default(),
    );

    h.clock.set(at(day(), 11, 58));
    h.event_timer.fire();

    let fired = h.fired();
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].prayer, PrayerName::Dhuhr);
    assert_eq!(fired[0].kind, EventKind::Prayer);
    assert_eq!(h.next_event().unwrap().prayer, PrayerName::Asr);
    assert_eq!(h.event_timer.due(), Some(at(day(), 13, 37)));

    // A duplicate timer callback at the same time does not notify again.
    h.event_timer.fire();
    assert_eq!(h.fired().len(), 1);
    assert_eq!(h.next_event().unwrap().prayer, PrayerName::Asr);
}

#[test]
fn all_five_prayers_fire_in_order_without_duplicates() {
    let h = Harness::new(at(day(), 0, 1));
    h.scheduler.set_schedules(
        Some(schedule(day())),
        Some(schedule(day() + Duration::days(1))),
        AlertPlan::default(),
    );

    let expected = [
        PrayerName::Fajr,
        PrayerName::Dhuhr,
        PrayerName::Asr,
        PrayerName::Maghrib,
        PrayerName::Isha,
    ];
    for _ in expected {
        let due = h.event_timer.due().expect("timer armed");
        h.clock.set(due + Duration::milliseconds(200));
        h.event_timer.fire();
    }

    let fired = h.fired();
    let prayers: Vec<_> = fired.iter().map(|e| e.prayer).collect();
    assert_eq!(prayers, expected);
    assert!(fired.iter().all(|e| e.kind == EventKind::Prayer));

    // After Isha the next event is tomorrow's Fajr.
    assert_eq!(h.next_event().unwrap().prayer, PrayerName::Fajr);
    assert_eq!(
        h.event_timer.due(),
        Some(at(day() + Duration::days(1), 5, 58))
    );
}

#[test]
fn timer_slightly_early_rearms_without_firing() {
    let h = Harness::new(at(day(), 10, 0));
    h.scheduler
        .set_schedules(Some(schedule(day())), None, AlertPlan::default());

    h.clock.set(at_second(day(), 11, 57, 59));
    h.event_timer.fire();

    assert!(h.fired().is_empty());
    assert_eq!(h.next_event().unwrap().prayer, PrayerName::Dhuhr);
    assert_eq!(h.event_timer.due(), Some(at(day(), 11, 58)));
}

#[test]
fn missed_prayer_during_sleep_is_skipped_not_played_late() {
    let h = Harness::new(at(day(), 11, 0));
    h.scheduler.set_schedules(
        Some(schedule(day())),
        Some(schedule(day() + Duration::days(1))),
        AlertPlan::default(),
    );

    // The computer slept from 11:00 to 15:00. The old timer callback runs after resume.
    h.clock.set(at(day(), 15, 0));
    h.event_timer.fire();

    assert!(h.fired().is_empty());
    assert_eq!(h.next_event().unwrap().prayer, PrayerName::Maghrib);
    assert_eq!(h.event_timer.due(), Some(at(day(), 15, 53)));

    // The next real prayer still fires normally.
    h.clock.set(at(day(), 15, 53));
    h.event_timer.fire();
    let fired = h.fired();
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].prayer, PrayerName::Maghrib);
}

#[test]
fn recalculate_after_resume_skips_all_past_prayers() {
    let h = Harness::new(at(day(), 11, 0));
    h.scheduler.set_schedules(
        Some(schedule(day())),
        Some(schedule(day() + Duration::days(1))),
        AlertPlan::default(),
    );

    h.clock.set(at(day(), 16, 30)); // woke up after Asr and Maghrib
    h.scheduler.recalculate();

    assert!(h.fired().is_empty());
    assert_eq!(h.next_event().unwrap().prayer, PrayerName::Isha);
    assert_eq!(h.event_timer.due(), Some(at(day(), 17, 50)));
}

#[test]
fn slight_lateness_within_grace_period_still_fires() {
    let h = Harness::new(at(day(), 11, 0));
    h.scheduler
        .set_schedules(Some(schedule(day())), None, AlertPlan::default());

    h.clock.set(at_second(day(), 11, 58, 30)); // timer woke 30 seconds late
    h.event_timer.fire();

    let fired = h.fired();
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].prayer, PrayerName::Dhuhr);
}

#[test]
fn lateness_beyond_grace_period_is_skipped() {
    let h = Harness::new(at(day(), 11, 0));
    h.scheduler
        .set_schedules(Some(schedule(day())), None, AlertPlan::default());

    h.clock
        .set(at_second(day(), 11, 58, 0) + Duration::seconds(90)); // exactly at the grace boundary
    h.event_timer.fire();
    assert_eq!(
        h.fired().len(),
        1,
        "boundary is inclusive like the original"
    );

    let h2 = Harness::new(at(day(), 11, 0));
    h2.scheduler
        .set_schedules(Some(schedule(day())), None, AlertPlan::default());
    h2.clock
        .set(at_second(day(), 11, 58, 0) + Duration::seconds(91));
    h2.event_timer.fire();
    assert!(h2.fired().is_empty());
    assert_eq!(h2.next_event().unwrap().prayer, PrayerName::Asr);
}

#[test]
fn reminder_fires_before_prayer_then_prayer_fires() {
    let h = Harness::new(at(day(), 11, 30));
    h.scheduler
        .set_schedules(Some(schedule(day())), None, reminder_plan(10));

    assert!(h.next_event().unwrap().kind == EventKind::Reminder);
    assert_eq!(h.event_timer.due(), Some(at(day(), 11, 48)));

    h.clock.set(at(day(), 11, 48));
    h.event_timer.fire();
    let fired = h.fired();
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].kind, EventKind::Reminder);
    assert_eq!(fired[0].prayer, PrayerName::Dhuhr);
    assert_eq!(fired[0].prayer_time, at(day(), 11, 58));

    let next = h.next_event().unwrap();
    assert_eq!(next.kind, EventKind::Prayer);
    assert_eq!(next.prayer, PrayerName::Dhuhr);
    assert_eq!(h.event_timer.due(), Some(at(day(), 11, 58)));

    h.clock.set(at(day(), 11, 58));
    h.event_timer.fire();
    let fired = h.fired();
    assert_eq!(fired.len(), 2);
    assert_eq!(fired[1].kind, EventKind::Prayer);
    assert_eq!(fired[1].prayer, PrayerName::Dhuhr);
}

#[test]
fn after_prayer_reminder_fires_after_the_prayer_event() {
    let h = Harness::new(at(day(), 11, 30));
    h.scheduler
        .set_schedules(Some(schedule(day())), None, after_plan(10));

    // The prayer itself is the next event.
    assert_eq!(h.next_event().unwrap().kind, EventKind::Prayer);
    h.clock.set(at(day(), 11, 58));
    h.event_timer.fire();
    let fired = h.fired();
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].kind, EventKind::Prayer);

    // Then the after-prayer reminder at Dhuhr + 10 minutes.
    assert_eq!(h.next_event().unwrap().kind, EventKind::After);
    assert_eq!(h.next_event().unwrap().prayer, PrayerName::Dhuhr);
    assert_eq!(h.event_timer.due(), Some(at(day(), 12, 8)));
    h.clock.set(at(day(), 12, 8));
    h.event_timer.fire();
    let fired = h.fired();
    assert_eq!(fired.len(), 2);
    assert_eq!(fired[1].kind, EventKind::After);
    assert_eq!(fired[1].prayer, PrayerName::Dhuhr);
    assert_eq!(fired[1].prayer_time, at(day(), 11, 58));

    // Afterwards the scheduler continues with the next prayer.
    let next = h.next_event().unwrap();
    assert_eq!(next.kind, EventKind::Prayer);
    assert_eq!(next.prayer, PrayerName::Asr);
}

#[test]
fn prayer_still_fires_if_reminder_was_missed() {
    let h = Harness::new(at(day(), 11, 30));
    h.scheduler
        .set_schedules(Some(schedule(day())), None, reminder_plan(10));

    // Sleep through the 11:48 reminder, wake at 11:55.
    h.clock.set(at(day(), 11, 55));
    h.event_timer.fire();

    assert!(h.fired().is_empty());
    assert_eq!(h.next_event().unwrap().kind, EventKind::Prayer);
    assert_eq!(h.event_timer.due(), Some(at(day(), 11, 58)));
}

#[test]
fn midnight_timer_raises_day_rollover_and_rearms_for_next_day() {
    let h = Harness::new(at(day(), 23, 30));
    h.scheduler
        .set_schedules(Some(schedule(day())), None, AlertPlan::default());

    assert_eq!(
        h.midnight_timer.due(),
        Some(at(day() + Duration::days(1), 0, 1))
    );

    h.clock.set(at(day() + Duration::days(1), 0, 1));
    h.midnight_timer.fire();

    assert_eq!(*h.day_rollovers.lock().unwrap(), 1);
    assert_eq!(
        h.midnight_timer.due(),
        Some(at(day() + Duration::days(2), 0, 1))
    );
}

#[test]
fn clock_change_recalculate_moves_timer_to_correct_time() {
    let h = Harness::new(at(day(), 9, 0));
    h.scheduler
        .set_schedules(Some(schedule(day())), None, AlertPlan::default());
    assert_eq!(h.event_timer.due(), Some(at(day(), 11, 58)));

    // The user moves the system clock forward by two hours.
    h.clock.set(at(day(), 11, 30));
    h.scheduler.recalculate();

    assert_eq!(h.next_event().unwrap().prayer, PrayerName::Dhuhr);
    assert_eq!(h.event_timer.due(), Some(at(day(), 11, 58)));
    assert!(h.fired().is_empty());
}

#[test]
fn null_schedules_cancel_pending_event() {
    let h = Harness::new(at(day(), 9, 0));
    h.scheduler
        .set_schedules(Some(schedule(day())), None, AlertPlan::default());
    assert!(h.event_timer.due().is_some());

    h.scheduler.set_schedules(None, None, AlertPlan::default());

    assert!(h.next_event().is_none());
    assert!(h.event_timer.due().is_none());
}

#[test]
fn duplicate_firing_attempt_after_new_schedules_for_same_day_does_not_repeat() {
    let h = Harness::new(at(day(), 11, 0));
    h.scheduler
        .set_schedules(Some(schedule(day())), None, AlertPlan::default());
    h.clock.set(at(day(), 11, 58));
    h.event_timer.fire();
    assert_eq!(h.fired().len(), 1);

    // A refresh replaces the schedules with the same day a few minutes later. Dhuhr is past now, so it does not fire again.
    h.clock.set(at(day(), 12, 5));
    h.scheduler
        .set_schedules(Some(schedule(day())), None, AlertPlan::default());
    h.event_timer.fire();
    assert_eq!(h.fired().len(), 1);
    assert_eq!(h.next_event().unwrap().prayer, PrayerName::Asr);
}

#[test]
fn fine_with_tomorrow_fajr_fires_after_isha() {
    let h = Harness::new(at(day(), 21, 0));
    h.scheduler.set_schedules(
        Some(schedule(day())),
        Some(schedule(day() + Duration::days(1))),
        AlertPlan::default(),
    );

    assert_eq!(h.next_event().unwrap().prayer, PrayerName::Fajr);
    assert_eq!(
        h.event_timer.due(),
        Some(at(day() + Duration::days(1), 5, 58))
    );

    h.clock.set(at(day() + Duration::days(1), 5, 58));
    h.event_timer.fire();

    let fired = h.fired();
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].prayer, PrayerName::Fajr);
    assert_eq!(fired[0].prayer_time, at(day() + Duration::days(1), 5, 58));
}

#[test]
fn state_changed_is_raised_when_event_fires() {
    let h = Harness::new(at(day(), 11, 0));
    h.scheduler
        .set_schedules(Some(schedule(day())), None, AlertPlan::default());
    let before = *h.state_changes.lock().unwrap();
    h.clock.set(at(day(), 11, 58));
    h.event_timer.fire();
    assert_eq!(*h.state_changes.lock().unwrap(), before + 1);
}

#[test]
fn dispose_cancels_timers_and_ignores_late_callbacks() {
    let h = Harness::new(at(day(), 11, 0));
    h.scheduler
        .set_schedules(Some(schedule(day())), None, AlertPlan::default());
    let event_timer = h.event_timer.clone();
    let midnight_timer = h.midnight_timer.clone();
    h.scheduler.dispose();

    assert!(event_timer.disposed());
    assert!(midnight_timer.disposed());
    h.clock.set(at(day(), 11, 58));
    event_timer.fire();
    assert!(h.fired().is_empty());
}
