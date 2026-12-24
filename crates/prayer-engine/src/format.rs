//! Formats prayer times and countdowns. Digits are Western by default; the user can opt into
//! Eastern Arabic digits at display time via [`localize_digits`].

use chrono::{NaiveDateTime, NaiveTime, Timelike};

use crate::types::{Lang, NumeralStyle, TimeFormatPreference};

/// Rewrites ASCII digits in already-formatted display text (times, countdowns, dates) to the
/// chosen numeral style. Units, separators and letters are left untouched, so callers format
/// once and apply this last at the UI boundary; stored and calculated values never change.
pub fn localize_digits(text: &str, style: NumeralStyle) -> String {
    match style {
        NumeralStyle::Western => text.to_string(),
        NumeralStyle::EasternArabic => text
            .chars()
            .map(|ch| match ch {
                '0'..='9' => char::from_u32(0x0660 + (ch as u32 - '0' as u32)).unwrap_or(ch),
                other => other,
            })
            .collect(),
    }
}

/// Formats a wall-clock time according to the preference and UI language.
///
/// `system_24h` is true when the Windows short-time pattern contains `H` (24-hour clock). It is
/// only consulted for `TimeFormatPreference::System`; the UI layer reads it from the user locale.
pub fn format_time(
    time: NaiveTime,
    preference: TimeFormatPreference,
    lang: Lang,
    system_24h: bool,
) -> String {
    match preference {
        TimeFormatPreference::TwentyFourHour => format!("{:02}:{:02}", time.hour(), time.minute()),
        TimeFormatPreference::TwelveHour => format_twelve_hour(time, lang),
        TimeFormatPreference::System => {
            if system_24h {
                format!("{:02}:{:02}", time.hour(), time.minute())
            } else {
                format_twelve_hour(time, lang)
            }
        }
    }
}

/// DateTime overload: formats the time-of-day part.
pub fn format_date_time(
    time: NaiveDateTime,
    preference: TimeFormatPreference,
    lang: Lang,
    system_24h: bool,
) -> String {
    format_time(time.time(), preference, lang, system_24h)
}

fn format_twelve_hour(time: NaiveTime, lang: Lang) -> String {
    let hour = time.hour();
    let hour12 = match hour % 12 {
        0 => 12,
        h => h,
    };
    let designator = match (hour < 12, lang) {
        (true, Lang::En) => "AM",
        (false, Lang::En) => "PM",
        (true, Lang::Ar) => "ص",
        (false, Lang::Ar) => "م",
    };
    format!("{}:{:02} {}", hour12, time.minute(), designator)
}

/// Countdown in `H:MM`, rounded up to the next whole minute (for example `1:24`).
pub fn format_countdown(remaining_seconds: f64) -> String {
    if remaining_seconds <= 0.0 {
        return "0:00".to_string();
    }
    let total_minutes = (remaining_seconds / 60.0).ceil() as i64;
    format!("{}:{:02}", total_minutes / 60, total_minutes % 60)
}

/// Countdown between a target and "now", both in the same clock.
pub fn format_countdown_between(target: NaiveDateTime, now: NaiveDateTime) -> String {
    format_countdown((target - now).num_milliseconds() as f64 / 1000.0)
}

/// Short countdown such as `1h 23m`, `45m` or `2h`, rounded up to the next whole minute.
///
/// Unit letters are passed in so they can be localized; digits are always Western. The result is
/// kept in logical order with no bidi isolates, so RTL text elements render it correctly.
pub fn format_countdown_compact(
    remaining_seconds: f64,
    hour_unit: &str,
    minute_unit: &str,
) -> String {
    if remaining_seconds <= 0.0 {
        return format!("0{minute_unit}");
    }
    let total_minutes = (remaining_seconds / 60.0).ceil() as i64;
    let hours = total_minutes / 60;
    let minutes = total_minutes % 60;
    if hours == 0 {
        format!("{minutes}{minute_unit}")
    } else if minutes == 0 {
        format!("{hours}{hour_unit}")
    } else {
        format!("{hours}{hour_unit} {minutes}{minute_unit}")
    }
}

/// Countdown in `HH:MM:SS` with seconds truncated (for example `01:32:17`).
pub fn format_countdown_seconds(remaining_seconds: f64) -> String {
    if remaining_seconds <= 0.0 {
        return "00:00:00".to_string();
    }
    let total_seconds = remaining_seconds.floor() as i64;
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    format!("{hours:02}:{minutes:02}:{seconds:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_are_rewritten_only_for_eastern_arabic_style() {
        assert_eq!(localize_digits("07:23", NumeralStyle::Western), "07:23");
        assert_eq!(
            localize_digits("07:23", NumeralStyle::EasternArabic),
            "\u{0660}\u{0667}:\u{0662}\u{0663}"
        );
        assert_eq!(
            localize_digits("1h 23m", NumeralStyle::EasternArabic),
            "\u{0661}h \u{0662}\u{0663}m"
        );
        // Letters, separators and existing non-ASCII digits pass through untouched.
        assert_eq!(
            localize_digits("Fajr \u{0665} AM", NumeralStyle::EasternArabic),
            "Fajr \u{0665} AM"
        );
    }
}
