//! Mirrors the original `PrayerPlannerTests`.

mod support;

use std::collections::BTreeMap;

use app_core::planner::{
    AlertPlan, EventKind, OBLIGATORY_PRAYERS, due_time, find_next_event, find_next_prayer,
};
use chrono::{Duration, NaiveDate, NaiveDateTime, Utc};
use prayer_engine::{DailySchedule, PrayerName, ScheduleOrigin};
use support::*;

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 19).unwrap()
}

fn at(hour: u32, minute: u32) -> NaiveDateTime {
    day().and_time(hm(hour, minute))
}

fn at_second(hour: u32, minute: u32, second: u32) -> NaiveDateTime {
    day().and_time(chrono::NaiveTime::from_hms_opt(hour, minute, second).unwrap())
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
fn next_event_is_earliest_future_prayer() {
    let next = find_next_event(
        Some(&make_schedule(day())),
        Some(&make_schedule(day() + Duration::days(1))),
        at(10, 0),
        AlertPlan::default(),
    )
    .expect("next");
    assert_eq!(next.prayer, PrayerName::Dhuhr);
    assert_eq!(next.kind, EventKind::Prayer);
    assert_eq!(next.prayer_time, at(11, 58));
}

#[test]
fn past_and_current_prayers_are_skipped() {
    // Exactly at Dhuhr time Dhuhr is no longer "future".
    let next = find_next_event(
        Some(&make_schedule(day())),
        None,
        at(11, 58),
        AlertPlan::default(),
    )
    .expect("next");
    assert_eq!(next.prayer, PrayerName::Asr);
    assert_eq!(next.prayer_time, at(13, 37));
}

#[test]
fn sunrise_is_never_scheduled() {
    let next = find_next_event(
        Some(&make_schedule(day())),
        None,
        at(6, 0),
        AlertPlan::default(),
    )
    .expect("next");
    assert_ne!(next.prayer, PrayerName::Sunrise);
    assert_eq!(next.prayer, PrayerName::Dhuhr);
    assert!(!OBLIGATORY_PRAYERS.contains(&PrayerName::Sunrise));
}

#[test]
fn after_isha_next_event_is_tomorrow_fajr() {
    let tomorrow = make_schedule(day() + Duration::days(1));
    let next = find_next_event(
        Some(&make_schedule(day())),
        Some(&tomorrow),
        at(18, 0),
        AlertPlan::default(),
    )
    .expect("next");
    assert_eq!(next.prayer, PrayerName::Fajr);
    assert_eq!(Some(next.prayer_time), tomorrow.get(PrayerName::Fajr));
    assert_eq!(next.kind, EventKind::Prayer);
}

#[test]
fn after_isha_without_tomorrow_schedule_returns_null() {
    assert!(
        find_next_event(
            Some(&make_schedule(day())),
            None,
            at(18, 0),
            AlertPlan::default()
        )
        .is_none()
    );
}

#[test]
fn reminder_comes_before_the_prayer() {
    let next = find_next_event(
        Some(&make_schedule(day())),
        None,
        at(10, 0),
        reminder_plan(10),
    )
    .expect("next");
    assert_eq!(next.kind, EventKind::Reminder);
    assert_eq!(next.prayer, PrayerName::Dhuhr);
    assert_eq!(next.prayer_time, at(11, 58));
    assert_eq!(due_time(&next, reminder_plan(10)), at(11, 48));
}

#[test]
fn reminder_that_already_passed_is_skipped_but_prayer_remains() {
    let next = find_next_event(
        Some(&make_schedule(day())),
        None,
        at(11, 52),
        reminder_plan(10),
    )
    .expect("next");
    assert_eq!(next.kind, EventKind::Prayer);
    assert_eq!(next.prayer, PrayerName::Dhuhr);
    assert_eq!(next.prayer_time, at(11, 58));
}

#[test]
fn reminder_is_disabled_when_minutes_are_zero() {
    let next = find_next_event(
        Some(&make_schedule(day())),
        None,
        at(10, 0),
        AlertPlan::default(),
    )
    .expect("next");
    assert_eq!(next.kind, EventKind::Prayer);
}

#[test]
fn after_prayer_reminder_fires_after_the_prayer_time() {
    // At 12:00 Dhuhr (11:58) has started; the 10-minute after-reminder is due at 12:08.
    let next = find_next_event(Some(&make_schedule(day())), None, at(12, 0), after_plan(10))
        .expect("next");
    assert_eq!(next.kind, EventKind::After);
    assert_eq!(next.prayer, PrayerName::Dhuhr);
    assert_eq!(next.prayer_time, at(11, 58));
    assert_eq!(due_time(&next, after_plan(10)), at(12, 8));
}

#[test]
fn after_reminder_that_already_passed_is_skipped() {
    // 12:30 is past Dhuhr's after-reminder (12:08); the next event is the Asr prayer itself.
    let next = find_next_event(
        Some(&make_schedule(day())),
        None,
        at(12, 30),
        after_plan(10),
    )
    .expect("next");
    assert_eq!(next.kind, EventKind::Prayer);
    assert_eq!(next.prayer, PrayerName::Asr);
    assert_eq!(next.prayer_time, at(13, 37));
}

#[test]
fn after_reminder_is_disabled_when_minutes_are_zero() {
    let next = find_next_event(
        Some(&make_schedule(day())),
        None,
        at(12, 5),
        AlertPlan::default(),
    )
    .expect("next");
    assert_eq!(next.kind, EventKind::Prayer);
    assert_eq!(next.prayer, PrayerName::Asr);
}

#[test]
fn reminder_wins_when_it_is_earlier_than_an_after_reminder() {
    // At 11:00 the Dhuhr reminder (11:48) is earlier than the Dhuhr after-reminder (12:08).
    let plan = AlertPlan {
        reminder_minutes: 10,
        after_minutes: 10,
        ..AlertPlan::default()
    };
    let next = find_next_event(Some(&make_schedule(day())), None, at(11, 0), plan).expect("next");
    assert_eq!(next.kind, EventKind::Reminder);
    assert_eq!(next.prayer, PrayerName::Dhuhr);
}

#[test]
fn after_reminder_wins_when_the_prayer_has_started() {
    // With both stages on, at 12:00 the Dhuhr after-reminder (12:08) beats the Asr prayer.
    let plan = AlertPlan {
        reminder_minutes: 10,
        after_minutes: 10,
        ..AlertPlan::default()
    };
    let next = find_next_event(Some(&make_schedule(day())), None, at(12, 0), plan).expect("next");
    assert_eq!(next.kind, EventKind::After);
    assert_eq!(next.prayer, PrayerName::Dhuhr);
}

#[test]
fn disabled_prayer_alert_is_skipped_but_its_reminder_stays() {
    // At 11:00 with Fajr and Dhuhr alerts off, the next prayer event is Asr...
    let plan = AlertPlan {
        prayer_alerts: [false, false, true, true, true],
        ..AlertPlan::default()
    };
    let next = find_next_event(Some(&make_schedule(day())), None, at(11, 0), plan).expect("next");
    assert_eq!(next.kind, EventKind::Prayer);
    assert_eq!(next.prayer, PrayerName::Asr);

    // ...while a reminder still fires for a disabled prayer.
    let plan = AlertPlan {
        reminder_minutes: 10,
        after_minutes: 0,
        prayer_alerts: [false; 5],
    };
    let next = find_next_event(Some(&make_schedule(day())), None, at(11, 0), plan).expect("next");
    assert_eq!(next.kind, EventKind::Reminder);
    assert_eq!(next.prayer, PrayerName::Dhuhr);
}

#[test]
fn reminder_for_tomorrow_fajr_is_considered_after_isha() {
    let next = find_next_event(
        Some(&make_schedule(day())),
        Some(&make_schedule(day() + Duration::days(1))),
        at(18, 0),
        reminder_plan(15),
    )
    .expect("next");
    assert_eq!(next.kind, EventKind::Reminder);
    assert_eq!(next.prayer, PrayerName::Fajr);
    assert_eq!(due_time(&next, reminder_plan(15)), ndt(2026, 12, 20, 5, 43));
}

#[test]
fn reminder_for_tomorrow_fajr_is_not_used_when_fajr_is_closer_than_reminder_window() {
    // 05:50 is 8 minutes before Fajr 05:58, so a 10-minute reminder would be in the past.
    let now = ndt(2026, 12, 20, 5, 50);
    let next = find_next_event(
        Some(&make_schedule(day())),
        Some(&make_schedule(day() + Duration::days(1))),
        now,
        reminder_plan(10),
    )
    .expect("next");
    assert_eq!(next.kind, EventKind::Prayer);
    assert_eq!(next.prayer, PrayerName::Fajr);
}

#[test]
fn find_next_prayer_returns_prayer_for_display() {
    let today = make_schedule(day());
    let tomorrow = make_schedule(day() + Duration::days(1));

    let before_dhuhr =
        find_next_prayer(Some(&today), Some(&tomorrow), at(9, 0)).expect("before dhuhr");
    assert_eq!(before_dhuhr.0, PrayerName::Dhuhr);
    assert_eq!(before_dhuhr.1, at(11, 58));

    let after_isha =
        find_next_prayer(Some(&today), Some(&tomorrow), at(20, 0)).expect("after isha");
    assert_eq!(after_isha.0, PrayerName::Fajr);
    assert_eq!(after_isha.1, ndt(2026, 12, 20, 5, 58));

    assert!(find_next_prayer(None, None, at(9, 0)).is_none());
}

#[test]
fn next_event_ignores_events_exactly_at_reminder_time() {
    // At exactly 11:48 the 10-minute reminder is no longer "future".
    let next = find_next_event(
        Some(&make_schedule(day())),
        None,
        at(11, 48),
        reminder_plan(10),
    )
    .expect("next");
    assert_eq!(next.kind, EventKind::Prayer);
    assert_eq!(next.prayer, PrayerName::Dhuhr);
}

#[test]
fn next_event_skips_sunrise_time_too() {
    let next = find_next_event(
        Some(&make_schedule(day())),
        None,
        at_second(8, 3, 0),
        AlertPlan::default(),
    )
    .expect("next");
    assert_eq!(next.prayer, PrayerName::Dhuhr);
}

#[test]
fn late_night_isha_after_midnight_is_still_scheduled_today() {
    // High latitude: Fajr 01:52, Isha 00:11 stored on the next calendar day by DailyPrayerService.
    let mut times = BTreeMap::new();
    times.insert(PrayerName::Fajr, day().and_time(hm(1, 52)));
    times.insert(PrayerName::Sunrise, day().and_time(hm(5, 47)));
    times.insert(PrayerName::Dhuhr, day().and_time(hm(13, 52)));
    times.insert(PrayerName::Asr, day().and_time(hm(18, 10)));
    times.insert(PrayerName::Maghrib, day().and_time(hm(21, 58)));
    times.insert(
        PrayerName::Isha,
        (day() + Duration::days(1)).and_time(hm(0, 11)),
    );
    let schedule = DailySchedule::new(
        day(),
        "Europe/Paris",
        times,
        ScheduleOrigin::OfflineCalculation,
        false,
        Utc::now(),
    );

    // At 22:30 the next prayer is Isha at 00:11 the next calendar day.
    let next = find_next_event(
        Some(&schedule),
        None,
        day().and_time(hm(22, 30)),
        AlertPlan::default(),
    )
    .expect("next");
    assert_eq!(next.prayer, PrayerName::Isha);
    assert_eq!(
        next.prayer_time,
        (day() + Duration::days(1)).and_time(hm(0, 11))
    );

    // At 00:05 the next prayer is still Isha at 00:11.
    let later = find_next_event(
        Some(&schedule),
        None,
        (day() + Duration::days(1)).and_time(hm(0, 5)),
        AlertPlan::default(),
    )
    .expect("later");
    assert_eq!(later.prayer, PrayerName::Isha);
}
