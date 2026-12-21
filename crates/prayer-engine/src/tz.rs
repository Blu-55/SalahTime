//! Time zone resolution: IANA ids via chrono-tz and Windows ids via the CLDR mapping table.
//!
//! Equivalent to the original `TimeZoneHelper.Find`: a Windows or IANA id is accepted when it can
//! be resolved on this machine; blank, unknown or malformed ids are rejected.

use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone as _, Utc};
use chrono_tz::Tz as ChronoTz;

/// A resolved time zone (always an IANA zone backed by chrono-tz).
pub type Tz = ChronoTz;

/// Resolves a Windows or IANA time zone id. Returns `None` when the id is not valid.
pub fn find(id: &str) -> Option<Tz> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return None;
    }

    // IANA (or link/alias) id directly.
    if let Ok(tz) = trimmed.parse::<ChronoTz>() {
        return Some(tz);
    }

    // A few legacy/CLDR aliases that ICU resolves but chrono-tz does not list (for example the
    // old `European/London` spelling of `Europe/London`).
    if let Some(rest) = trimmed.strip_prefix("European/")
        && let Ok(tz) = format!("Europe/{rest}").parse::<ChronoTz>()
    {
        return Some(tz);
    }

    // Windows id (for example "GMT Standard Time") through the CLDR Windows→IANA mapping.
    let windows_id: windows_timezones::WindowsTimezone = trimmed.parse().ok()?;
    Some(ChronoTz::from(windows_id))
}

/// True when the id resolves to a real time zone.
pub fn is_valid(id: &str) -> bool {
    find(id).is_some()
}

/// Local calendar date for a UTC instant in the configured time zone.
pub fn local_date(utc_now: DateTime<Utc>, tz: Tz) -> NaiveDate {
    utc_now.with_timezone(&tz).date_naive()
}

/// Converts a UTC naive instant into local wall-clock time in the zone (DST aware).
pub fn utc_to_local(utc: NaiveDateTime, tz: Tz) -> NaiveDateTime {
    tz.from_utc_datetime(&utc).naive_local()
}

/// Converts a local wall-clock time in the zone into UTC.
pub fn local_to_utc(local: NaiveDateTime, tz: Tz) -> DateTime<Utc> {
    match tz.from_local_datetime(&local) {
        chrono::LocalResult::Single(dt) => dt.with_timezone(&Utc),
        chrono::LocalResult::Ambiguous(earliest, _) => earliest.with_timezone(&Utc),
        chrono::LocalResult::None => {
            // Non-existent local time (spring-forward gap): interpret as UTC then shift.
            Utc.from_utc_datetime(&local)
        }
    }
}

/// Local "now" for a UTC instant.
pub fn local_now(utc_now: DateTime<Utc>, tz: Tz) -> NaiveDateTime {
    utc_now.with_timezone(&tz).naive_local()
}
