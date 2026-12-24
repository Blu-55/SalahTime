//! Explainable schedule model: sources, receipts, freshness and "Why this time?" details.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Offset, TimeZone, Utc};
use prayer_engine::{
    AsrSchool, BoundaryDecision, CalcRequest, CalcWarning, DailySchedule, DetailedCalculation,
    ENGINE_VERSION, HighLatitudeRule, IshaRule, MethodSpec, PrayerName, RoundingPolicy,
    ScheduleOrigin, find_timezone, method_spec,
};
use serde::{Deserialize, Serialize};

/// Where a displayed schedule came from. One source is never silently replaced by another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScheduleSource {
    LocalCalculated {
        engine_version: String,
        calculated_at: DateTime<Utc>,
    },
    Provider {
        provider_id: String,
        retrieved_at: DateTime<Utc>,
        provider_schedule_id: Option<String>,
    },
    MosqueImport {
        import_id: String,
        mosque_name: String,
        imported_at: DateTime<Utc>,
    },
}

impl ScheduleSource {
    pub fn kind(&self) -> SourceKind {
        match self {
            ScheduleSource::LocalCalculated { .. } => SourceKind::LocalCalculated,
            ScheduleSource::Provider { .. } => SourceKind::Provider,
            ScheduleSource::MosqueImport { .. } => SourceKind::MosqueImport,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    LocalCalculated,
    Provider,
    MosqueImport,
}

impl SourceKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            SourceKind::LocalCalculated => "local_calculated",
            SourceKind::Provider => "provider",
            SourceKind::MosqueImport => "mosque_import",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdjustmentStage {
    Method,
    Global,
    Seasonal,
}

/// One adjustment that changed an effective prayer time, recorded in the receipt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedAdjustment {
    pub rule_id: Option<String>,
    pub label: String,
    pub prayer: PrayerName,
    pub minutes: i32,
    pub stage: AdjustmentStage,
}

/// Complete snapshot of the calculation method used for a schedule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MethodSnapshot {
    pub method: prayer_engine::CalculationMethod,
    pub key: String,
    pub display_name: String,
    pub fajr_angle: f64,
    pub isha_rule: String,
    pub source: String,
    pub version: String,
}

impl From<&MethodSpec> for MethodSnapshot {
    fn from(spec: &MethodSpec) -> Self {
        let isha_rule = match spec.isha {
            IshaRule::Angle(a) => format!("angle {a}°"),
            IshaRule::IntervalMinutes { normal, ramadan } => match ramadan {
                Some(r) => format!("{normal} min after Maghrib ({r} min in Ramadan)"),
                None => format!("{normal} min after Maghrib"),
            },
        };
        Self {
            method: spec.method,
            key: spec.key.to_string(),
            display_name: spec.display_name.to_string(),
            fajr_angle: spec.fajr_angle,
            isha_rule,
            source: spec.source.to_string(),
            version: spec.version.to_string(),
        }
    }
}

/// Freshness label of a schedule. Cached data never becomes "online" just because the PC has a
/// network connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Freshness {
    Online,
    Cached,
    CalculatedOnDevice,
    MosqueTimetable,
}

impl Freshness {
    pub const fn label(self) -> &'static str {
        match self {
            Freshness::Online => "Online",
            Freshness::Cached => "Cached",
            Freshness::CalculatedOnDevice => "Calculated on device",
            Freshness::MosqueTimetable => "Mosque timetable",
        }
    }

    /// Machine-readable label used by the UI.
    pub const fn as_str(self) -> &'static str {
        match self {
            Freshness::Online => "online",
            Freshness::Cached => "cached",
            Freshness::CalculatedOnDevice => "calculated_on_device",
            Freshness::MosqueTimetable => "mosque_timetable",
        }
    }
}

/// Schedule provenance and calculation snapshot: the "receipt" behind every displayed schedule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScheduleReceipt {
    pub schedule_fingerprint: String,
    pub location_id: String,
    pub location_name: String,
    pub timezone: String,
    pub civil_date: NaiveDate,
    /// `None` for mosque imports: no calculation method was used.
    pub method: Option<MethodSnapshot>,
    pub asr_school: Option<AsrSchool>,
    pub high_latitude_rule: Option<HighLatitudeRule>,
    pub adjustments: Vec<AppliedAdjustment>,
    pub source: ScheduleSource,
    pub generated_at: DateTime<Utc>,
    pub rounding: String,
    pub engine_version: Option<String>,
    pub resolved_utc_offset_seconds: i32,
    pub freshness: Freshness,
    pub warnings: Vec<String>,
    /// Coordinates are stored for internal comparison but hidden from display unless allowed.
    pub latitude: f64,
    pub longitude: f64,
}

impl ScheduleReceipt {
    /// Builds the receipt for a schedule produced by the daily orchestration (`DailySchedule`).
    /// Every field comes from the saved settings or from the schedule itself; nothing is guessed.
    /// `generated_at` is the time the receipt is displayed/built.
    pub fn from_display_schedule(
        settings: &settings::AppSettings,
        schedule: &DailySchedule,
        generated_at: DateTime<Utc>,
    ) -> Self {
        let spec = method_spec(settings.Method);
        let method = MethodSnapshot::from(&spec);
        let source = match schedule.origin {
            ScheduleOrigin::OnlineProvider => ScheduleSource::Provider {
                provider_id: "AlAdhan Prayer Times API (aladhan.com)".into(),
                retrieved_at: schedule.retrieved_utc,
                provider_schedule_id: None,
            },
            ScheduleOrigin::OfflineCalculation => ScheduleSource::LocalCalculated {
                engine_version: ENGINE_VERSION.into(),
                calculated_at: generated_at,
            },
        };
        let freshness = if schedule.from_cache {
            Freshness::Cached
        } else {
            match schedule.origin {
                ScheduleOrigin::OnlineProvider => Freshness::Online,
                ScheduleOrigin::OfflineCalculation => Freshness::CalculatedOnDevice,
            }
        };
        let mut adjustments = Vec::new();
        for prayer in PrayerName::OBLIGATORY {
            let minutes = settings.Adjustments.get(prayer);
            if minutes != 0 {
                adjustments.push(AppliedAdjustment {
                    rule_id: None,
                    label: "User adjustment".into(),
                    prayer,
                    minutes,
                    stage: AdjustmentStage::Global,
                });
            }
        }
        let latitude = settings.Latitude.unwrap_or(0.0);
        let longitude = settings.Longitude.unwrap_or(0.0);
        let rounding = RoundingPolicy::NearestMinute;
        let schedule_fingerprint = schedule_fingerprint(
            &schedule.timezone,
            schedule.date,
            latitude,
            longitude,
            settings.Method,
            settings.AsrSchool,
            settings.HighLatitudeRule,
            rounding,
            &adjustments,
            &source,
        );
        let mut location_hasher = StableHasher::new();
        location_hasher.write(schedule.timezone.to_ascii_lowercase().as_bytes());
        location_hasher.write(&latitude.to_bits().to_le_bytes());
        location_hasher.write(&longitude.to_bits().to_le_bytes());
        let location_id = format!("location-{:016x}", location_hasher.finish());
        let location_name = {
            let city = settings.City.trim();
            let country = settings.Country.trim();
            match (city.is_empty(), country.is_empty()) {
                (false, false) if !city.eq_ignore_ascii_case(country) => {
                    format!("{city}, {country}")
                }
                (false, _) => city.to_string(),
                (true, false) => country.to_string(),
                (true, true) => "Selected location".into(),
            }
        };
        let offset_seconds = find_timezone(&schedule.timezone)
            .map(|tz| {
                tz.from_utc_datetime(&generated_at.naive_utc())
                    .offset()
                    .fix()
                    .local_minus_utc()
            })
            .unwrap_or(0);
        Self {
            schedule_fingerprint,
            location_id,
            location_name,
            timezone: schedule.timezone.clone(),
            civil_date: schedule.date,
            method: Some(method),
            asr_school: Some(settings.AsrSchool),
            high_latitude_rule: Some(settings.HighLatitudeRule),
            adjustments,
            source,
            generated_at,
            rounding: rounding.as_str().to_string(),
            engine_version: Some(ENGINE_VERSION.to_string()),
            resolved_utc_offset_seconds: offset_seconds,
            freshness,
            warnings: Vec::new(),
            latitude,
            longitude,
        }
    }

    pub fn is_import(&self) -> bool {
        self.method.is_none()
    }

    /// Coordinates formatted for display, or `None` when privacy settings hide them.
    pub fn coordinates_for_display(&self, reveal: bool) -> Option<String> {
        reveal.then(|| format!("{:.5}, {:.5}", self.latitude, self.longitude))
    }

    /// The plain-language summary line shown first in the "Why this time?" receipt.
    pub fn summary(&self, prayer: PrayerName, local_time: NaiveDateTime) -> String {
        let time = local_time.format("%H:%M");
        let name = prayer.as_str();
        match &self.source {
            ScheduleSource::LocalCalculated { .. } => {
                let method = self
                    .method
                    .as_ref()
                    .map(|m| m.display_name.as_str())
                    .unwrap_or("the selected method");
                let prayer_adjustments: Vec<&AppliedAdjustment> = self
                    .adjustments
                    .iter()
                    .filter(|a| a.prayer == prayer && a.minutes != 0)
                    .collect();
                let adjustment = if prayer_adjustments.is_empty() {
                    String::new()
                } else {
                    let total: i32 = prayer_adjustments.iter().map(|a| a.minutes).sum();
                    format!(
                        " A {} minute adjustment was applied ({}).",
                        signed(total),
                        prayer_adjustments
                            .iter()
                            .map(|a| a.label.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                format!("{name} {time} — calculated on this device using {method}.{adjustment}")
            }
            ScheduleSource::Provider { provider_id, .. } => {
                format!("{name} {time} — supplied by online provider {provider_id}.")
            }
            ScheduleSource::MosqueImport { mosque_name, .. } => {
                format!("{name} {time} — imported official timetable from {mosque_name}.")
            }
        }
    }

    /// Structured technical details, in display order. `reveal_coordinates` controls whether
    /// precise coordinates appear.
    pub fn technical_details(&self, reveal_coordinates: bool) -> Vec<(String, String)> {
        let offset = self.resolved_utc_offset_seconds;
        let sign = if offset < 0 { '-' } else { '+' };
        let abs = offset.abs();
        let utc_offset = format!("{sign}{:02}:{:02}", abs / 3600, (abs % 3600) / 60);
        let imported = self.is_import();
        let not_applicable = "Not applicable — imported official timetable".to_string();

        let mut rows: Vec<(String, String)> = Vec::new();
        rows.push(("Location".into(), self.location_name.clone()));
        rows.push((
            "Coordinates".into(),
            self.coordinates_for_display(reveal_coordinates)
                .unwrap_or_else(|| "Hidden by privacy setting".into()),
        ));
        rows.push(("Civil date".into(), self.civil_date.to_string()));
        rows.push((
            "Timezone".into(),
            format!("{} (UTC{utc_offset})", self.timezone),
        ));
        if imported {
            rows.push(("Calculation method".into(), not_applicable.clone()));
            rows.push(("Fajr angle".into(), not_applicable.clone()));
            rows.push(("Isha rule".into(), not_applicable.clone()));
            rows.push(("Asr school".into(), not_applicable.clone()));
            rows.push(("High-latitude rule".into(), not_applicable.clone()));
        } else {
            match &self.method {
                Some(method) => {
                    rows.push((
                        "Calculation method".into(),
                        format!("{} ({})", method.display_name, method.key),
                    ));
                    rows.push(("Fajr angle".into(), format!("{}°", method.fajr_angle)));
                    rows.push(("Isha rule".into(), method.isha_rule.clone()));
                    rows.push((
                        "Method source".into(),
                        format!("{} / {}", method.source, method.version),
                    ));
                }
                None => {
                    rows.push(("Calculation method".into(), "Not recorded".into()));
                }
            }
            rows.push((
                "Asr school".into(),
                self.asr_school
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_else(|| "Not recorded".into()),
            ));
            rows.push((
                "High-latitude rule".into(),
                self.high_latitude_rule
                    .map(|r| r.as_str().to_string())
                    .unwrap_or_else(|| "Not recorded".into()),
            ));
        }
        if self.adjustments.is_empty() {
            rows.push(("Adjustments".into(), "None".into()));
        } else {
            for adjustment in &self.adjustments {
                rows.push((
                    "Adjustment".into(),
                    format!(
                        "{}: {} for {} ({:?}{})",
                        adjustment.label,
                        signed(adjustment.minutes),
                        adjustment.prayer.as_str(),
                        adjustment.stage,
                        adjustment
                            .rule_id
                            .as_ref()
                            .map(|id| format!(", rule {id}"))
                            .unwrap_or_default()
                    ),
                ));
            }
        }
        rows.push(("Rounding".into(), self.rounding.clone()));
        rows.push(match &self.source {
            ScheduleSource::LocalCalculated {
                engine_version,
                calculated_at,
            } => (
                "Source".into(),
                format!(
                    "Calculated on device (engine {engine_version}) at {}",
                    calculated_at.to_rfc3339()
                ),
            ),
            ScheduleSource::Provider {
                provider_id,
                retrieved_at,
                provider_schedule_id,
            } => (
                "Source".into(),
                format!(
                    "Online provider {provider_id}, retrieved {} (id {})",
                    retrieved_at.to_rfc3339(),
                    provider_schedule_id.as_deref().unwrap_or("none")
                ),
            ),
            ScheduleSource::MosqueImport {
                import_id,
                mosque_name,
                imported_at,
            } => (
                "Source".into(),
                format!(
                    "Mosque timetable from {mosque_name}, imported {} (import {import_id})",
                    imported_at.to_rfc3339()
                ),
            ),
        });
        rows.push(("Freshness".into(), self.freshness.label().into()));
        if let Some(engine) = &self.engine_version {
            rows.push(("Engine version".into(), engine.clone()));
        }
        rows.push((
            "Warnings".into(),
            if self.warnings.is_empty() {
                "None".into()
            } else {
                self.warnings.join("; ")
            },
        ));
        rows
    }
}

/// One displayed prayer time with its raw and effective representations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScheduleTime {
    pub prayer: PrayerName,
    /// Unrounded UTC result after high-latitude handling but before adjustments.
    pub raw_utc: Option<DateTime<Utc>>,
    /// Effective instant used for display and reminders.
    pub effective_utc: DateTime<Utc>,
    pub effective_local: NaiveDateTime,
}

/// Schedule model shared by receipts, comparisons, cache and playground export.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScheduleModel {
    pub id: String,
    pub civil_date: NaiveDate,
    pub timezone: String,
    pub times: BTreeMap<PrayerName, ScheduleTime>,
    pub receipt: ScheduleReceipt,
}

impl ScheduleModel {
    /// Builds a schedule and receipt from a detailed calculation.
    pub fn from_detailed(
        location_id: &str,
        location_name: &str,
        calc: &DetailedCalculation,
        generated_at: DateTime<Utc>,
        freshness: Freshness,
        extra_adjustments: Vec<AppliedAdjustment>,
    ) -> Self {
        let source = ScheduleSource::LocalCalculated {
            engine_version: calc.engine_version.to_string(),
            calculated_at: generated_at,
        };
        Self::from_detailed_with_source(
            location_id,
            location_name,
            calc,
            generated_at,
            freshness,
            extra_adjustments,
            source,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn from_detailed_with_source(
        location_id: &str,
        location_name: &str,
        calc: &DetailedCalculation,
        generated_at: DateTime<Utc>,
        freshness: Freshness,
        extra_adjustments: Vec<AppliedAdjustment>,
        source: ScheduleSource,
    ) -> Self {
        // Manual adjustments recorded on the calc traces (used when the caller did not pass a
        // complete explicit adjustment breakdown) plus any extra rules.
        let mut adjustments = extra_adjustments;
        for prayer in PrayerName::ALL {
            if let Some(trace) = calc.traces.get(&prayer)
                && trace.adjustments_minutes != 0
            {
                adjustments.push(AppliedAdjustment {
                    rule_id: None,
                    label: "Manual adjustment".into(),
                    prayer,
                    minutes: trace.adjustments_minutes,
                    stage: AdjustmentStage::Global,
                });
            }
        }
        for method_offset in method_adjustments(calc) {
            adjustments.push(method_offset);
        }
        Self::from_detailed_recorded(
            location_id,
            location_name,
            calc,
            generated_at,
            freshness,
            adjustments,
            source,
        )
    }

    /// Builds a schedule from an already-adjusted detailed calculation while recording the
    /// complete, explicit adjustment breakdown (method, global and seasonal stages). The
    /// calculation's effective times are authoritative; the breakdown is provenance.
    #[allow(clippy::too_many_arguments)]
    pub fn from_detailed_recorded(
        location_id: &str,
        location_name: &str,
        calc: &DetailedCalculation,
        generated_at: DateTime<Utc>,
        freshness: Freshness,
        adjustments: Vec<AppliedAdjustment>,
        source: ScheduleSource,
    ) -> Self {
        let warnings: Vec<String> = calc.warnings.iter().map(warning_text).collect();
        let fingerprint = schedule_fingerprint(
            &calc.timezone,
            calc.date,
            calc.latitude,
            calc.longitude,
            calc.method.method,
            calc.school,
            calc.high_latitude_rule,
            calc.rounding,
            &adjustments,
            &source,
        );
        let offset = prayer_engine::advanced::utc_offset_seconds(
            prayer_engine::find_timezone(&calc.timezone).expect("validated timezone"),
            generated_at,
        );
        let receipt = ScheduleReceipt {
            schedule_fingerprint: fingerprint.clone(),
            location_id: location_id.to_string(),
            location_name: location_name.to_string(),
            timezone: calc.timezone.clone(),
            civil_date: calc.date,
            method: Some(MethodSnapshot::from(&calc.method)),
            asr_school: Some(calc.school),
            high_latitude_rule: Some(calc.high_latitude_rule),
            adjustments,
            source,
            generated_at,
            rounding: calc.rounding.as_str().to_string(),
            engine_version: Some(calc.engine_version.to_string()),
            resolved_utc_offset_seconds: offset,
            freshness,
            warnings,
            latitude: calc.latitude,
            longitude: calc.longitude,
        };
        let mut times = BTreeMap::new();
        for (prayer, detail) in &calc.times {
            times.insert(
                *prayer,
                ScheduleTime {
                    prayer: *prayer,
                    raw_utc: Some(detail.raw_utc),
                    effective_utc: detail.effective_utc,
                    effective_local: detail.effective_local,
                },
            );
        }
        Self {
            id: fingerprint.clone(),
            civil_date: calc.date,
            timezone: calc.timezone.clone(),
            times,
            receipt,
        }
    }

    /// Builds an imported schedule. Missing times stay unavailable unless the caller explicitly
    /// provides a labeled fallback.
    #[allow(clippy::too_many_arguments)]
    pub fn from_import(
        location_id: &str,
        location_name: &str,
        timezone: &str,
        civil_date: NaiveDate,
        import_id: &str,
        mosque_name: &str,
        imported_at: DateTime<Utc>,
        latitude: f64,
        longitude: f64,
        times: BTreeMap<PrayerName, ScheduleTime>,
        warnings: Vec<String>,
    ) -> Option<Self> {
        let tz = prayer_engine::find_timezone(timezone)?;
        let offset = prayer_engine::advanced::utc_offset_seconds(tz, imported_at);
        let fingerprint = schedule_fingerprint(
            timezone,
            civil_date,
            latitude,
            longitude,
            prayer_engine::CalculationMethod::MuslimWorldLeague,
            AsrSchool::Standard,
            HighLatitudeRule::None,
            RoundingPolicy::NearestMinute,
            &[],
            &ScheduleSource::MosqueImport {
                import_id: import_id.to_string(),
                mosque_name: mosque_name.to_string(),
                imported_at,
            },
        );
        let receipt = ScheduleReceipt {
            schedule_fingerprint: fingerprint.clone(),
            location_id: location_id.to_string(),
            location_name: location_name.to_string(),
            timezone: timezone.to_string(),
            civil_date,
            method: None,
            asr_school: None,
            high_latitude_rule: None,
            adjustments: Vec::new(),
            source: ScheduleSource::MosqueImport {
                import_id: import_id.to_string(),
                mosque_name: mosque_name.to_string(),
                imported_at,
            },
            generated_at: imported_at,
            rounding: "as_imported".into(),
            engine_version: None,
            resolved_utc_offset_seconds: offset,
            freshness: Freshness::MosqueTimetable,
            warnings,
            latitude,
            longitude,
        };
        Some(Self {
            id: fingerprint,
            civil_date,
            timezone: timezone.to_string(),
            times,
            receipt,
        })
    }

    pub fn get(&self, prayer: PrayerName) -> Option<&ScheduleTime> {
        self.times.get(&prayer)
    }
}

/// Formats a signed minute count (for example `+3` or `-2`).
pub fn signed(minutes: i32) -> String {
    if minutes >= 0 {
        format!("+{minutes}")
    } else {
        minutes.to_string()
    }
}

/// Method-level offsets are part of the method definition; the shipped catalog defines none, so
/// this returns an empty list today but keeps receipts ready for documented nonzero offsets.
fn method_adjustments(_calc: &DetailedCalculation) -> Vec<AppliedAdjustment> {
    Vec::new()
}

/// Human-readable warning used inside receipts.
pub fn warning_text(warning: &CalcWarning) -> String {
    match warning {
        CalcWarning::MiddleOfNightFallback(p) => {
            format!(
                "{}: middle of the night used because no twilight solution exists",
                p.as_str()
            )
        }
        CalcWarning::HighLatitudeBoundaryApplied(p) => {
            format!("{}: high-latitude boundary applied", p.as_str())
        }
        CalcWarning::IshaWrappedToNextDay => {
            "Isha was not after Maghrib; moved to the next day".into()
        }
        CalcWarning::CrossesMidnight(p) => {
            format!("{}: falls on the following civil date", p.as_str())
        }
        CalcWarning::OrderingAnomaly { prayer, before } => {
            format!(
                "{} does not come after {}",
                prayer.as_str(),
                before.as_str()
            )
        }
    }
}

/// Description of a high-latitude decision for receipts/traces.
pub fn boundary_text(decision: BoundaryDecision) -> &'static str {
    match decision {
        BoundaryDecision::AppliedMissingRaw => "applied because no raw solar solution exists",
        BoundaryDecision::AppliedExceedsPortion => {
            "applied because the raw solution exceeded the permitted night portion"
        }
        BoundaryDecision::NotNeeded => {
            "not needed; the raw solution was within the permitted portion"
        }
    }
}

/// Deterministic 64-bit FNV-1a fingerprint over the schedule identity inputs.
#[allow(clippy::too_many_arguments)]
pub fn schedule_fingerprint(
    timezone: &str,
    civil_date: NaiveDate,
    latitude: f64,
    longitude: f64,
    method: prayer_engine::CalculationMethod,
    school: AsrSchool,
    rule: HighLatitudeRule,
    rounding: RoundingPolicy,
    adjustments: &[AppliedAdjustment],
    source: &ScheduleSource,
) -> String {
    let mut hasher = StableHasher::new();
    hasher.write(timezone.to_ascii_lowercase().as_bytes());
    hasher.write(civil_date.to_string().as_bytes());
    hasher.write(&latitude.to_bits().to_le_bytes());
    hasher.write(&longitude.to_bits().to_le_bytes());
    hasher.write(method.as_str().as_bytes());
    hasher.write(school.as_str().as_bytes());
    hasher.write(rule.as_str().as_bytes());
    hasher.write(rounding.as_str().as_bytes());
    for adjustment in adjustments {
        hasher.write(adjustment.label.as_bytes());
        hasher.write(adjustment.prayer.as_str().as_bytes());
        hasher.write(&adjustment.minutes.to_le_bytes());
        if let Some(id) = &adjustment.rule_id {
            hasher.write(id.as_bytes());
        }
    }
    match source {
        ScheduleSource::LocalCalculated { engine_version, .. } => {
            hasher.write(b"local");
            hasher.write(engine_version.as_bytes());
        }
        ScheduleSource::Provider { provider_id, .. } => {
            hasher.write(b"provider");
            hasher.write(provider_id.as_bytes());
        }
        ScheduleSource::MosqueImport {
            import_id,
            mosque_name,
            ..
        } => {
            hasher.write(b"import");
            hasher.write(import_id.as_bytes());
            hasher.write(mosque_name.as_bytes());
        }
    }
    format!("{:016x}", hasher.finish())
}

/// Stable FNV-1a 64-bit hasher (does not depend on process seeds or Rust version).
pub struct StableHasher(u64);

impl Default for StableHasher {
    fn default() -> Self {
        Self::new()
    }
}

impl StableHasher {
    pub fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    pub fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    pub fn finish(&self) -> u64 {
        self.0
    }
}

/// Convenience: build the base request from settings-like values.
pub fn calc_request_from_settings(
    settings: &settings::AppSettings,
    date: NaiveDate,
) -> Option<CalcRequest> {
    let (latitude, longitude) = (settings.Latitude?, settings.Longitude?);
    let mut request = CalcRequest::basic(
        date,
        latitude,
        longitude,
        settings.Timezone.clone(),
        settings.Method,
    );
    request.school = settings.AsrSchool;
    request.high_latitude_rule = settings.HighLatitudeRule;
    for prayer in PrayerName::OBLIGATORY {
        request
            .offsets_minutes
            .insert(prayer, settings.Adjustments.get(prayer));
    }
    Some(request)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use chrono::TimeZone;
    use prayer_engine::{CalculationMethod, calculate_detailed};

    fn date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 19).unwrap()
    }

    #[test]
    fn local_receipt_has_full_provenance_and_summary() {
        let mut req = CalcRequest::basic(
            date(),
            51.5074,
            -0.1278,
            "Europe/London",
            CalculationMethod::MuslimWorldLeague,
        );
        req.offsets_minutes.insert(PrayerName::Fajr, 3);
        let calc = calculate_detailed(&req).unwrap();
        let now = DateTime::parse_from_rfc3339("2026-12-19T06:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let model = ScheduleModel::from_detailed(
            "home",
            "London",
            &calc,
            now,
            Freshness::CalculatedOnDevice,
            vec![],
        );
        assert_eq!(model.receipt.source.kind(), SourceKind::LocalCalculated);
        assert_eq!(model.receipt.freshness, Freshness::CalculatedOnDevice);
        assert!(
            model
                .receipt
                .adjustments
                .iter()
                .any(|a| a.prayer == PrayerName::Fajr && a.minutes == 3)
        );
        let fajr = model.get(PrayerName::Fajr).unwrap();
        let summary = model
            .receipt
            .summary(PrayerName::Fajr, fajr.effective_local);
        assert!(summary.contains("calculated on this device"));
        assert!(summary.contains("+3 minute adjustment"));
        let details = model.receipt.technical_details(false);
        let coords = details.iter().find(|(k, _)| k == "Coordinates").unwrap();
        assert_eq!(coords.1, "Hidden by privacy setting");
        assert!(
            details
                .iter()
                .any(|(k, v)| k == "Engine version" && v == calc.engine_version)
        );
        assert!(details.iter().any(|(k, _)| k == "Timezone"));
    }

    #[test]
    fn import_receipt_displays_not_applicable_for_calculation_fields() {
        let mut times = BTreeMap::new();
        let tz = prayer_engine::find_timezone("Europe/London").unwrap();
        let local = NaiveDate::from_ymd_opt(2026, 3, 1)
            .unwrap()
            .and_hms_opt(5, 30, 0)
            .unwrap();
        let utc = tz
            .from_local_datetime(&local)
            .single()
            .unwrap()
            .with_timezone(&Utc);
        times.insert(
            PrayerName::Fajr,
            ScheduleTime {
                prayer: PrayerName::Fajr,
                raw_utc: None,
                effective_utc: utc,
                effective_local: local,
            },
        );
        let now = DateTime::parse_from_rfc3339("2026-02-20T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let model = ScheduleModel::from_import(
            "loc",
            "London",
            "Europe/London",
            local.date(),
            "imp-1",
            "Central Mosque",
            now,
            51.5,
            -0.1,
            times,
            vec![],
        )
        .unwrap();
        let text = model.receipt.technical_details(true);
        for key in [
            "Calculation method",
            "Fajr angle",
            "Isha rule",
            "Asr school",
            "High-latitude rule",
        ] {
            let value = &text.iter().find(|(k, _)| k == key).unwrap().1;
            assert!(value.contains("Not applicable"), "{key}: {value}");
        }
        assert!(
            model
                .receipt
                .summary(PrayerName::Fajr, local)
                .contains("imported official timetable")
        );
        assert_eq!(model.receipt.freshness, Freshness::MosqueTimetable);
        assert!(model.get(PrayerName::Dhuhr).is_none());
    }

    #[test]
    fn freshness_labels_are_distinct() {
        assert_eq!(Freshness::Online.label(), "Online");
        assert_eq!(Freshness::Cached.label(), "Cached");
        assert_eq!(
            Freshness::CalculatedOnDevice.label(),
            "Calculated on device"
        );
        assert_eq!(Freshness::MosqueTimetable.label(), "Mosque timetable");
    }

    #[test]
    fn display_schedule_receipt_reflects_source_freshness_and_additions() {
        let mut settings = settings::AppSettings::default();
        settings.City = "London".into();
        settings.Country = "United Kingdom".into();
        settings.Latitude = Some(51.5074);
        settings.Longitude = Some(-0.1278);
        settings.Timezone = "Europe/London".into();
        settings.Adjustments.Fajr = 4;
        let generated = DateTime::parse_from_rfc3339("2026-12-19T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut times = BTreeMap::new();
        let fajr = date().and_hms_opt(6, 2, 0).unwrap();
        times.insert(PrayerName::Fajr, fajr);

        let mut schedule = DailySchedule::new(
            date(),
            "Europe/London",
            times.clone(),
            ScheduleOrigin::OfflineCalculation,
            false,
            generated,
        );
        let receipt = ScheduleReceipt::from_display_schedule(&settings, &schedule, generated);
        assert_eq!(receipt.freshness, Freshness::CalculatedOnDevice);
        assert_eq!(receipt.location_name, "London, United Kingdom");
        assert_eq!(receipt.method.as_ref().unwrap().key, "muslim_world_league");
        assert_eq!(receipt.resolved_utc_offset_seconds, 0);
        assert_eq!(receipt.adjustments.len(), 1);
        assert_eq!(receipt.adjustments[0].minutes, 4);
        assert_eq!(receipt.adjustments[0].prayer, PrayerName::Fajr);
        assert!(
            receipt
                .summary(PrayerName::Fajr, fajr)
                .contains("+4 minute adjustment")
        );
        let details = receipt.technical_details(false);
        assert!(
            details
                .iter()
                .any(|(k, v)| k == "Calculation method" && v.contains("Muslim World League"))
        );
        assert_eq!(
            details.iter().find(|(k, _)| k == "Coordinates").unwrap().1,
            "Hidden by privacy setting"
        );
        assert_eq!(
            details.iter().find(|(k, _)| k == "Freshness").unwrap().1,
            "Calculated on device"
        );

        // Cached online data must be labelled Cached, never Online.
        schedule.origin = ScheduleOrigin::OnlineProvider;
        schedule.from_cache = true;
        let cached = ScheduleReceipt::from_display_schedule(&settings, &schedule, generated);
        assert_eq!(cached.freshness, Freshness::Cached);
        assert_eq!(cached.source.kind(), SourceKind::Provider);
        assert!(
            cached
                .summary(PrayerName::Fajr, fajr)
                .contains("online provider")
        );
        schedule.from_cache = false;
        let online = ScheduleReceipt::from_display_schedule(&settings, &schedule, generated);
        assert_eq!(online.freshness, Freshness::Online);
        assert_ne!(online.schedule_fingerprint, receipt.schedule_fingerprint);
    }

    #[test]
    fn fingerprint_is_deterministic_and_sensitive() {
        let req = CalcRequest::basic(
            date(),
            51.5,
            -0.1,
            "Europe/London",
            CalculationMethod::MuslimWorldLeague,
        );
        let calc = calculate_detailed(&req).unwrap();
        let now = DateTime::<Utc>::UNIX_EPOCH;
        let a = ScheduleModel::from_detailed(
            "l",
            "L",
            &calc,
            now,
            Freshness::CalculatedOnDevice,
            vec![],
        );
        let b = ScheduleModel::from_detailed(
            "l",
            "L",
            &calc,
            now,
            Freshness::CalculatedOnDevice,
            vec![],
        );
        assert_eq!(
            a.receipt.schedule_fingerprint,
            b.receipt.schedule_fingerprint
        );
        let mut req2 = req.clone();
        req2.offsets_minutes.insert(PrayerName::Fajr, 1);
        let calc2 = calculate_detailed(&req2).unwrap();
        let c = ScheduleModel::from_detailed(
            "l",
            "L",
            &calc2,
            now,
            Freshness::CalculatedOnDevice,
            vec![],
        );
        assert_ne!(
            a.receipt.schedule_fingerprint,
            c.receipt.schedule_fingerprint
        );
    }
}
