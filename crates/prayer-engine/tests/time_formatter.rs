//! Mirrors the original `TimeFormatterTests`.

use chrono::{NaiveDate, NaiveTime};
use prayer_engine::{
    Lang, TimeFormatPreference, format_countdown, format_countdown_compact,
    format_countdown_seconds, format_date_time, format_time,
};

fn hm(hour: u32, minute: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(hour, minute, 0).unwrap()
}

#[test]
fn countdown_formats_as_hours_and_minutes() {
    let cases = [
        (84.0, "1:24"),
        (0.0, "0:00"),
        (1.0, "0:01"),
        (59.0, "0:59"),
        (60.0, "1:00"),
        (60.0 * 13.0 + 5.0, "13:05"),
        (60.0 * 26.0, "26:00"),
    ];
    for (minutes, expected) in cases {
        assert_eq!(format_countdown(minutes * 60.0), expected);
    }
}

#[test]
fn countdown_rounds_up_partial_minute() {
    assert_eq!(format_countdown(83.0 * 60.0 + 10.0), "1:24");
    assert_eq!(format_countdown(5.0), "0:01");
}

#[test]
fn countdown_negative_shows_zero() {
    assert_eq!(format_countdown(-3.0 * 60.0), "0:00");
}

#[test]
fn twenty_four_hour_uses_leading_zero_hours() {
    assert_eq!(
        format_time(
            hm(13, 45),
            TimeFormatPreference::TwentyFourHour,
            Lang::En,
            false
        ),
        "13:45"
    );
    assert_eq!(
        format_time(
            hm(5, 5),
            TimeFormatPreference::TwentyFourHour,
            Lang::Ar,
            true
        ),
        "05:05"
    );
}

#[test]
fn twelve_hour_english_and_arabic_designators() {
    assert_eq!(
        format_time(
            hm(13, 45),
            TimeFormatPreference::TwelveHour,
            Lang::En,
            false
        ),
        "1:45 PM"
    );
    assert_eq!(
        format_time(hm(5, 5), TimeFormatPreference::TwelveHour, Lang::En, false),
        "5:05 AM"
    );
    assert_eq!(
        format_time(
            hm(13, 45),
            TimeFormatPreference::TwelveHour,
            Lang::Ar,
            false
        ),
        "1:45 م"
    );
    assert_eq!(
        format_time(hm(5, 5), TimeFormatPreference::TwelveHour, Lang::Ar, false),
        "5:05 ص"
    );
    assert_eq!(
        format_time(hm(0, 0), TimeFormatPreference::TwelveHour, Lang::En, false),
        "12:00 AM"
    );
    assert_eq!(
        format_time(hm(12, 0), TimeFormatPreference::TwelveHour, Lang::En, false),
        "12:00 PM"
    );
}

#[test]
fn system_format_follows_culture_short_time_pattern() {
    // German short time uses a 24-hour pattern (contains 'H'); English uses 12-hour.
    let german = format_time(hm(13, 45), TimeFormatPreference::System, Lang::En, true);
    assert_eq!(german, "13:45");

    let english = format_time(hm(13, 45), TimeFormatPreference::System, Lang::En, false);
    assert!(english.contains("1:45"), "got {english}");

    let arabic = format_time(hm(13, 45), TimeFormatPreference::System, Lang::Ar, false);
    assert_eq!(arabic, "1:45 م");
}

#[test]
fn date_time_overload_matches_time_only() {
    let dt = NaiveDate::from_ymd_opt(2026, 12, 19)
        .unwrap()
        .and_time(hm(17, 50));
    assert_eq!(
        format_date_time(dt, TimeFormatPreference::TwentyFourHour, Lang::En, false),
        "17:50"
    );
}

#[test]
fn format_countdown_compact_uses_hours_and_minutes() {
    let cases = [(83.0, "1h 23m"), (45.0, "45m"), (120.0, "2h"), (0.0, "0m")];
    for (minutes, expected) in cases {
        assert_eq!(format_countdown_compact(minutes * 60.0, "h", "m"), expected);
    }
}

#[test]
fn format_countdown_compact_rounds_up_to_next_minute() {
    assert_eq!(
        format_countdown_compact(83.0 * 60.0 + 10.0, "h", "m"),
        "1h 24m"
    );
}

#[test]
fn format_countdown_compact_leaves_arabic_text_in_logical_order() {
    let result = format_countdown_compact(614.0 * 60.0, "س", "د");
    assert_eq!(result, "10س 14د");
    assert!(!result.contains('\u{2066}'));
    assert!(!result.contains('\u{2069}'));
}

#[test]
fn format_countdown_seconds_truncates_and_uses_western_digits() {
    assert_eq!(format_countdown_seconds(0.0), "00:00:00");
    assert_eq!(format_countdown_seconds(-5.0), "00:00:00");
    assert_eq!(format_countdown_seconds(59.9), "00:00:59");
    assert_eq!(format_countdown_seconds(5537.0), "01:32:17");
    assert_eq!(format_countdown_seconds(83.0 * 60.0 + 10.0), "01:23:10");
    assert_eq!(format_countdown_seconds(36.0 * 3600.0), "36:00:00");
}
