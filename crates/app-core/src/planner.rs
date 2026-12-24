//! Pure scheduling logic: next prayer, pre-prayer reminder and after-prayer reminder. No timers,
//! no UI.

use chrono::{Duration, NaiveDateTime};
use prayer_engine::{DailySchedule, PrayerName};

/// Which alert of one prayer an event represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    /// Fires exactly at the prayer time.
    Prayer,
    /// Fires `AlertPlan::reminder_minutes` before the prayer time.
    Reminder,
    /// Fires `AlertPlan::after_minutes` after the prayer time has started.
    After,
}

/// One pending scheduled event: a prayer alert, a pre-prayer reminder or an after-prayer reminder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScheduledEvent {
    pub prayer: PrayerName,
    pub prayer_time: NaiveDateTime,
    pub kind: EventKind,
}

/// Which alert stages are armed, in minutes relative to each prayer time. A value of 0 disables
/// that stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlertPlan {
    /// Minutes before each prayer at which the pre-prayer reminder fires (0 = off).
    pub reminder_minutes: i32,
    /// Minutes after each prayer at which the after-prayer reminder fires (0 = off).
    pub after_minutes: i32,
    /// Which prayers arm their prayer-time alert, in [`OBLIGATORY_PRAYERS`] order. A disabled
    /// prayer schedules no prayer event (reminders stay independent).
    pub prayer_alerts: [bool; 5],
}

impl Default for AlertPlan {
    fn default() -> Self {
        Self {
            reminder_minutes: 0,
            after_minutes: 0,
            prayer_alerts: [true; 5],
        }
    }
}

/// The five obligatory prayers in scheduling order. Sunrise is never scheduled.
pub const OBLIGATORY_PRAYERS: [PrayerName; 5] = PrayerName::OBLIGATORY;

/// Local time at which `event` becomes due under `plan`.
pub fn due_time(event: &ScheduledEvent, plan: AlertPlan) -> NaiveDateTime {
    match event.kind {
        EventKind::Prayer => event.prayer_time,
        EventKind::Reminder => {
            event.prayer_time - Duration::minutes(i64::from(plan.reminder_minutes.max(0)))
        }
        EventKind::After => {
            event.prayer_time + Duration::minutes(i64::from(plan.after_minutes.max(0)))
        }
    }
}

/// Returns the earliest future event (prayer, pre-prayer reminder or after-prayer reminder)
/// strictly after `now`. Past events are never returned. After today's Isha, tomorrow's Fajr is
/// used when available.
pub fn find_next_event(
    today: Option<&DailySchedule>,
    tomorrow: Option<&DailySchedule>,
    now: NaiveDateTime,
    plan: AlertPlan,
) -> Option<ScheduledEvent> {
    let reminder_minutes = plan.reminder_minutes.max(0);
    let after_minutes = plan.after_minutes.max(0);
    let mut best: Option<ScheduledEvent> = None;
    let mut best_due: Option<NaiveDateTime> = None;

    let mut consider = |prayer: PrayerName, prayer_time: NaiveDateTime| {
        let earlier = |due: NaiveDateTime, best_due: Option<NaiveDateTime>| match best_due {
            None => true,
            Some(current) => due < current,
        };
        let alert_on = OBLIGATORY_PRAYERS
            .iter()
            .position(|candidate| *candidate == prayer)
            .is_some_and(|index| plan.prayer_alerts[index]);

        if alert_on && prayer_time > now && earlier(prayer_time, best_due) {
            best_due = Some(prayer_time);
            best = Some(ScheduledEvent {
                prayer,
                prayer_time,
                kind: EventKind::Prayer,
            });
        }

        if reminder_minutes > 0 {
            let reminder_due = prayer_time - Duration::minutes(i64::from(reminder_minutes));
            if reminder_due > now && earlier(reminder_due, best_due) {
                best_due = Some(reminder_due);
                best = Some(ScheduledEvent {
                    prayer,
                    prayer_time,
                    kind: EventKind::Reminder,
                });
            }
        }

        if after_minutes > 0 {
            let after_due = prayer_time + Duration::minutes(i64::from(after_minutes));
            if after_due > now && earlier(after_due, best_due) {
                best_due = Some(after_due);
                best = Some(ScheduledEvent {
                    prayer,
                    prayer_time,
                    kind: EventKind::After,
                });
            }
        }
    };

    if let Some(today) = today {
        for prayer in OBLIGATORY_PRAYERS {
            if let Some(time) = today.get(prayer) {
                consider(prayer, time);
            }
        }
    }
    if let Some(tomorrow) = tomorrow
        && let Some(fajr) = tomorrow.get(PrayerName::Fajr)
    {
        consider(PrayerName::Fajr, fajr);
    }

    best
}

/// Returns the next obligatory prayer strictly after `now` (for the display and tooltip).
pub fn find_next_prayer(
    today: Option<&DailySchedule>,
    tomorrow: Option<&DailySchedule>,
    now: NaiveDateTime,
) -> Option<(PrayerName, NaiveDateTime)> {
    if let Some(today) = today {
        for prayer in OBLIGATORY_PRAYERS {
            if let Some(time) = today.get(prayer)
                && time > now
            {
                return Some((prayer, time));
            }
        }
    }
    if let Some(tomorrow) = tomorrow
        && let Some(fajr) = tomorrow.get(PrayerName::Fajr)
        && fajr > now
    {
        return Some((PrayerName::Fajr, fajr));
    }
    None
}
