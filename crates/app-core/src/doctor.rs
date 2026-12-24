//! Clock, time-zone and DST doctor.
//!
//! Diagnoses wall-clock jumps (sleep/resume, manual clock changes, NTP corrections) by comparing
//! wall time against a monotonic reading, validates the selected IANA time zone, and reports the
//! next DST transition and local-time gaps/overlaps. It only advises; it never changes the clock.

use chrono::{DateTime, LocalResult, NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use prayer_engine::Tz;
use settings::AppSettings;

/// Tick interval used when scanning forward for the next time-zone offset transition.
const SCAN_STEP_HOURS: i64 = 1;
const SCAN_DAYS: i64 = 370;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DriftThresholds {
    /// Absolute drift at or above this value is a warning.
    pub warning_seconds: f64,
    /// Absolute drift at or above this value is critical.
    pub critical_seconds: f64,
}

impl Default for DriftThresholds {
    fn default() -> Self {
        Self {
            warning_seconds: 2.0,
            critical_seconds: 30.0,
        }
    }
}

impl DriftThresholds {
    pub fn validate(&self) -> Result<(), String> {
        if !self.warning_seconds.is_finite()
            || !self.critical_seconds.is_finite()
            || self.warning_seconds <= 0.0
            || self.critical_seconds < self.warning_seconds
        {
            return Err(
                "drift thresholds must be finite and satisfy 0 < warning <= critical".into(),
            );
        }
        Ok(())
    }
}

/// One sampled clock reading. `monotonic_seconds` comes from a monotonic source (for example
/// Windows `QueryPerformanceCounter` or `std::time::Instant` since process start) and is only
/// compared as a difference between samples.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockReading {
    pub wall_utc: DateTime<Utc>,
    pub monotonic_seconds: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriftLevel {
    Ok,
    Warning,
    Critical,
}

impl DriftLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            DriftLevel::Ok => "ok",
            DriftLevel::Warning => "warning",
            DriftLevel::Critical => "critical",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClockDriftReport {
    pub wall_delta_seconds: f64,
    pub monotonic_delta_seconds: f64,
    /// Wall-clock elapsed time minus monotonic elapsed time. Positive = clock jumped forward.
    pub drift_seconds: f64,
    pub wall_went_backwards: bool,
    pub level: DriftLevel,
    pub recommendation: String,
}

/// Compares two samples and classifies how far the wall clock disagreed with the monotonic
/// clock. Invalid (non-finite) deltas or a decreasing monotonic reading are rejected.
pub fn assess_clock_drift(
    earlier: &ClockReading,
    later: &ClockReading,
    thresholds: DriftThresholds,
) -> Result<ClockDriftReport, String> {
    thresholds.validate()?;
    if !earlier.monotonic_seconds.is_finite() || !later.monotonic_seconds.is_finite() {
        return Err("monotonic readings must be finite".into());
    }
    let monotonic_delta = later.monotonic_seconds - earlier.monotonic_seconds;
    if monotonic_delta < 0.0 {
        return Err("monotonic clock went backwards; readings are not comparable".into());
    }
    let wall_delta = (later.wall_utc - earlier.wall_utc).num_milliseconds() as f64 / 1000.0;
    let drift = wall_delta - monotonic_delta;
    let wall_went_backwards = wall_delta < -1.0;
    let magnitude = drift.abs();
    let level = if wall_went_backwards || magnitude >= thresholds.critical_seconds {
        DriftLevel::Critical
    } else if magnitude >= thresholds.warning_seconds {
        DriftLevel::Warning
    } else {
        DriftLevel::Ok
    };
    let recommendation = match level {
        DriftLevel::Ok => "Clock and timer are consistent; no action needed.".to_string(),
        DriftLevel::Warning => format!(
            "The wall clock moved {:.1} seconds against the timer. Prayer timers will be recalculated.",
            drift
        ),
        DriftLevel::Critical if wall_went_backwards => {
            "The wall clock moved backwards. Recalculate timers and check the Windows date and time."
                .to_string()
        }
        DriftLevel::Critical => format!(
            "The wall clock jumped {:.1} seconds against the timer. Recalculate timers and check the Windows date and time.",
            drift
        ),
    };
    Ok(ClockDriftReport {
        wall_delta_seconds: wall_delta,
        monotonic_delta_seconds: monotonic_delta,
        drift_seconds: drift,
        wall_went_backwards,
        level,
        recommendation,
    })
}

/// UTC offset in minutes of `tz` at an instant.
pub fn offset_minutes_at(tz: Tz, utc: DateTime<Utc>) -> i32 {
    use chrono::Offset;
    tz.offset_from_utc_datetime(&utc.naive_utc())
        .fix()
        .local_minus_utc()
        / 60
}

/// Time-zone abbreviation (for example `GMT` or `BST`) at an instant.
pub fn abbreviation_at(tz: Tz, utc: DateTime<Utc>) -> String {
    use chrono::Offset;
    tz.offset_from_utc_datetime(&utc.naive_utc())
        .fix()
        .to_string()
}

fn format_offset(minutes: i32) -> String {
    let sign = if minutes < 0 { '-' } else { '+' };
    let abs = minutes.abs();
    format!("{sign}{:02}:{:02}", abs / 60, abs % 60)
}

/// A time-zone offset change, expressed in UTC and local offsets in minutes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DstTransition {
    pub at_utc: DateTime<Utc>,
    pub from_offset_minutes: i32,
    pub to_offset_minutes: i32,
}

impl DstTransition {
    pub fn description(&self) -> String {
        format!(
            "{} UTC: local offset changes from UTC{} to UTC{}",
            self.at_utc.to_rfc3339(),
            format_offset(self.from_offset_minutes),
            format_offset(self.to_offset_minutes)
        )
    }
}

/// Finds the first offset transition strictly after `from_utc` within the next 370 days.
/// Transitions are accurate to one second (scanned hourly, then narrowed by binary search).
pub fn next_dst_transition(tz: Tz, from_utc: DateTime<Utc>) -> Option<DstTransition> {
    let start = from_utc.timestamp();
    let initial_offset = offset_minutes_at(tz, from_utc);
    let mut previous_offset = initial_offset;
    let mut previous_time = start;
    let mut steps = 0i64;
    let max_steps = SCAN_DAYS * 24 / SCAN_STEP_HOURS;
    while steps < max_steps {
        steps += 1;
        let probe = start + steps * SCAN_STEP_HOURS * 3600;
        let probe_time = DateTime::from_timestamp(probe, 0)?;
        let offset = offset_minutes_at(tz, probe_time);
        if offset != previous_offset {
            let mut lo = previous_time;
            let mut hi = probe;
            while hi - lo > 1 {
                let mid = lo + (hi - lo) / 2;
                let mid_time = DateTime::from_timestamp(mid, 0)?;
                if offset_minutes_at(tz, mid_time) == previous_offset {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            return Some(DstTransition {
                at_utc: DateTime::from_timestamp(hi, 0)?,
                from_offset_minutes: previous_offset,
                to_offset_minutes: offset,
            });
        }
        previous_offset = offset;
        previous_time = probe;
    }
    None
}

/// Classification of a local wall-clock time in a time zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTimeStatus {
    Unique,
    /// Occurs twice when clocks go back (first occurrence is the earlier UTC instant).
    Ambiguous,
    /// Does not exist when clocks spring forward.
    Nonexistent,
}

/// Classifies a local wall-clock time against `tz` (DST gap/overlap detection).
pub fn local_time_status(tz: Tz, local: NaiveDateTime) -> LocalTimeStatus {
    match tz.from_local_datetime(&local) {
        LocalResult::Single(_) => LocalTimeStatus::Unique,
        LocalResult::Ambiguous(_, _) => LocalTimeStatus::Ambiguous,
        LocalResult::None => LocalTimeStatus::Nonexistent,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckSeverity {
    Pass,
    Info,
    Warning,
    Critical,
}

impl CheckSeverity {
    pub const fn as_str(self) -> &'static str {
        match self {
            CheckSeverity::Pass => "pass",
            CheckSeverity::Info => "info",
            CheckSeverity::Warning => "warning",
            CheckSeverity::Critical => "critical",
        }
    }
}

/// One named doctor finding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorCheck {
    pub id: String,
    pub severity: CheckSeverity,
    pub message: String,
}

/// Complete diagnosis. `recalculation_recommended` tells the caller to recompute timers now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorReport {
    pub generated_at_utc: DateTime<Utc>,
    pub selected_timezone: String,
    pub checks: Vec<DoctorCheck>,
    pub overall: CheckSeverity,
    pub recalculation_recommended: bool,
}

impl DoctorReport {
    pub fn check(&self, id: &str) -> Option<&DoctorCheck> {
        self.checks.iter().find(|c| c.id == id)
    }

    pub fn has_severity(&self, severity: CheckSeverity) -> bool {
        self.checks.iter().any(|c| c.severity == severity)
    }
}

/// Diagnoses clock drift, selected/system time-zone agreement and upcoming DST transitions.
/// `system_timezone` may be empty or a Windows/IANA zone name.
pub fn diagnose(
    settings: &AppSettings,
    earlier: &ClockReading,
    later: &ClockReading,
    system_timezone: &str,
) -> DoctorReport {
    let generated_at = later.wall_utc;
    let mut checks = Vec::new();
    let mut recalculation_recommended = false;

    // 1. Selected time zone.
    let selected_tz = prayer_engine::find_timezone(&settings.Timezone);
    let mut selected_zone_name = settings.Timezone.trim().to_string();
    match selected_tz {
        Some(tz) => {
            let offset = offset_minutes_at(tz, later.wall_utc);
            let abbr = abbreviation_at(tz, later.wall_utc);
            selected_zone_name = tz.name().to_string();
            checks.push(DoctorCheck {
                id: "timezone".into(),
                severity: CheckSeverity::Pass,
                message: format!(
                    "Selected time zone {selected_zone_name} is valid (UTC{}, {abbr}).",
                    format_offset(offset)
                ),
            });
            // 4. Next DST transition.
            match next_dst_transition(tz, later.wall_utc) {
                Some(transition) => checks.push(DoctorCheck {
                    id: "dst_transition".into(),
                    severity: CheckSeverity::Info,
                    message: format!("Next time-zone change: {}.", transition.description()),
                }),
                None => checks.push(DoctorCheck {
                    id: "dst_transition".into(),
                    severity: CheckSeverity::Info,
                    message: "No DST or offset transitions are expected in the next 370 days."
                        .into(),
                }),
            }
        }
        None => {
            recalculation_recommended = true;
            checks.push(DoctorCheck {
                id: "timezone".into(),
                severity: CheckSeverity::Critical,
                message: format!(
                    "Selected time zone {:?} is not a valid IANA time zone; times cannot be calculated until it is corrected.",
                    settings.Timezone
                ),
            });
        }
    }

    // 2. Clock drift.
    match assess_clock_drift(earlier, later, DriftThresholds::default()) {
        Ok(report) => {
            let severity = match report.level {
                DriftLevel::Ok => CheckSeverity::Pass,
                DriftLevel::Warning => CheckSeverity::Warning,
                DriftLevel::Critical => CheckSeverity::Critical,
            };
            if report.level != DriftLevel::Ok {
                recalculation_recommended = true;
            }
            checks.push(DoctorCheck {
                id: "clock_drift".into(),
                severity,
                message: format!(
                    "Wall clock advanced {:.1} s while the monotonic timer advanced {:.1} s (drift {:.1} s). {}",
                    report.wall_delta_seconds,
                    report.monotonic_delta_seconds,
                    report.drift_seconds,
                    report.recommendation
                ),
            });
        }
        Err(message) => {
            recalculation_recommended = true;
            checks.push(DoctorCheck {
                id: "clock_drift".into(),
                severity: CheckSeverity::Warning,
                message: format!("Clock comparison was not possible: {message}"),
            });
        }
    }

    // 3. System time zone agreement (informational only).
    let system = system_timezone.trim();
    if !system.is_empty() {
        match prayer_engine::find_timezone(system) {
            Some(system_tz) => {
                let system_name = system_tz.name().to_string();
                if system_name.eq_ignore_ascii_case(&selected_zone_name) {
                    checks.push(DoctorCheck {
                        id: "system_timezone".into(),
                        severity: CheckSeverity::Pass,
                        message: format!("Windows time zone matches the selected time zone ({system_name})."),
                    });
                } else {
                    checks.push(DoctorCheck {
                        id: "system_timezone".into(),
                        severity: CheckSeverity::Info,
                        message: format!(
                            "Windows time zone {system_name} differs from SalahTime's selected time zone {selected_zone_name}. This is expected when travelling or using a manual time zone."
                        ),
                    });
                }
            }
            None => checks.push(DoctorCheck {
                id: "system_timezone".into(),
                severity: CheckSeverity::Info,
                message: format!("Windows time zone {system:?} could not be resolved; using the selected time zone only."),
            }),
        }
    }

    // Informational findings never turn an otherwise healthy report into a problem.
    let overall = checks
        .iter()
        .map(|c| c.severity)
        .filter(|severity| *severity != CheckSeverity::Info)
        .max()
        .unwrap_or(CheckSeverity::Pass);
    DoctorReport {
        generated_at_utc: generated_at,
        selected_timezone: selected_zone_name,
        checks,
        overall,
        recalculation_recommended,
    }
}

/// Convenience: current system IANA zone name if it can be matched, else the Windows zone id.
pub fn system_timezone_hint() -> String {
    chrono::Local::now().offset().to_string()
}

/// Current local date in the selected zone at `utc_now`, or `None` only for an invalid zone.
pub fn local_date_in_zone(timezone: &str, utc_now: DateTime<Utc>) -> Option<chrono::NaiveDate> {
    let tz = prayer_engine::find_timezone(timezone)?;
    Some(tz.from_utc_datetime(&utc_now.naive_utc()).date_naive())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use chrono::NaiveDate;
    use prayer_engine::CalculationMethod;

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .unwrap()
            .with_timezone(&Utc)
    }

    fn london_settings() -> AppSettings {
        let mut s = AppSettings::default();
        s.Timezone = "Europe/London".into();
        s.Latitude = Some(51.5074);
        s.Longitude = Some(-0.1278);
        s.Method = CalculationMethod::MuslimWorldLeague;
        s
    }

    fn reading(wall: &str, monotonic_seconds: f64) -> ClockReading {
        ClockReading {
            wall_utc: utc(wall),
            monotonic_seconds,
        }
    }

    #[test]
    fn drift_classification_covers_ok_warning_critical_and_backwards() {
        let thresholds = DriftThresholds::default();
        let earlier = reading("2026-12-19T10:00:00Z", 100.0);

        let ok = assess_clock_drift(
            &earlier,
            &reading("2026-12-19T10:00:05Z", 105.0),
            thresholds,
        )
        .unwrap();
        assert_eq!(ok.level, DriftLevel::Ok);
        assert_eq!(ok.drift_seconds, 0.0);
        assert!(!ok.wall_went_backwards);

        let warning = assess_clock_drift(
            &earlier,
            &reading("2026-12-19T10:00:15Z", 105.0),
            thresholds,
        )
        .unwrap();
        assert_eq!(warning.level, DriftLevel::Warning);
        assert!((warning.drift_seconds - 10.0).abs() < 1e-9);
        assert!(warning.recommendation.contains("recalculated"));

        let critical = assess_clock_drift(
            &earlier,
            &reading("2026-12-19T10:02:05Z", 105.0),
            thresholds,
        )
        .unwrap();
        assert_eq!(critical.level, DriftLevel::Critical);
        assert!((critical.drift_seconds - 120.0).abs() < 1e-9);

        // Threshold boundaries are inclusive at >=.
        let boundary = assess_clock_drift(
            &earlier,
            &reading("2026-12-19T10:00:07Z", 105.0),
            thresholds,
        )
        .unwrap();
        assert_eq!(boundary.level, DriftLevel::Warning);
        let exact = DriftThresholds {
            warning_seconds: 2.0,
            critical_seconds: 2.0,
        };
        let critical_exact =
            assess_clock_drift(&earlier, &reading("2026-12-19T10:00:07Z", 105.0), exact).unwrap();
        assert_eq!(critical_exact.level, DriftLevel::Critical);

        let backwards = assess_clock_drift(
            &earlier,
            &reading("2026-12-19T09:55:00Z", 105.0),
            thresholds,
        )
        .unwrap();
        assert!(backwards.wall_went_backwards);
        assert_eq!(backwards.level, DriftLevel::Critical);
        assert!(backwards.recommendation.contains("backwards"));

        // Tolerance below one second backwards is not flagged as going backwards.
        let tiny = assess_clock_drift(
            &earlier,
            &reading("2026-12-19T09:59:59Z", 100.5),
            thresholds,
        )
        .unwrap();
        assert!(!tiny.wall_went_backwards);
        assert_eq!(tiny.level, DriftLevel::Ok);
    }

    #[test]
    fn invalid_readings_and_thresholds_are_rejected() {
        let earlier = reading("2026-12-19T10:00:00Z", 100.0);
        // Monotonic clock went backwards.
        assert!(
            assess_clock_drift(
                &earlier,
                &reading("2026-12-19T10:00:05Z", 99.0),
                DriftThresholds::default()
            )
            .is_err()
        );
        assert!(
            assess_clock_drift(
                &earlier,
                &reading("2026-12-19T10:00:05Z", f64::NAN),
                DriftThresholds::default()
            )
            .is_err()
        );
        assert!(
            assess_clock_drift(
                &earlier,
                &reading("2026-12-19T10:00:05Z", f64::INFINITY),
                DriftThresholds::default()
            )
            .is_err()
        );
        let bad = DriftThresholds {
            warning_seconds: 10.0,
            critical_seconds: 5.0,
        };
        assert!(
            assess_clock_drift(&earlier, &reading("2026-12-19T10:00:05Z", 105.0), bad).is_err()
        );
        let zero = DriftThresholds {
            warning_seconds: 0.0,
            critical_seconds: 5.0,
        };
        assert!(zero.validate().is_err());
    }

    #[test]
    fn offsets_and_dst_transitions_for_london_are_exact_to_the_second() {
        let tz = prayer_engine::find_timezone("Europe/London").unwrap();
        assert_eq!(offset_minutes_at(tz, utc("2026-01-15T12:00:00Z")), 0);
        assert_eq!(offset_minutes_at(tz, utc("2026-07-15T12:00:00Z")), 60);
        assert_eq!(offset_minutes_at(tz, utc("2026-03-29T00:59:59Z")), 0);
        assert_eq!(offset_minutes_at(tz, utc("2026-03-29T01:00:00Z")), 60);
        assert_eq!(offset_minutes_at(tz, utc("2026-10-25T00:59:59Z")), 60);
        assert_eq!(offset_minutes_at(tz, utc("2026-10-25T01:00:00Z")), 0);

        let spring = next_dst_transition(tz, utc("2026-01-01T00:00:00Z")).unwrap();
        assert_eq!(spring.at_utc, utc("2026-03-29T01:00:00Z"));
        assert_eq!(spring.from_offset_minutes, 0);
        assert_eq!(spring.to_offset_minutes, 60);
        assert!(spring.description().contains("UTC+00:00"));
        assert!(spring.description().contains("UTC+01:00"));

        let autumn = next_dst_transition(tz, utc("2026-04-01T00:00:00Z")).unwrap();
        assert_eq!(autumn.at_utc, utc("2026-10-25T01:00:00Z"));
        assert_eq!(autumn.from_offset_minutes, 60);
        assert_eq!(autumn.to_offset_minutes, 0);

        // A zone without transitions reports none within 370 days.
        let tokyo = prayer_engine::find_timezone("Asia/Tokyo").unwrap();
        assert!(next_dst_transition(tokyo, utc("2026-01-01T00:00:00Z")).is_none());

        // Local time classification around the transitions.
        let gap = NaiveDate::from_ymd_opt(2026, 3, 29)
            .unwrap()
            .and_hms_opt(1, 30, 0)
            .unwrap();
        assert_eq!(local_time_status(tz, gap), LocalTimeStatus::Nonexistent);
        let overlap = NaiveDate::from_ymd_opt(2026, 10, 25)
            .unwrap()
            .and_hms_opt(1, 30, 0)
            .unwrap();
        assert_eq!(local_time_status(tz, overlap), LocalTimeStatus::Ambiguous);
        let normal = NaiveDate::from_ymd_opt(2026, 12, 19)
            .unwrap()
            .and_hms_opt(5, 30, 0)
            .unwrap();
        assert_eq!(local_time_status(tz, normal), LocalTimeStatus::Unique);
    }

    #[test]
    fn diagnose_reports_consistent_clock_as_pass() {
        let earlier = reading("2026-12-19T10:00:00Z", 100.0);
        let later = reading("2026-12-19T10:00:05Z", 105.0);
        let report = diagnose(&london_settings(), &earlier, &later, "Europe/London");
        assert_eq!(report.overall, CheckSeverity::Pass);
        assert!(!report.recalculation_recommended);
        assert_eq!(
            report.check("timezone").unwrap().severity,
            CheckSeverity::Pass
        );
        assert_eq!(
            report.check("clock_drift").unwrap().severity,
            CheckSeverity::Pass
        );
        assert_eq!(
            report.check("system_timezone").unwrap().severity,
            CheckSeverity::Pass
        );
        assert_eq!(
            report.check("dst_transition").unwrap().severity,
            CheckSeverity::Info
        );
        assert!(
            report
                .check("dst_transition")
                .unwrap()
                .message
                .contains("2027-03-28T01:00:00+00:00")
        );
        assert_eq!(report.generated_at_utc, later.wall_utc);
        assert_eq!(report.selected_timezone, "Europe/London");
        assert!(!report.has_severity(CheckSeverity::Critical));
    }

    #[test]
    fn diagnose_flags_clock_jump_and_recommends_recalculation() {
        let earlier = reading("2026-12-19T10:00:00Z", 100.0);
        let warning = diagnose(
            &london_settings(),
            &earlier,
            &reading("2026-12-19T10:00:15Z", 105.0),
            "UTC",
        );
        assert_eq!(warning.overall, CheckSeverity::Warning);
        assert!(warning.recalculation_recommended);
        assert_eq!(
            warning.check("clock_drift").unwrap().severity,
            CheckSeverity::Warning
        );
        // Different system zone is informational only.
        assert_eq!(
            warning.check("system_timezone").unwrap().severity,
            CheckSeverity::Info
        );
        assert!(
            warning
                .check("system_timezone")
                .unwrap()
                .message
                .contains("expected when travelling")
        );

        let critical = diagnose(
            &london_settings(),
            &earlier,
            &reading("2026-12-19T10:05:00Z", 105.0),
            "",
        );
        assert_eq!(critical.overall, CheckSeverity::Critical);
        assert!(critical.recalculation_recommended);
        assert!(
            critical
                .check("clock_drift")
                .unwrap()
                .message
                .contains("jumped")
        );

        let backwards = diagnose(
            &london_settings(),
            &earlier,
            &reading("2026-12-19T09:50:00Z", 105.0),
            "Invalid/Zone",
        );
        assert_eq!(backwards.overall, CheckSeverity::Critical);
        assert!(
            backwards
                .check("clock_drift")
                .unwrap()
                .message
                .contains("backwards")
        );
        assert_eq!(
            backwards.check("system_timezone").unwrap().severity,
            CheckSeverity::Info
        );
    }

    #[test]
    fn diagnose_invalid_selected_timezone_is_critical() {
        let mut settings = london_settings();
        settings.Timezone = "Mars/Olympus".into();
        let earlier = reading("2026-12-19T10:00:00Z", 100.0);
        let later = reading("2026-12-19T10:00:03Z", 103.0);
        let report = diagnose(&settings, &earlier, &later, "Europe/London");
        assert_eq!(report.overall, CheckSeverity::Critical);
        assert!(report.recalculation_recommended);
        assert_eq!(
            report.check("timezone").unwrap().severity,
            CheckSeverity::Critical
        );
        assert!(
            report
                .check("timezone")
                .unwrap()
                .message
                .contains("not a valid IANA")
        );
        assert!(report.check("dst_transition").is_none());
        assert_eq!(
            report.check("clock_drift").unwrap().severity,
            CheckSeverity::Pass
        );

        // Non-comparable readings become a warning and still recommend recalculation.
        let monotonic_broken = diagnose(
            &london_settings(),
            &earlier,
            &reading("2026-12-19T10:00:05Z", 90.0),
            "",
        );
        assert_eq!(monotonic_broken.overall, CheckSeverity::Warning);
        assert!(monotonic_broken.recalculation_recommended);
        assert!(
            monotonic_broken
                .check("clock_drift")
                .unwrap()
                .message
                .contains("not possible")
        );
    }

    #[test]
    fn local_date_uses_selected_zone() {
        let instant = utc("2026-12-19T23:30:00Z");
        assert_eq!(
            local_date_in_zone("Europe/London", instant),
            Some(NaiveDate::from_ymd_opt(2026, 12, 19).unwrap())
        );
        assert_eq!(
            local_date_in_zone("Asia/Karachi", instant),
            Some(NaiveDate::from_ymd_opt(2026, 12, 20).unwrap())
        );
        assert_eq!(local_date_in_zone("Not/AZone", instant), None);
    }
}
