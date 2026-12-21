//! Local astronomical prayer-time calculation (sun declination and equation of time).
//!
//! This is a step-for-step port of `Services/PrayerCalculator.cs`. Angles follow the method
//! catalog. Times are returned as local wall-clock times for the given date, rounded to the
//! nearest minute (seconds >= 30 round up).

use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone as _, Timelike, Utc};

use crate::method::MethodCatalog;
use crate::schedule::ProviderTimings;
use crate::types::{AsrSchool, CalculationMethod, HighLatitudeRule};
use crate::tz::Tz;

/// Apparent sunrise/sunset: refraction plus sun radius.
const SUN_ANGLE: f64 = 0.833;

/// Calculated local wall-clock prayer times for one day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalculatedPrayerTimes {
    pub fajr: NaiveDateTime,
    pub sunrise: NaiveDateTime,
    pub dhuhr: NaiveDateTime,
    pub asr: NaiveDateTime,
    pub maghrib: NaiveDateTime,
    pub isha: NaiveDateTime,
}

impl CalculatedPrayerTimes {
    pub fn to_timings(&self) -> ProviderTimings {
        ProviderTimings {
            fajr: self.fajr.time(),
            sunrise: self.sunrise.time(),
            dhuhr: self.dhuhr.time(),
            asr: self.asr.time(),
            maghrib: self.maghrib.time(),
            isha: self.isha.time(),
        }
    }
}

/// Calculates prayer times for `date` at the given coordinates. Returns `None` for invalid
/// coordinates or when the sun does not rise/set (polar day or night).
pub fn calculate(
    date: NaiveDate,
    latitude: f64,
    longitude: f64,
    tz: Tz,
    method: CalculationMethod,
    school: AsrSchool,
    high_latitude_rule: HighLatitudeRule,
) -> Option<CalculatedPrayerTimes> {
    if latitude.is_nan() || longitude.is_nan() || latitude.is_infinite() || longitude.is_infinite()
    {
        return None;
    }
    if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
        return None;
    }

    let parameters = MethodCatalog::get(method);
    let julian = julian_date(date);
    let d = julian - 2_451_545.0;
    let g = fix_angle(357.529 + 0.985_600_28 * d);
    let q = fix_angle(280.459 + 0.985_647_36 * d);
    let l = fix_angle(q + 1.915 * sin_deg(g) + 0.020 * sin_deg(2.0 * g));
    let e = 23.439 - 0.000_000_36 * d;
    let decl = asin_deg(sin_deg(e) * sin_deg(l));
    let ra = fix_hour(atan2_deg(cos_deg(e) * sin_deg(l), cos_deg(l)) / 15.0);
    let mut eqt = fix_hour(q / 15.0 - ra);
    if eqt > 12.0 {
        eqt -= 24.0;
    }

    // Dhuhr in UTC hours (solar noon).
    let dhuhr_utc = 12.0 - longitude / 15.0 - eqt;

    let sun_time = |angle_degrees: f64, direction: f64| -> Option<f64> {
        let cos_h = (-sin_deg(angle_degrees) - sin_deg(decl) * sin_deg(latitude))
            / (cos_deg(decl) * cos_deg(latitude));
        if !(-1.0..=1.0).contains(&cos_h) {
            return None;
        }
        Some(dhuhr_utc + direction * acos_deg(cos_h) / 15.0)
    };

    let sunrise_utc = sun_time(SUN_ANGLE, -1.0)?;
    let sunset_utc = sun_time(SUN_ANGLE, 1.0)?;

    // Asr: shadow length is 1 (Standard) or 2 (Hanafi) times the object height.
    let shadow = match school {
        AsrSchool::Hanafi => 2.0,
        AsrSchool::Standard => 1.0,
    };
    let asr_angle = atan_deg(1.0 / (shadow + tan_deg((latitude - decl).abs())));
    let cos_asr = (sin_deg(asr_angle) - sin_deg(decl) * sin_deg(latitude))
        / (cos_deg(decl) * cos_deg(latitude));
    if !(-1.0..=1.0).contains(&cos_asr) {
        return None;
    }
    let asr_utc = dhuhr_utc + acos_deg(cos_asr) / 15.0;
    let maghrib_utc = sunset_utc;

    let mut fajr_utc = sun_time(parameters.fajr_angle, -1.0);
    let mut isha_utc = if parameters.isha_interval_minutes > 0 {
        Some(maghrib_utc + f64::from(parameters.isha_interval_minutes) / 60.0)
    } else {
        sun_time(parameters.isha_angle, 1.0)
    };

    if high_latitude_rule != HighLatitudeRule::None {
        // Hours between sunset and sunrise.
        let night = sunrise_utc + 24.0 - sunset_utc;

        let fajr_portion = match high_latitude_rule {
            HighLatitudeRule::MiddleOfNight => night / 2.0,
            HighLatitudeRule::OneSeventh => night / 7.0,
            _ => night * parameters.fajr_angle / 60.0,
        };

        if fajr_utc.is_none_or(|f| sunrise_utc - f > fajr_portion) {
            fajr_utc = Some(sunrise_utc - fajr_portion);
        }

        if parameters.isha_interval_minutes == 0 {
            let isha_portion = match high_latitude_rule {
                HighLatitudeRule::MiddleOfNight => night / 2.0,
                HighLatitudeRule::OneSeventh => night / 7.0,
                _ => night * parameters.isha_angle / 60.0,
            };

            if isha_utc.is_none_or(|i| i - sunset_utc > isha_portion) {
                isha_utc = Some(sunset_utc + isha_portion);
            }
        }
    }

    // High-latitude summer: no high-latitude rule and the sun never reaches the Fajr/Isha angle.
    // The AlAdhan provider uses the middle of the night in this case, so the offline path does the
    // same and both sources stay consistent. Sunrise/sunset must still exist (not a polar day/night).
    if fajr_utc.is_none() || isha_utc.is_none() {
        let night = sunrise_utc + 24.0 - sunset_utc;
        if fajr_utc.is_none() {
            fajr_utc = Some(sunrise_utc - night / 2.0);
        }
        if isha_utc.is_none() {
            isha_utc = Some(sunset_utc + night / 2.0);
        }
    }

    let local = |utc_hours: f64| -> NaiveDateTime { local_from_utc_hours(date, utc_hours, tz) };

    Some(CalculatedPrayerTimes {
        fajr: local(fajr_utc?),
        sunrise: local(sunrise_utc),
        dhuhr: local(dhuhr_utc),
        asr: local(asr_utc),
        maghrib: local(maghrib_utc),
        isha: local(isha_utc?),
    })
}

/// Offline provider helper: calculates and converts to minute-precision `ProviderTimings`.
pub fn calculate_timings(
    date: NaiveDate,
    latitude: f64,
    longitude: f64,
    tz: Tz,
    method: CalculationMethod,
    school: AsrSchool,
    high_latitude_rule: HighLatitudeRule,
) -> Option<ProviderTimings> {
    calculate(
        date,
        latitude,
        longitude,
        tz,
        method,
        school,
        high_latitude_rule,
    )
    .map(|times| times.to_timings())
}

/// Converts `date 00:00 UTC + utc_hours` to local wall-clock time in `tz` and rounds to the nearest
/// minute (seconds >= 30 round up), exactly like the original `Local` helper.
pub fn local_from_utc_hours(date: NaiveDate, utc_hours: f64, tz: Tz) -> NaiveDateTime {
    // Milliseconds since `date 00:00 UTC`. Rounding to milliseconds before converting avoids
    // floating-point artefacts at minute boundaries.
    let millis = (utc_hours * 3_600_000.0).round() as i64;
    let utc =
        Utc.from_utc_datetime(&date.and_time(NaiveTime::MIN)) + Duration::milliseconds(millis);
    let local_naive = tz.from_utc_datetime(&utc.naive_utc()).naive_local();
    let rounded = local_naive
        .with_second(0)
        .and_then(|t| t.with_nanosecond(0))
        .unwrap_or(local_naive);
    if local_naive.second() >= 30 {
        rounded + Duration::minutes(1)
    } else {
        rounded
    }
}

fn julian_date(date: NaiveDate) -> f64 {
    use chrono::Datelike;
    let mut year = date.year();
    let mut month = i32::from(date.month() as u8);
    if month <= 2 {
        year -= 1;
        month += 12;
    }
    let a = f64::from(year) / 100.0;
    let a = a.floor();
    let b = 2.0 - a + (a / 4.0).floor();
    (365.25 * f64::from(year + 4716)).floor()
        + (30.6001 * f64::from(month + 1)).floor()
        + f64::from(date.day())
        + b
        - 1524.5
}

fn rad(degrees: f64) -> f64 {
    degrees * std::f64::consts::PI / 180.0
}

fn deg(radians: f64) -> f64 {
    radians * 180.0 / std::f64::consts::PI
}

fn sin_deg(degrees: f64) -> f64 {
    rad(degrees).sin()
}

fn cos_deg(degrees: f64) -> f64 {
    rad(degrees).cos()
}

fn tan_deg(degrees: f64) -> f64 {
    rad(degrees).tan()
}

fn clamp_unit(value: f64) -> f64 {
    value.clamp(-1.0, 1.0)
}

fn asin_deg(value: f64) -> f64 {
    deg(clamp_unit(value).asin())
}

fn acos_deg(value: f64) -> f64 {
    deg(clamp_unit(value).acos())
}

fn atan_deg(value: f64) -> f64 {
    deg(value.atan())
}

fn atan2_deg(y: f64, x: f64) -> f64 {
    deg(y.atan2(x))
}

fn fix_angle(angle: f64) -> f64 {
    angle - 360.0 * (angle / 360.0).floor()
}

fn fix_hour(hour: f64) -> f64 {
    hour - 24.0 * (hour / 24.0).floor()
}
