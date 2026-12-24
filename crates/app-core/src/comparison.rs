//! Method comparison and discrepancy detection between two schedule sources.
//!
//! Comparison never rewrites either source. Differences are reported with their size so the user
//! can see why two timetables disagree (definition, calculation, or explicit imported data).

use std::collections::BTreeMap;

use chrono::{NaiveDate, NaiveDateTime};
use prayer_engine::{
    AsrSchool, CalcError, CalcRequest, CalculationMethod, HighLatitudeRule, PrayerName,
    calculate_detailed, method_spec,
};
use serde::{Deserialize, Serialize};

use crate::trust::{MethodSnapshot, ScheduleModel};

/// One field that differs between two calculation method definitions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MethodDifference {
    pub field: String,
    pub baseline: String,
    pub compared: String,
}

/// Compares two method definitions field by field.
pub fn compare_method_definitions(
    baseline: CalculationMethod,
    compared: CalculationMethod,
) -> Vec<MethodDifference> {
    let a = MethodSnapshot::from(&method_spec(baseline));
    let b = MethodSnapshot::from(&method_spec(compared));
    let mut diff = Vec::new();
    let mut push = |field: &str, left: String, right: String| {
        if left != right {
            diff.push(MethodDifference {
                field: field.to_string(),
                baseline: left,
                compared: right,
            });
        }
    };
    push(
        "Fajr angle",
        format!("{}°", a.fajr_angle),
        format!("{}°", b.fajr_angle),
    );
    push("Isha rule", a.isha_rule, b.isha_rule);
    push("Method source", a.source, b.source);
    diff
}

/// One prayer's time under a method, expressed as local wall time on the civil date plus the UTC
/// offset applied, so two methods can be compared on the same footing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MethodTime {
    pub prayer: PrayerName,
    pub local: NaiveDateTime,
    /// Signed minutes this method differs from the baseline method (positive = later).
    pub offset_from_baseline_minutes: i64,
    pub crosses_midnight: bool,
}

/// A method's schedule for one civil date.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MethodSchedule {
    pub method: CalculationMethod,
    pub key: String,
    pub display_name: String,
    pub times: Vec<MethodTime>,
    pub max_abs_offset_minutes: u32,
    pub warnings: Vec<String>,
}

/// Result of comparing one or more methods against a baseline on a single date.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MethodComparison {
    pub date: NaiveDate,
    pub timezone: String,
    pub latitude: f64,
    pub longitude: f64,
    pub school: AsrSchool,
    pub high_latitude_rule: HighLatitudeRule,
    pub baseline: MethodSchedule,
    pub others: Vec<MethodSchedule>,
}

fn schedule_for_method(
    date: NaiveDate,
    latitude: f64,
    longitude: f64,
    timezone: &str,
    method: CalculationMethod,
    school: AsrSchool,
    rule: HighLatitudeRule,
) -> Result<BTreeMap<PrayerName, (NaiveDateTime, bool)>, CalcError> {
    let mut request = CalcRequest::basic(date, latitude, longitude, timezone, method);
    request.school = school;
    request.high_latitude_rule = rule;
    let calc = calculate_detailed(&request)?;
    let mut times = BTreeMap::new();
    for prayer in PrayerName::ALL {
        if let Some(detail) = calc.get(prayer) {
            times.insert(
                prayer,
                (
                    detail.effective_local,
                    detail.effective_local.date() != date,
                ),
            );
        }
    }
    Ok(times)
}

fn minutes_between(a: NaiveDateTime, b: NaiveDateTime) -> i64 {
    (b - a).num_minutes()
}

fn build_schedule(
    method: CalculationMethod,
    times: &BTreeMap<PrayerName, (NaiveDateTime, bool)>,
    baseline: Option<&BTreeMap<PrayerName, (NaiveDateTime, bool)>>,
    warnings: Vec<String>,
) -> MethodSchedule {
    let snapshot = MethodSnapshot::from(&method_spec(method));
    let mut entries = Vec::new();
    let mut max_abs = 0u32;
    for prayer in PrayerName::ALL {
        let Some((local, crosses)) = times.get(&prayer) else {
            continue;
        };
        let offset = match baseline.and_then(|base| base.get(&prayer)) {
            Some((base_local, _)) => minutes_between(*base_local, *local),
            None => 0,
        };
        max_abs = max_abs.max(offset.unsigned_abs() as u32);
        entries.push(MethodTime {
            prayer,
            local: *local,
            offset_from_baseline_minutes: offset,
            crosses_midnight: *crosses,
        });
    }
    MethodSchedule {
        method,
        key: snapshot.key,
        display_name: snapshot.display_name,
        times: entries,
        max_abs_offset_minutes: max_abs,
        warnings,
    }
}

/// Compares `baseline` and each of `others` for one civil date. Methods that cannot be calculated
/// for this location (for example polar day) are reported with their structured error text rather
/// than invented times.
#[allow(clippy::too_many_arguments)]
pub fn compare_methods(
    date: NaiveDate,
    latitude: f64,
    longitude: f64,
    timezone: &str,
    school: AsrSchool,
    rule: HighLatitudeRule,
    baseline: CalculationMethod,
    others: &[CalculationMethod],
) -> Result<MethodComparison, CalcError> {
    let base_times =
        schedule_for_method(date, latitude, longitude, timezone, baseline, school, rule)?;
    let base_schedule = build_schedule(baseline, &base_times, None, Vec::new());
    let mut compared = Vec::new();
    for &method in others {
        if method == baseline {
            continue;
        }
        let mut warnings = Vec::new();
        for diff in compare_method_definitions(baseline, method) {
            warnings.push(format!(
                "{}: {} ≠ {}",
                diff.field, diff.baseline, diff.compared
            ));
        }
        match schedule_for_method(date, latitude, longitude, timezone, method, school, rule) {
            Ok(times) => compared.push(build_schedule(method, &times, Some(&base_times), warnings)),
            Err(err) => {
                warnings.push(format!("Could not be calculated: {}", err.code()));
                compared.push(MethodSchedule {
                    method,
                    key: method_spec(method).key.to_string(),
                    display_name: method_spec(method).display_name.to_string(),
                    times: Vec::new(),
                    max_abs_offset_minutes: 0,
                    warnings,
                });
            }
        }
    }
    Ok(MethodComparison {
        date,
        timezone: timezone.to_string(),
        latitude,
        longitude,
        school,
        high_latitude_rule: rule,
        baseline: base_schedule,
        others: compared,
    })
}

/// Severity of a disagreement between a chosen schedule and another source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscrepancyLevel {
    Match,
    Minor,
    Major,
    Missing,
}

impl DiscrepancyLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            DiscrepancyLevel::Match => "match",
            DiscrepancyLevel::Minor => "minor",
            DiscrepancyLevel::Major => "major",
            DiscrepancyLevel::Missing => "missing",
        }
    }
}

/// Tolerance, in whole minutes, used to classify a disagreement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscrepancyPolicy {
    /// Differences of at most this many minutes are treated as filtering/rounding noise.
    pub minor_minutes: u32,
    /// Differences strictly above this many minutes are major.
    pub major_minutes: u32,
}

impl Default for DiscrepancyPolicy {
    fn default() -> Self {
        Self {
            minor_minutes: 3,
            major_minutes: 10,
        }
    }
}

impl DiscrepancyPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if self.minor_minutes > self.major_minutes {
            return Err("discrepancy tolerance minor_minutes must not exceed major_minutes".into());
        }
        if self.major_minutes > 120 {
            return Err("discrepancy tolerance major_minutes must be at most 120".into());
        }
        Ok(())
    }

    pub fn classify(&self, difference_minutes: Option<i64>) -> DiscrepancyLevel {
        match difference_minutes {
            None => DiscrepancyLevel::Missing,
            Some(diff) => {
                let abs = diff.unsigned_abs();
                if abs <= u64::from(self.minor_minutes) {
                    DiscrepancyLevel::Match
                } else if abs <= u64::from(self.major_minutes) {
                    DiscrepancyLevel::Minor
                } else {
                    DiscrepancyLevel::Major
                }
            }
        }
    }
}

/// Disagreement for one prayer. `difference_minutes` is other minus primary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrayerDiscrepancy {
    pub prayer: PrayerName,
    pub primary_local: Option<NaiveDateTime>,
    pub other_local: Option<NaiveDateTime>,
    pub difference_minutes: Option<i64>,
    pub level: DiscrepancyLevel,
}

/// Human-readable report comparing two schedules (the primary stays authoritative).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscrepancyReport {
    pub civil_date: NaiveDate,
    pub primary_fingerprint: String,
    pub other_fingerprint: String,
    pub primary_source: String,
    pub other_source: String,
    pub policy: DiscrepancyPolicy,
    pub entries: Vec<PrayerDiscrepancy>,
    pub worst: DiscrepancyLevel,
}

impl DiscrepancyReport {
    pub fn has_discrepancy(&self) -> bool {
        self.entries
            .iter()
            .any(|e| e.level != DiscrepancyLevel::Match)
    }

    /// Explanation for the UI; the primary source is never replaced automatically.
    pub fn explanation(&self) -> String {
        if !self.has_discrepancy() {
            return format!(
                "All compared prayer times agree within {} minutes.",
                self.policy.minor_minutes
            );
        }
        let parts: Vec<String> = self
            .entries
            .iter()
            .filter(|e| e.level != DiscrepancyLevel::Match)
            .map(|e| match (e.other_local, e.difference_minutes) {
                (None, _) => format!(
                    "{} is missing from the comparison source",
                    e.prayer.as_str()
                ),
                (Some(_), Some(diff)) => {
                    format!(
                        "{} differs by {} minutes",
                        e.prayer.as_str(),
                        crate::trust::signed(diff as i32)
                    )
                }
                (Some(_), None) => {
                    format!("{} is missing from the selected source", e.prayer.as_str())
                }
            })
            .collect();
        format!(
            "Selected source stays in use: {}. {}",
            parts.join("; "),
            match self.worst {
                DiscrepancyLevel::Major =>
                    "This is a large disagreement; check the method and location.",
                DiscrepancyLevel::Minor =>
                    "This is a small disagreement, typically from rounding or twilight angle.",
                DiscrepancyLevel::Missing => "Some prayer times could not be compared.",
                DiscrepancyLevel::Match => "",
            }
        )
    }
}

fn source_label(model: &ScheduleModel) -> String {
    match &model.receipt.source {
        crate::trust::ScheduleSource::LocalCalculated { .. } => "Calculated on device".into(),
        crate::trust::ScheduleSource::Provider { provider_id, .. } => {
            format!("Provider {provider_id}")
        }
        crate::trust::ScheduleSource::MosqueImport { mosque_name, .. } => {
            format!("Imported: {mosque_name}")
        }
    }
}

/// Compares two schedules for the same civil date. Missing times are reported as `Missing`, not
/// filled in from the other source.
pub fn detect_discrepancies(
    primary: &ScheduleModel,
    other: &ScheduleModel,
    policy: DiscrepancyPolicy,
) -> Result<DiscrepancyReport, String> {
    policy.validate()?;
    if primary.civil_date != other.civil_date {
        return Err(format!(
            "cannot compare different civil dates: {} and {}",
            primary.civil_date, other.civil_date
        ));
    }
    let mut entries = Vec::new();
    let mut worst_rank = 0u8;
    for prayer in PrayerName::ALL {
        let a = primary.get(prayer).map(|t| t.effective_local);
        let b = other.get(prayer).map(|t| t.effective_local);
        let difference = match (a, b) {
            (Some(a), Some(b)) => Some((b - a).num_minutes()),
            _ => None,
        };
        let level = policy.classify(difference);
        let rank = match level {
            DiscrepancyLevel::Match => 0,
            DiscrepancyLevel::Missing => 1,
            DiscrepancyLevel::Minor => 2,
            DiscrepancyLevel::Major => 3,
        };
        if rank > worst_rank {
            worst_rank = rank;
        }
        if a.is_none() && b.is_none() {
            continue;
        }
        entries.push(PrayerDiscrepancy {
            prayer,
            primary_local: a,
            other_local: b,
            difference_minutes: difference,
            level,
        });
    }
    let worst = match worst_rank {
        0 => DiscrepancyLevel::Match,
        1 => DiscrepancyLevel::Missing,
        2 => DiscrepancyLevel::Minor,
        _ => DiscrepancyLevel::Major,
    };
    Ok(DiscrepancyReport {
        civil_date: primary.civil_date,
        primary_fingerprint: primary.receipt.schedule_fingerprint.clone(),
        other_fingerprint: other.receipt.schedule_fingerprint.clone(),
        primary_source: source_label(primary),
        other_source: source_label(other),
        policy,
        entries,
        worst,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use chrono::{Duration, TimeZone, Utc};
    use prayer_engine::find_timezone;

    use crate::trust::{Freshness, ScheduleModel, ScheduleSource, ScheduleTime};

    fn date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 19).unwrap()
    }

    fn model_for(method: CalculationMethod) -> ScheduleModel {
        let mut req = CalcRequest::basic(date(), 51.5074, -0.1278, "Europe/London", method);
        req.school = AsrSchool::Standard;
        let calc = calculate_detailed(&req).unwrap();
        ScheduleModel::from_detailed(
            "london",
            "London",
            &calc,
            Utc.with_ymd_and_hms(2026, 12, 19, 0, 0, 0).unwrap(),
            Freshness::CalculatedOnDevice,
            vec![],
        )
    }

    fn shifted_import(
        method_model: &ScheduleModel,
        shift_minutes: i64,
        drop_fajr: bool,
    ) -> ScheduleModel {
        let tz = find_timezone("Europe/London").unwrap();
        let mut times = BTreeMap::new();
        for prayer in PrayerName::ALL {
            if drop_fajr && prayer == PrayerName::Fajr {
                continue;
            }
            let Some(entry) = method_model.get(prayer) else {
                continue;
            };
            let local = entry.effective_local + Duration::minutes(shift_minutes);
            let utc = tz
                .from_local_datetime(&local)
                .earliest()
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or(entry.effective_utc);
            times.insert(
                prayer,
                ScheduleTime {
                    prayer,
                    raw_utc: None,
                    effective_utc: utc,
                    effective_local: local,
                },
            );
        }
        let now = Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap();
        ScheduleModel::from_import(
            "loc",
            "London",
            "Europe/London",
            date(),
            "imp-1",
            "Test Mosque",
            now,
            51.5074,
            -0.1278,
            times,
            vec![],
        )
        .unwrap()
    }

    #[test]
    fn method_definitions_report_parameter_differences() {
        let diff = compare_method_definitions(
            CalculationMethod::MuslimWorldLeague,
            CalculationMethod::UmmAlQura,
        );
        assert!(
            diff.iter()
                .any(|d| d.field == "Fajr angle" && d.compared == "18.5°")
        );
        assert!(
            diff.iter()
                .any(|d| d.field == "Isha rule" && d.compared.contains("90 min"))
        );
        assert!(
            compare_method_definitions(
                CalculationMethod::MuslimWorldLeague,
                CalculationMethod::MuslimWorldLeague
            )
            .is_empty()
        );
    }

    #[test]
    fn methods_compare_with_signed_offsets_and_cross_midnight_flags() {
        let comparison = compare_methods(
            date(),
            51.5074,
            -0.1278,
            "Europe/London",
            AsrSchool::Standard,
            HighLatitudeRule::None,
            CalculationMethod::MuslimWorldLeague,
            &[
                CalculationMethod::MuslimWorldLeague,
                CalculationMethod::UmmAlQura,
                CalculationMethod::Isna,
            ],
        )
        .unwrap();
        assert_eq!(comparison.baseline.times.len(), 6);
        assert_eq!(comparison.others.len(), 2);
        assert!(
            comparison
                .others
                .iter()
                .all(|o| o.method != CalculationMethod::MuslimWorldLeague)
        );
        let umm = comparison
            .others
            .iter()
            .find(|o| o.method == CalculationMethod::UmmAlQura)
            .unwrap();
        for prayer in PrayerName::ALL {
            let a = comparison
                .baseline
                .times
                .iter()
                .find(|t| t.prayer == prayer)
                .unwrap();
            let b = umm.times.iter().find(|t| t.prayer == prayer).unwrap();
            assert_eq!(
                b.offset_from_baseline_minutes,
                (b.local - a.local).num_minutes()
            );
        }
        let isha = umm
            .times
            .iter()
            .find(|t| t.prayer == PrayerName::Isha)
            .unwrap();
        // Umm al-Qura uses 90 minutes after Maghrib; MWL uses a 17° angle. The resulting
        // difference is driven by both the Maghrib solution and the 90-minute interval.
        assert_ne!(isha.offset_from_baseline_minutes, 0);
        let maghrib = umm
            .times
            .iter()
            .find(|t| t.prayer == PrayerName::Maghrib)
            .unwrap();
        assert_eq!(isha.local, maghrib.local + Duration::minutes(90));
        let isna = comparison
            .others
            .iter()
            .find(|o| o.method == CalculationMethod::Isna)
            .unwrap();
        let fajr = isna
            .times
            .iter()
            .find(|t| t.prayer == PrayerName::Fajr)
            .unwrap();
        assert!(
            fajr.offset_from_baseline_minutes > 0,
            "15° Fajr is later than 18° Fajr"
        );
        assert!(isna.warnings.iter().any(|w| w.contains("Fajr angle")));
    }

    #[test]
    fn schedule_comparison_separates_minor_major_and_missing() {
        let primary = model_for(CalculationMethod::MuslimWorldLeague);
        let other = shifted_import(&primary, 2, false);
        let report = detect_discrepancies(&primary, &other, DiscrepancyPolicy::default()).unwrap();
        assert_eq!(report.worst, DiscrepancyLevel::Match);
        assert!(!report.has_discrepancy());

        let minor = detect_discrepancies(
            &primary,
            &shifted_import(&primary, 7, false),
            DiscrepancyPolicy::default(),
        )
        .unwrap();
        assert_eq!(minor.worst, DiscrepancyLevel::Minor);
        assert!(minor.explanation().contains("stays in use"));

        let major = detect_discrepancies(
            &primary,
            &shifted_import(&primary, 15, false),
            DiscrepancyPolicy::default(),
        )
        .unwrap();
        assert_eq!(major.worst, DiscrepancyLevel::Major);
        assert_eq!(
            major
                .entries
                .iter()
                .filter(|e| e.level == DiscrepancyLevel::Major)
                .count(),
            6
        );

        let missing = detect_discrepancies(
            &primary,
            &shifted_import(&primary, 0, true),
            DiscrepancyPolicy::default(),
        )
        .unwrap();
        assert_eq!(missing.worst, DiscrepancyLevel::Missing);
        let fajr = missing
            .entries
            .iter()
            .find(|e| e.prayer == PrayerName::Fajr)
            .unwrap();
        assert_eq!(fajr.level, DiscrepancyLevel::Missing);
        assert!(fajr.other_local.is_none());
        assert!(fajr.primary_local.is_some());
    }

    #[test]
    fn comparison_rejects_different_dates_and_invalid_policy() {
        let primary = model_for(CalculationMethod::MuslimWorldLeague);
        let mut other = primary.clone();
        other.civil_date = date() + Duration::days(1);
        assert!(detect_discrepancies(&primary, &other, DiscrepancyPolicy::default()).is_err());
        let policy = DiscrepancyPolicy {
            minor_minutes: 20,
            major_minutes: 10,
        };
        assert!(policy.validate().is_err());
        assert!(detect_discrepancies(&primary, &primary, policy).is_err());
    }

    #[test]
    fn provider_model_source_label_is_used() {
        let mut other = model_for(CalculationMethod::MuslimWorldLeague);
        other.receipt.source = ScheduleSource::Provider {
            provider_id: "aladhan".into(),
            retrieved_at: Utc.with_ymd_and_hms(2026, 12, 19, 0, 0, 0).unwrap(),
            provider_schedule_id: Some("123".into()),
        };
        let report = detect_discrepancies(&other, &other, DiscrepancyPolicy::default()).unwrap();
        assert_eq!(report.primary_source, "Provider aladhan");
        assert!(!report.has_discrepancy());
    }
}
