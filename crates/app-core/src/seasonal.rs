//! Recurring seasonal and Ramadan adjustment rules.
//!
//! Rules add signed minute offsets at the documented Seasonal stage (for example longer Isha
//! during Ramadan or a local winter adjustment). They are always recorded in the schedule receipt
//! and are never hidden inside the calculation method definition.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use prayer_engine::{CalcRequest, PrayerName, calculate_detailed};
use serde::{Deserialize, Serialize};

use crate::hijri::{self, HijriDate};
use crate::trust::{
    AdjustmentStage, AppliedAdjustment, Freshness, ScheduleModel, ScheduleSource, StableHasher,
    calc_request_from_settings,
};

pub const MAX_RULES: usize = 16;
pub const MAX_OFFSET_MINUTES: i32 = 60;

/// A month/day pair that recurs every year.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonthDay {
    pub month: u8,
    pub day: u8,
}

impl MonthDay {
    pub fn new(month: u8, day: u8) -> Result<Self, String> {
        if !(1..=12).contains(&month) {
            return Err(format!("month {month} is out of range 1..=12"));
        }
        // February 29 is permitted and matches only in leap years.
        let max_day = match month {
            2 => 29,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        if day == 0 || day > max_day {
            return Err(format!("day {day} is out of range for month {month}"));
        }
        Ok(Self { month, day })
    }

    fn ordinal_in_year(self, year: i32) -> Option<u32> {
        NaiveDate::from_ymd_opt(year, u32::from(self.month), u32::from(self.day))
            .map(|d| d.ordinal())
    }
}

/// Inclusive Gregorian date window. A window whose start is later than its end wraps over the
/// new year (for example December 20 to January 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DateWindow {
    pub start: MonthDay,
    pub end: MonthDay,
}

impl DateWindow {
    pub fn new(start_month: u8, start_day: u8, end_month: u8, end_day: u8) -> Result<Self, String> {
        Ok(Self {
            start: MonthDay::new(start_month, start_day)?,
            end: MonthDay::new(end_month, end_day)?,
        })
    }

    pub fn wraps_year(&self) -> bool {
        (self.start.month, self.start.day) > (self.end.month, self.end.day)
    }

    pub fn contains(&self, date: NaiveDate) -> bool {
        let year = date.year();
        let ordinal = date.ordinal();
        let start = self.start.ordinal_in_year(year);
        let end = self.end.ordinal_in_year(year);
        if !self.wraps_year() {
            match (start, end) {
                (Some(start), Some(end)) => ordinal >= start && ordinal <= end,
                // A window ending on February 29 includes February 28 in non-leap years.
                (Some(start), None) => ordinal >= start && date.month() == 2 && date.day() <= 28,
                _ => false,
            }
        } else {
            match (start, end) {
                (Some(start), Some(end)) => ordinal >= start || ordinal <= end,
                (Some(start), None) => ordinal >= start || (date.month() == 2 && date.day() <= 28),
                (None, Some(end)) => date.month() >= 3 || ordinal <= end,
                (None, None) => false,
            }
        }
    }
}

/// One recurring adjustment rule. All specified selectors must match: Gregorian window, Hijri
/// month(s), and Hijri day range. An empty selector matches everything.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeasonalRule {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    pub window: Option<DateWindow>,
    /// Hijri months (1..=12) this rule applies to. Empty = any month.
    #[serde(default)]
    pub hijri_months: Vec<u8>,
    /// Inclusive Hijri day range within the Hijri month. `None` = whole month.
    #[serde(default)]
    pub hijri_day_range: Option<(u8, u8)>,
    /// Signed minute offsets per prayer. Sunrise is never adjustable.
    pub offsets: BTreeMap<PrayerName, i32>,
}

impl SeasonalRule {
    /// The built-in, disabled-by-default Ramadan Isha reminder rule (+30 minutes after Isha).
    pub fn ramadan_isha_example() -> Self {
        let mut offsets = BTreeMap::new();
        offsets.insert(PrayerName::Isha, 30);
        Self {
            id: "ramadan-isha-30".into(),
            label: "Ramadan: Isha +30 min".into(),
            enabled: false,
            window: None,
            hijri_months: vec![9],
            hijri_day_range: None,
            offsets,
        }
    }

    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();
        let id = self.id.trim();
        if id.is_empty() || id.len() > 64 {
            errors.push(format!(
                "rule id must be 1..=64 characters, got {:?}",
                self.id
            ));
        }
        if id
            .chars()
            .any(|c| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
        {
            errors.push(format!(
                "rule id {id:?} may only contain letters, digits, '-' and '_'"
            ));
        }
        if self.label.trim().is_empty() {
            errors.push(format!("rule {id}: label must not be empty"));
        }
        if self.offsets.is_empty() {
            errors.push(format!("rule {id}: at least one prayer offset is required"));
        }
        let mut seen = BTreeSet::new();
        for (prayer, &minutes) in &self.offsets {
            if *prayer == PrayerName::Sunrise {
                errors.push(format!("rule {id}: Sunrise cannot be adjusted"));
            }
            if minutes == 0 {
                errors.push(format!(
                    "rule {id}: {} offset must not be zero",
                    prayer.as_str()
                ));
            }
            if !(-MAX_OFFSET_MINUTES..=MAX_OFFSET_MINUTES).contains(&minutes) {
                errors.push(format!(
                    "rule {id}: {} offset {minutes} is outside ±{MAX_OFFSET_MINUTES} minutes",
                    prayer.as_str()
                ));
            }
            if !seen.insert(*prayer) {
                errors.push(format!(
                    "rule {id}: duplicate offset for {}",
                    prayer.as_str()
                ));
            }
        }
        if self.hijri_months.len() > 12 {
            errors.push(format!("rule {id}: at most 12 Hijri months"));
        }
        let mut months = BTreeSet::new();
        for &m in &self.hijri_months {
            if !(1..=12).contains(&m) {
                errors.push(format!("rule {id}: Hijri month {m} is out of range 1..=12"));
            }
            if !months.insert(m) {
                errors.push(format!("rule {id}: duplicate Hijri month {m}"));
            }
        }
        if let Some((start, end)) = self.hijri_day_range {
            if start == 0 || end == 0 || start > 30 || end > 30 || start > end {
                errors.push(format!(
                    "rule {id}: Hijri day range {start}..={end} is invalid"
                ));
            }
            if self.hijri_months.is_empty() {
                errors.push(format!(
                    "rule {id}: Hijri day range needs at least one Hijri month"
                ));
            }
        }
        if self.window.is_none() && self.hijri_months.is_empty() && self.hijri_day_range.is_none() {
            errors.push(format!("rule {id}: at least one date selector is required"));
        }
        errors
    }

    pub fn matches(&self, date: NaiveDate, hijri: HijriDate) -> bool {
        if !self.enabled {
            return false;
        }
        if let Some(window) = &self.window
            && !window.contains(date)
        {
            return false;
        }
        if !self.hijri_months.is_empty() && !self.hijri_months.contains(&hijri.month) {
            return false;
        }
        if let Some((start, end)) = self.hijri_day_range
            && (hijri.day < start || hijri.day > end)
        {
            return false;
        }
        true
    }
}

/// Ordered set of seasonal rules with validation and a stable fingerprint.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeasonalRuleSet {
    pub rules: Vec<SeasonalRule>,
}

impl SeasonalRuleSet {
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();
        if self.rules.len() > MAX_RULES {
            errors.push(format!(
                "at most {MAX_RULES} seasonal rules are allowed, got {}",
                self.rules.len()
            ));
        }
        let mut ids = BTreeSet::new();
        for rule in &self.rules {
            if !ids.insert(rule.id.clone()) {
                errors.push(format!("duplicate rule id {:?}", rule.id));
            }
            errors.extend(rule.validate());
        }
        errors
    }

    pub fn is_valid(&self) -> bool {
        self.validate().is_empty()
    }

    /// All rule effects for a civil date, in rule order. Independent of whether today's date is
    /// inside a rule's window.
    pub fn adjustments_for(&self, date: NaiveDate) -> Vec<AppliedAdjustment> {
        let hijri = hijri::to_hijri(date);
        let mut result = Vec::new();
        for rule in &self.rules {
            if !rule.matches(date, hijri) {
                continue;
            }
            for (prayer, &minutes) in &rule.offsets {
                result.push(AppliedAdjustment {
                    rule_id: Some(rule.id.clone()),
                    label: format!("Seasonal: {}", rule.label),
                    prayer: *prayer,
                    minutes,
                    stage: AdjustmentStage::Seasonal,
                });
            }
        }
        result
    }

    /// Net offset per prayer for a date (sum of matching rules and duplicate prayers).
    pub fn net_offsets(&self, date: NaiveDate) -> BTreeMap<PrayerName, i32> {
        let mut totals = BTreeMap::new();
        for adjustment in self.adjustments_for(date) {
            *totals.entry(adjustment.prayer).or_insert(0) += adjustment.minutes;
        }
        totals.retain(|p, minutes| *p != PrayerName::Sunrise && *minutes != 0);
        totals
    }

    /// Stable fingerprint of the active rule set, used in cache keys.
    pub fn fingerprint(&self) -> String {
        let mut hasher = StableHasher::new();
        hasher.write(b"seasonal-rules-v1");
        for rule in &self.rules {
            hasher.write(rule.id.as_bytes());
            hasher.write(rule.label.as_bytes());
            hasher.write(&[u8::from(rule.enabled)]);
            match &rule.window {
                Some(w) => {
                    hasher.write(b"W");
                    hasher.write(&[w.start.month, w.start.day, w.end.month, w.end.day]);
                }
                None => hasher.write(b"-"),
            }
            hasher.write(b"H");
            let mut months = rule.hijri_months.clone();
            months.sort_unstable();
            months.dedup();
            hasher.write(&months);
            match rule.hijri_day_range {
                Some((a, b)) => {
                    hasher.write(b"D");
                    hasher.write(&[a, b]);
                }
                None => hasher.write(b"-"),
            }
            for prayer in PrayerName::ALL {
                if let Some(minutes) = rule.offsets.get(&prayer) {
                    hasher.write(prayer.as_str().as_bytes());
                    hasher.write(&minutes.to_le_bytes());
                }
            }
        }
        format!("{:016x}", hasher.finish())
    }
}

/// Maximum planned dates accepted by [`plan_range`].
pub const MAX_PLAN_DAYS: usize = 400;

/// Builds a schedule for one civil date, applying manual adjustments first and then matching
/// seasonal rules. Every applied adjustment is recorded in the receipt.
pub fn schedule_for_date(
    settings: &settings::AppSettings,
    date: NaiveDate,
    generated_at: DateTime<Utc>,
    freshness: Freshness,
    rules: &SeasonalRuleSet,
) -> Result<ScheduleModel, String> {
    let errors = rules.validate();
    if !errors.is_empty() {
        return Err(format!("invalid seasonal rules: {}", errors.join("; ")));
    }
    let mut request: CalcRequest = calc_request_from_settings(settings, date)
        .ok_or_else(|| "location coordinates are missing or invalid".to_string())?;

    let seasonal = rules.adjustments_for(date);
    let mut recorded: Vec<AppliedAdjustment> = Vec::new();
    for prayer in PrayerName::OBLIGATORY {
        let manual = settings.Adjustments.get(prayer);
        if manual != 0 {
            recorded.push(AppliedAdjustment {
                rule_id: None,
                label: "Manual adjustment".into(),
                prayer,
                minutes: manual,
                stage: AdjustmentStage::Global,
            });
        }
    }
    for adjustment in &seasonal {
        *request
            .offsets_minutes
            .entry(adjustment.prayer)
            .or_insert(0) += adjustment.minutes;
    }
    recorded.extend(seasonal);

    let calc = calculate_detailed(&request).map_err(|e| e.code().to_string())?;
    let source = ScheduleSource::LocalCalculated {
        engine_version: calc.engine_version.to_string(),
        calculated_at: generated_at,
    };
    Ok(ScheduleModel::from_detailed_recorded(
        &location_id(settings),
        &location_name(settings),
        &calc,
        generated_at,
        freshness,
        recorded,
        source,
    ))
}

/// Stable location id derived from the configured city/country or coordinates.
pub fn location_id(settings: &settings::AppSettings) -> String {
    let base = if !settings.City.trim().is_empty() || !settings.Country.trim().is_empty() {
        format!(
            "{}-{}",
            settings.City.trim().to_ascii_lowercase(),
            settings.Country.trim().to_ascii_lowercase()
        )
    } else {
        format!(
            "{:.3},{:.3}",
            settings.Latitude.unwrap_or(0.0),
            settings.Longitude.unwrap_or(0.0)
        )
    };
    let slug: String = base
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "location".into()
    } else {
        trimmed
    }
}

pub fn location_name(settings: &settings::AppSettings) -> String {
    let parts: Vec<&str> = [settings.City.as_str(), settings.Country.as_str()]
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        "Selected location".into()
    } else {
        parts.join(", ")
    }
}

/// Builds schedules for every date in `[first, last]` (inclusive, at most [`MAX_PLAN_DAYS`]).
/// A date that cannot be calculated (for example polar day) is returned as an error string in
/// its slot rather than skipped or fabricated.
pub fn plan_range(
    settings: &settings::AppSettings,
    first: NaiveDate,
    last: NaiveDate,
    generated_at: DateTime<Utc>,
    rules: &SeasonalRuleSet,
) -> Vec<(NaiveDate, Result<ScheduleModel, String>)> {
    let mut result = Vec::new();
    if last < first {
        return result;
    }
    let mut date = first;
    while date <= last && result.len() < MAX_PLAN_DAYS {
        result.push((
            date,
            schedule_for_date(
                settings,
                date,
                generated_at,
                Freshness::CalculatedOnDevice,
                rules,
            ),
        ));
        match date.succ_opt() {
            Some(next) => date = next,
            None => break,
        }
    }
    result
}

/// True when the schedule receipt carries a high-latitude / missing-twilight warning that the
/// UI should surface alongside the receipt.
pub fn has_high_latitude_warning(model: &ScheduleModel) -> bool {
    model
        .receipt
        .warnings
        .iter()
        .any(|w| w.contains("high-latitude") || w.contains("middle of the night"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use chrono::TimeZone;
    use prayer_engine::CalculationMethod;
    use settings::AppSettings;

    fn london_settings() -> AppSettings {
        let mut s = AppSettings::default();
        s.Country = "United Kingdom".into();
        s.City = "London".into();
        s.Latitude = Some(51.5074);
        s.Longitude = Some(-0.1278);
        s.Timezone = "Europe/London".into();
        s.Method = CalculationMethod::MuslimWorldLeague;
        s
    }

    fn ramadan_rule(enabled: bool) -> SeasonalRule {
        SeasonalRule {
            id: "ramadan-isha".into(),
            label: "Ramadan Isha".into(),
            enabled,
            window: None,
            hijri_months: vec![9],
            hijri_day_range: None,
            offsets: BTreeMap::from([(PrayerName::Isha, 30), (PrayerName::Fajr, -5)]),
        }
    }

    #[test]
    fn date_windows_handle_wrap_and_ordinary_ranges() {
        let winter = DateWindow::new(12, 20, 1, 5).unwrap();
        assert!(winter.wraps_year());
        assert!(winter.contains(NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()));
        assert!(winter.contains(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()));
        assert!(winter.contains(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()));
        assert!(winter.contains(NaiveDate::from_ymd_opt(2026, 1, 5).unwrap()));
        assert!(!winter.contains(NaiveDate::from_ymd_opt(2026, 12, 19).unwrap()));
        assert!(!winter.contains(NaiveDate::from_ymd_opt(2026, 1, 6).unwrap()));
        assert!(!winter.contains(NaiveDate::from_ymd_opt(2026, 7, 1).unwrap()));

        let ramadan = DateWindow::new(2, 18, 3, 19).unwrap();
        assert!(!ramadan.wraps_year());
        assert!(ramadan.contains(NaiveDate::from_ymd_opt(2026, 2, 18).unwrap()));
        assert!(ramadan.contains(NaiveDate::from_ymd_opt(2026, 3, 19).unwrap()));
        assert!(!ramadan.contains(NaiveDate::from_ymd_opt(2026, 2, 17).unwrap()));
        assert!(!ramadan.contains(NaiveDate::from_ymd_opt(2026, 3, 20).unwrap()));

        let leap = DateWindow::new(2, 29, 2, 29).unwrap();
        assert!(!leap.contains(NaiveDate::from_ymd_opt(2026, 2, 28).unwrap()));
        assert!(leap.contains(NaiveDate::from_ymd_opt(2028, 2, 29).unwrap()));
        assert!(DateWindow::new(2, 30, 3, 1).is_err());
        assert!(DateWindow::new(13, 1, 1, 1).is_err());
    }

    #[test]
    fn ramadan_rule_only_matches_ramadan_dates() {
        let set = SeasonalRuleSet {
            rules: vec![ramadan_rule(true)],
        };
        assert!(set.validate().is_empty(), "{:?}", set.validate());
        let ramadan_day = NaiveDate::from_ymd_opt(2024, 3, 11).unwrap();
        let later = NaiveDate::from_ymd_opt(2024, 4, 10).unwrap();
        assert_eq!(set.adjustments_for(ramadan_day).len(), 2);
        assert!(set.adjustments_for(later).is_empty());
        assert_eq!(
            set.net_offsets(ramadan_day),
            BTreeMap::from([(PrayerName::Fajr, -5), (PrayerName::Isha, 30)])
        );

        let disabled = SeasonalRuleSet {
            rules: vec![ramadan_rule(false)],
        };
        assert!(disabled.adjustments_for(ramadan_day).is_empty());
    }

    #[test]
    fn validation_rejects_bad_rules_and_duplicates() {
        let mut bad = SeasonalRule {
            id: "bad id!".into(),
            label: String::new(),
            enabled: true,
            window: None,
            hijri_months: vec![13, 13],
            hijri_day_range: Some((20, 10)),
            offsets: BTreeMap::from([(PrayerName::Sunrise, 5), (PrayerName::Fajr, 0)]),
        };
        let errors = bad.validate();
        assert!(errors.iter().any(|e| e.contains("rule id")));
        assert!(errors.iter().any(|e| e.contains("label")));
        assert!(errors.iter().any(|e| e.contains("Sunrise")));
        assert!(errors.iter().any(|e| e.contains("zero")));
        assert!(errors.iter().any(|e| e.contains("out of range")));
        assert!(errors.iter().any(|e| e.contains("day range")));

        bad.id = "ok".into();
        let set = SeasonalRuleSet {
            rules: vec![bad.clone(), bad],
        };
        assert!(
            set.validate()
                .iter()
                .any(|e| e.contains("duplicate rule id"))
        );
    }

    #[test]
    fn schedule_applies_rule_and_records_seasonal_provenance() {
        let settings = london_settings();
        let rules = SeasonalRuleSet {
            rules: vec![ramadan_rule(true)],
        };
        let date = NaiveDate::from_ymd_opt(2024, 3, 11).unwrap();
        let now = Utc.with_ymd_and_hms(2024, 3, 1, 0, 0, 0).unwrap();
        let base = schedule_for_date(
            &settings,
            date,
            now,
            Freshness::CalculatedOnDevice,
            &SeasonalRuleSet::default(),
        )
        .unwrap();
        let adjusted =
            schedule_for_date(&settings, date, now, Freshness::CalculatedOnDevice, &rules).unwrap();

        let base_isha = base.get(PrayerName::Isha).unwrap().effective_utc;
        let adj_isha = adjusted.get(PrayerName::Isha).unwrap().effective_utc;
        assert_eq!(adj_isha - base_isha, chrono::Duration::minutes(30));
        let base_fajr = base.get(PrayerName::Fajr).unwrap().effective_utc;
        let adj_fajr = adjusted.get(PrayerName::Fajr).unwrap().effective_utc;
        assert_eq!(adj_fajr - base_fajr, chrono::Duration::minutes(-5));

        let seasonal: Vec<_> = adjusted
            .receipt
            .adjustments
            .iter()
            .filter(|a| a.stage == AdjustmentStage::Seasonal)
            .collect();
        assert_eq!(seasonal.len(), 2);
        assert!(
            seasonal
                .iter()
                .all(|a| a.rule_id.as_deref() == Some("ramadan-isha"))
        );
        assert_eq!(
            adjusted.receipt.source.kind(),
            crate::trust::SourceKind::LocalCalculated
        );
        assert_ne!(
            base.receipt.schedule_fingerprint,
            adjusted.receipt.schedule_fingerprint
        );
        assert!(
            adjusted
                .receipt
                .technical_details(false)
                .iter()
                .any(|(k, v)| k == "Adjustment" && v.contains("Seasonal: Ramadan Isha"))
        );
    }

    #[test]
    fn manual_and_seasonal_adjustments_are_recorded_separately() {
        let mut settings = london_settings();
        settings.Adjustments.Fajr = 4;
        let rules = SeasonalRuleSet {
            rules: vec![ramadan_rule(true)],
        };
        let date = NaiveDate::from_ymd_opt(2024, 3, 11).unwrap();
        let now = Utc.with_ymd_and_hms(2024, 3, 1, 0, 0, 0).unwrap();
        let model =
            schedule_for_date(&settings, date, now, Freshness::CalculatedOnDevice, &rules).unwrap();
        let global: Vec<_> = model
            .receipt
            .adjustments
            .iter()
            .filter(|a| a.stage == AdjustmentStage::Global)
            .collect();
        let seasonal: Vec<_> = model
            .receipt
            .adjustments
            .iter()
            .filter(|a| a.stage == AdjustmentStage::Seasonal)
            .collect();
        assert_eq!(global.len(), 1);
        assert_eq!(global[0].minutes, 4);
        assert_eq!(global[0].prayer, PrayerName::Fajr);
        assert_eq!(seasonal.len(), 2);
        // Fajr total = +4 manual -5 seasonal = -1 minute vs an unadjusted calculation.
        let plain = schedule_for_date(
            &london_settings(),
            date,
            now,
            Freshness::CalculatedOnDevice,
            &SeasonalRuleSet::default(),
        )
        .unwrap();
        assert_eq!(
            model.get(PrayerName::Fajr).unwrap().effective_utc
                - plain.get(PrayerName::Fajr).unwrap().effective_utc,
            chrono::Duration::minutes(-1)
        );
    }

    #[test]
    fn missing_coordinates_fail_instead_of_using_defaults() {
        let settings = AppSettings::default();
        let date = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let result = schedule_for_date(
            &settings,
            date,
            Utc::now(),
            Freshness::CalculatedOnDevice,
            &SeasonalRuleSet::default(),
        );
        assert!(result.is_err());
    }

    #[test]
    fn fingerprint_is_order_and_change_sensitive() {
        let a = SeasonalRuleSet {
            rules: vec![ramadan_rule(true)],
        };
        let b = SeasonalRuleSet {
            rules: vec![ramadan_rule(true)],
        };
        assert_eq!(a.fingerprint(), b.fingerprint());
        let c = SeasonalRuleSet {
            rules: vec![ramadan_rule(false)],
        };
        assert_ne!(a.fingerprint(), c.fingerprint());
        let mut other = ramadan_rule(true);
        other.offsets.insert(PrayerName::Isha, 25);
        let d = SeasonalRuleSet { rules: vec![other] };
        assert_ne!(a.fingerprint(), d.fingerprint());
    }

    #[test]
    fn plan_range_is_bounded_and_returns_every_date() {
        let settings = london_settings();
        let first = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let last = NaiveDate::from_ymd_opt(2026, 1, 10).unwrap();
        let plan = plan_range(
            &settings,
            first,
            last,
            Utc::now(),
            &SeasonalRuleSet::default(),
        );
        assert_eq!(plan.len(), 10);
        assert!(plan.iter().all(|(_, r)| r.is_ok()));
        assert_eq!(plan[9].0, last);
        let bounded = plan_range(
            &settings,
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            NaiveDate::from_ymd_opt(2028, 1, 1).unwrap(),
            Utc::now(),
            &SeasonalRuleSet::default(),
        );
        assert_eq!(bounded.len(), MAX_PLAN_DAYS);
    }
}
