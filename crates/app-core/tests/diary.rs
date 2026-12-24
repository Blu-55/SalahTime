//! Private prayer diary: per-day records, past-day editing and gentle streak statistics.

mod support;

use app_core::diary::Diary;
use chrono::{Duration, NaiveDate};
use prayer_engine::PrayerName;
use support::*;

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).unwrap()
}

fn record(diary: &mut Diary, today: NaiveDate, day: NaiveDate, prayers: &[PrayerName]) {
    for prayer in prayers {
        assert!(diary.set(today, day, *prayer, true, "Asia/Amman"));
    }
}

#[test]
fn checked_prayers_survive_a_restart() {
    let dir = TempDir::new();
    let path = Diary::path(&dir.0);
    let today = date(2026, 1, 15);
    let mut diary = Diary::load(&path, today);
    assert!(diary.set(today, today, PrayerName::Fajr, true, "Asia/Amman"));
    assert!(diary.set(today, today, PrayerName::Isha, true, "Asia/Amman"));
    diary.save(&path).unwrap();

    let reloaded = Diary::load(&path, today);
    assert_eq!(reloaded.count(today), 2);
    assert_eq!(
        reloaded.prayed(today),
        vec![PrayerName::Fajr, PrayerName::Isha]
    );

    // Unchecking the last prayer removes the day again (blank is not "zero prayed").
    let mut diary = reloaded;
    assert!(diary.set(today, today, PrayerName::Fajr, false, "Asia/Amman"));
    assert!(diary.set(today, today, PrayerName::Isha, false, "Asia/Amman"));
    assert!(diary.day(today).is_none());
}

#[test]
fn future_days_cannot_be_filled_and_sunrise_is_ignored() {
    let today = date(2026, 1, 15);
    let mut diary = Diary::new(today);
    assert!(!diary.set(
        today,
        today + Duration::days(1),
        PrayerName::Fajr,
        true,
        "UTC"
    ));
    assert!(!diary.set(today, today, PrayerName::Sunrise, true, "UTC"));
    assert_eq!(diary.count(today + Duration::days(1)), 0);

    // Previous days stay editable.
    let yesterday = today - Duration::days(1);
    assert!(diary.set(today, yesterday, PrayerName::Dhuhr, true, "UTC"));
    assert_eq!(diary.count(yesterday), 1);
}

#[test]
fn partial_days_report_count_and_names() {
    let today = date(2026, 1, 15);
    let mut diary = Diary::new(today);
    record(
        &mut diary,
        today,
        today,
        &[PrayerName::Fajr, PrayerName::Dhuhr, PrayerName::Isha],
    );
    assert_eq!(diary.count(today), 3);
    assert_eq!(
        diary.prayed(today),
        vec![PrayerName::Fajr, PrayerName::Dhuhr, PrayerName::Isha]
    );
    assert!(!diary.is_complete(today));

    for prayer in PrayerName::OBLIGATORY {
        assert!(diary.set(today, today, prayer, true, "UTC"));
    }
    assert!(diary.is_complete(today));
}

#[test]
fn streaks_count_complete_days_and_keep_an_unfinished_today() {
    let today = date(2026, 1, 15);
    let mut diary = Diary::new(date(2026, 1, 1));
    for offset in 1..=3 {
        record(
            &mut diary,
            today,
            today - Duration::days(offset),
            &PrayerName::OBLIGATORY,
        );
    }
    // Today is still in progress: the streak from the previous days stays visible.
    assert_eq!(diary.streaks(today), (3, 3));

    // A partial day does not extend the streak.
    record(
        &mut diary,
        today,
        today - Duration::days(4),
        &[PrayerName::Fajr],
    );
    assert_eq!(diary.streaks(today), (3, 3));

    // Completing today adds it immediately.
    record(&mut diary, today, today, &PrayerName::OBLIGATORY);
    assert_eq!(diary.streaks(today), (4, 4));

    // Days 5-8 behind the partial day form their own run of four.
    for offset in 5..=8 {
        record(
            &mut diary,
            today,
            today - Duration::days(offset),
            &PrayerName::OBLIGATORY,
        );
    }
    assert_eq!(diary.streaks(today).1, 4);
    // Correcting the old partial day joins every run: editing the past recalculates.
    record(
        &mut diary,
        today,
        today - Duration::days(4),
        &PrayerName::OBLIGATORY,
    );
    assert_eq!(diary.streaks(today), (9, 9));

    // Days before the diary start date are ignored entirely.
    let mut fresh = Diary::new(today);
    record(&mut fresh, today, today, &PrayerName::OBLIGATORY);
    assert_eq!(fresh.streaks(today), (1, 1));
}
