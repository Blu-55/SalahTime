//! Explainable calculation layer: method metadata, detailed traces, high-latitude boundaries,
//! adjustments, rounding and structured failures.
//!
//! The original `calculate` remains untouched for schedule parity. This module repeats the same
//! documented solar equations while retaining raw values and every decision, so every displayed
//! schedule can carry a receipt.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc};

use crate::method::MethodCatalog;
use crate::types::{AsrSchool, CalculationMethod, HighLatitudeRule, PrayerName};
use crate::tz::{self, Tz};

/// Version recorded in receipts and cache fingerprints for this detailed engine.
pub const ENGINE_VERSION: &str = concat!("prayer-engine-", env!("CARGO_PKG_VERSION"), "+detail1");

const SUN_ANGLE: f64 = 0.833;

/// How the Isha time is derived.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IshaRule {
    /// Depression angle below the horizon.
    Angle(f64),
    /// Fixed interval after Maghrib.
    IntervalMinutes { normal: u16, ramadan: Option<u16> },
}

/// Complete documented definition of one calculation method.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MethodSpec {
    pub method: CalculationMethod,
    pub key: &'static str,
    pub display_name: &'static str,
    pub fajr_angle: f64,
    pub isha: IshaRule,
    pub source: &'static str,
    pub version: &'static str,
}

impl MethodSpec {
    /// The Isha angle when angle-based.
    pub fn isha_angle(&self) -> Option<f64> {
        match self.isha {
            IshaRule::Angle(a) => Some(a),
            IshaRule::IntervalMinutes { .. } => None,
        }
    }

    pub fn isha_interval_minutes(&self) -> Option<u16> {
        match self.isha {
            IshaRule::Angle(_) => None,
            IshaRule::IntervalMinutes { normal, .. } => Some(normal),
        }
    }

    /// Validates the numeric parameters (angles in (0, 30], intervals in (0, 180]).
    pub fn validate(&self) -> Result<(), String> {
        if !self.fajr_angle.is_finite() || self.fajr_angle <= 0.0 || self.fajr_angle > 30.0 {
            return Err(format!("{}: invalid Fajr angle", self.key));
        }
        match self.isha {
            IshaRule::Angle(a) if !a.is_finite() || a <= 0.0 || a > 30.0 => {
                Err(format!("{}: invalid Isha angle", self.key))
            }
            IshaRule::IntervalMinutes { normal, ramadan } => {
                if normal == 0 || normal > 180 {
                    return Err(format!("{}: invalid Isha interval", self.key));
                }
                if ramadan.is_some_and(|r| r == 0 || r > 180) {
                    return Err(format!("{}: invalid Ramadan Isha interval", self.key));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// AlAdhan-compatible legacy parameters for this method.
    pub fn parameters(&self) -> crate::MethodParameters {
        let legacy = MethodCatalog::get(self.method);
        crate::MethodParameters {
            aladhan_id: legacy.aladhan_id,
            fajr_angle: self.fajr_angle,
            isha_angle: self.isha_angle().unwrap_or(0.0),
            isha_interval_minutes: i32::from(self.isha_interval_minutes().unwrap_or(0)),
        }
    }
}

macro_rules! spec {
    ($method:ident, $key:literal, $name:literal, $fajr:literal, $isha:expr, $source:expr) => {
        MethodSpec {
            method: CalculationMethod::$method,
            key: $key,
            display_name: $name,
            fajr_angle: $fajr,
            isha: $isha,
            source: $source,
            version: "aladhan-method-catalog+spec1",
        }
    };
}

const MWL_SOURCE: &str = "Muslim World League (18°, 17°)";
const EGYPT_SOURCE: &str = "Egyptian General Authority of Survey (19.5°, 17.5°)";
const KARACHI_SOURCE: &str = "University of Islamic Sciences, Karachi (18°, 18°)";
const UMM_SOURCE: &str = "Umm Al-Qura University, Makkah (18.5°, 90 min after Maghrib)";
const ISNA_SOURCE: &str = "Islamic Society of North America (15°, 15°)";
const GULF_SOURCE: &str = "Gulf Region (19.5°, 90 min after Maghrib)";
const KUWAIT_SOURCE: &str = "Kuwait (18°, 17.5°)";
const QATAR_SOURCE: &str = "Qatar (18°, 90 min after Maghrib)";
const SINGAPORE_SOURCE: &str = "Majlis Ugama Islam Singapura (20°, 18°)";
const TURKEY_SOURCE: &str = "Diyanet İşleri Başkanlığı (18°, 17°)";
const FRANCE_SOURCE: &str = "Union des Organisations Islamiques de France (12°, 12°)";
const DUBAI_SOURCE: &str = "Dubai (18.2°, 18.2°)";
const JAKIM_SOURCE: &str = "Department of Islamic Development Malaysia (20°, 18°)";
const TUNISIA_SOURCE: &str = "Tunisia (18°, 18°)";
const ALGERIA_SOURCE: &str = "Algeria (18°, 17°)";
const INDONESIA_SOURCE: &str = "Kementerian Agama Republik Indonesia (20°, 18°)";
const MOROCCO_SOURCE: &str = "Morocco (19°, 17°)";
const JORDAN_SOURCE: &str = "Jordan (18°, 18°)";
const PORTUGAL_SOURCE: &str = "Portugal (18°, 17°)";

/// Full method specification. Parameters match the shipped [`MethodCatalog`].
pub fn method_spec(method: CalculationMethod) -> MethodSpec {
    match method {
        CalculationMethod::MuslimWorldLeague => spec!(
            MuslimWorldLeague,
            "muslim_world_league",
            "Muslim World League",
            18.0,
            IshaRule::Angle(17.0),
            MWL_SOURCE
        ),
        CalculationMethod::Egyptian => spec!(
            Egyptian,
            "egyptian",
            "Egyptian General Authority of Survey",
            19.5,
            IshaRule::Angle(17.5),
            EGYPT_SOURCE
        ),
        CalculationMethod::Karachi => spec!(
            Karachi,
            "karachi",
            "University of Islamic Sciences, Karachi",
            18.0,
            IshaRule::Angle(18.0),
            KARACHI_SOURCE
        ),
        CalculationMethod::UmmAlQura => spec!(
            UmmAlQura,
            "umm_al_qura",
            "Umm Al-Qura University, Makkah",
            18.5,
            IshaRule::IntervalMinutes {
                normal: 90,
                ramadan: Some(120)
            },
            UMM_SOURCE
        ),
        CalculationMethod::Isna => spec!(
            Isna,
            "isna",
            "Islamic Society of North America",
            15.0,
            IshaRule::Angle(15.0),
            ISNA_SOURCE
        ),
        CalculationMethod::Gulf => spec!(
            Gulf,
            "gulf",
            "Gulf Region",
            19.5,
            IshaRule::IntervalMinutes {
                normal: 90,
                ramadan: None
            },
            GULF_SOURCE
        ),
        CalculationMethod::Kuwait => spec!(
            Kuwait,
            "kuwait",
            "Kuwait",
            18.0,
            IshaRule::Angle(17.5),
            KUWAIT_SOURCE
        ),
        CalculationMethod::Qatar => spec!(
            Qatar,
            "qatar",
            "Qatar",
            18.0,
            IshaRule::IntervalMinutes {
                normal: 90,
                ramadan: None
            },
            QATAR_SOURCE
        ),
        CalculationMethod::Singapore => spec!(
            Singapore,
            "singapore",
            "Singapore (MUIS)",
            20.0,
            IshaRule::Angle(18.0),
            SINGAPORE_SOURCE
        ),
        CalculationMethod::Turkey => spec!(
            Turkey,
            "turkey",
            "Turkey (Diyanet)",
            18.0,
            IshaRule::Angle(17.0),
            TURKEY_SOURCE
        ),
        CalculationMethod::France => spec!(
            France,
            "france",
            "France (UOIF)",
            12.0,
            IshaRule::Angle(12.0),
            FRANCE_SOURCE
        ),
        CalculationMethod::Dubai => spec!(
            Dubai,
            "dubai",
            "Dubai",
            18.2,
            IshaRule::Angle(18.2),
            DUBAI_SOURCE
        ),
        CalculationMethod::Jakim => spec!(
            Jakim,
            "jakim",
            "Malaysia (JAKIM)",
            20.0,
            IshaRule::Angle(18.0),
            JAKIM_SOURCE
        ),
        CalculationMethod::Tunisia => spec!(
            Tunisia,
            "tunisia",
            "Tunisia",
            18.0,
            IshaRule::Angle(18.0),
            TUNISIA_SOURCE
        ),
        CalculationMethod::Algeria => spec!(
            Algeria,
            "algeria",
            "Algeria",
            18.0,
            IshaRule::Angle(17.0),
            ALGERIA_SOURCE
        ),
        CalculationMethod::Indonesia => spec!(
            Indonesia,
            "indonesia",
            "Indonesia (Kemenag)",
            20.0,
            IshaRule::Angle(18.0),
            INDONESIA_SOURCE
        ),
        CalculationMethod::Morocco => spec!(
            Morocco,
            "morocco",
            "Morocco",
            19.0,
            IshaRule::Angle(17.0),
            MOROCCO_SOURCE
        ),
        CalculationMethod::Jordan => spec!(
            Jordan,
            "jordan",
            "Jordan",
            18.0,
            IshaRule::Angle(18.0),
            JORDAN_SOURCE
        ),
        CalculationMethod::Portugal => spec!(
            Portugal,
            "portugal",
            "Portugal",
            18.0,
            IshaRule::Angle(17.0),
            PORTUGAL_SOURCE
        ),
    }
}

/// Every supported method with its full specification.
pub fn all_method_specs() -> Vec<MethodSpec> {
    CalculationMethod::ALL
        .into_iter()
        .map(method_spec)
        .collect()
}

/// Rounding applied to adjusted instants before display and notification planning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RoundingPolicy {
    /// Round to the nearest minute, half a minute rounds up (shipped behaviour).
    #[default]
    NearestMinute,
    /// Drop seconds (floor to the minute).
    TruncateMinute,
}

impl RoundingPolicy {
    pub const fn as_str(self) -> &'static str {
        match self {
            RoundingPolicy::NearestMinute => "nearest_minute_half_up",
            RoundingPolicy::TruncateMinute => "truncate_minute",
        }
    }
}

/// Structured calculation failures; never replaced with an invented time.
#[derive(Clone, Debug, PartialEq)]
pub enum CalcError {
    InvalidCoordinates { latitude: f64, longitude: f64 },
    InvalidTimezone(String),
    InvalidMethod(String),
    NoSolarSolution { sunrise: bool, sunset: bool },
    UnresolvedPrayer(PrayerName),
}

impl CalcError {
    pub fn code(&self) -> &'static str {
        match self {
            CalcError::InvalidCoordinates { .. } => "invalid_coordinates",
            CalcError::InvalidTimezone(_) => "invalid_timezone",
            CalcError::InvalidMethod(_) => "invalid_method",
            CalcError::NoSolarSolution { .. } => "no_solar_solution",
            CalcError::UnresolvedPrayer(_) => "unresolved_prayer",
        }
    }
}

/// Request for one detailed calculation.
#[derive(Clone, Debug)]
pub struct CalcRequest {
    pub date: NaiveDate,
    pub latitude: f64,
    pub longitude: f64,
    /// IANA name (or Windows zone id resolved by the timezone layer).
    pub timezone: String,
    pub method: CalculationMethod,
    pub school: AsrSchool,
    pub high_latitude_rule: HighLatitudeRule,
    /// Adjustments applied after calculation and high-latitude rules (minutes).
    pub offsets_minutes: BTreeMap<PrayerName, i32>,
    pub rounding: RoundingPolicy,
}

impl CalcRequest {
    pub fn basic(
        date: NaiveDate,
        latitude: f64,
        longitude: f64,
        timezone: impl Into<String>,
        method: CalculationMethod,
    ) -> Self {
        Self {
            date,
            latitude,
            longitude,
            timezone: timezone.into(),
            method,
            school: AsrSchool::Standard,
            high_latitude_rule: HighLatitudeRule::None,
            offsets_minutes: BTreeMap::new(),
            rounding: RoundingPolicy::NearestMinute,
        }
    }
}

/// Why a high-latitude boundary was or was not applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundaryDecision {
    AppliedMissingRaw,
    AppliedExceedsPortion,
    NotNeeded,
}

impl BoundaryDecision {
    pub const fn as_str(self) -> &'static str {
        match self {
            BoundaryDecision::AppliedMissingRaw => "applied_no_raw_solution",
            BoundaryDecision::AppliedExceedsPortion => "applied_exceeded_portion",
            BoundaryDecision::NotNeeded => "not_needed",
        }
    }
}

/// Trace of the high-latitude portion calculation for one prayer.
#[derive(Clone, Debug, PartialEq)]
pub struct HighLatitudeTrace {
    pub rule: HighLatitudeRule,
    pub portion: f64,
    pub night_start_utc_hours: f64,
    pub night_end_utc_hours: f64,
    pub night_minutes: f64,
    pub boundary_utc_hours: f64,
    pub boundary_utc: DateTime<Utc>,
    pub decision: BoundaryDecision,
    pub applied: bool,
}

/// Where a raw prayer value came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawSolution {
    SolarAngle,
    IntervalAfterMaghrib,
    HighLatitudeBoundary,
    MiddleOfNightFallback,
}

impl RawSolution {
    pub const fn as_str(self) -> &'static str {
        match self {
            RawSolution::SolarAngle => "solar_angle",
            RawSolution::IntervalAfterMaghrib => "interval_after_maghrib",
            RawSolution::HighLatitudeBoundary => "high_latitude_boundary",
            RawSolution::MiddleOfNightFallback => "middle_of_night_fallback",
        }
    }
}

/// Complete trace for one prayer.
#[derive(Clone, Debug, PartialEq)]
pub struct PrayerTrace {
    pub prayer: PrayerName,
    /// Original solar solution in UTC hours from `date 00:00 UTC`, when one exists.
    pub raw_utc_hours: Option<f64>,
    pub raw_solution: RawSolution,
    pub high_latitude: Option<HighLatitudeTrace>,
    /// Value selected before manual adjustments, in UTC hours.
    pub selected_utc_hours: f64,
    pub adjustments_minutes: i32,
    pub adjusted_utc: DateTime<Utc>,
    pub rounded_utc: DateTime<Utc>,
    pub rounded_local: NaiveDateTime,
}

/// One calculated prayer instant in all representations needed by a receipt.
#[derive(Clone, Debug, PartialEq)]
pub struct PrayerTimeDetail {
    pub prayer: PrayerName,
    /// Unrounded instant after high-latitude handling and before manual adjustments.
    pub raw_utc: DateTime<Utc>,
    /// Instant after adjustments and before rounding.
    pub adjusted_utc: DateTime<Utc>,
    /// Effective instant used for display and reminders.
    pub effective_utc: DateTime<Utc>,
    pub effective_local: NaiveDateTime,
}

/// Non-fatal findings about a calculated schedule.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CalcWarning {
    /// The rule was `None` and a raw twilight solution was missing, so the middle of the night
    /// was used (existing high-latitude behaviour).
    MiddleOfNightFallback(PrayerName),
    /// The high-latitude rule supplied the value because the raw angle solution was missing or
    /// its separation exceeded the permitted portion of the night.
    HighLatitudeBoundaryApplied(PrayerName),
    /// Isha was not after Maghrib, so it was moved to the following day.
    IshaWrappedToNextDay,
    /// Effective local date differs from the requested civil date.
    CrossesMidnight(PrayerName),
    /// Prayer times are not in the usual order.
    OrderingAnomaly {
        prayer: PrayerName,
        before: PrayerName,
    },
}

impl CalcWarning {
    pub fn code(&self) -> String {
        match self {
            CalcWarning::MiddleOfNightFallback(p) => {
                format!("middle_of_night_fallback:{}", p.as_str())
            }
            CalcWarning::HighLatitudeBoundaryApplied(p) => {
                format!("high_latitude_boundary:{}", p.as_str())
            }
            CalcWarning::IshaWrappedToNextDay => "isha_wrapped_to_next_day".into(),
            CalcWarning::CrossesMidnight(p) => format!("crosses_midnight:{}", p.as_str()),
            CalcWarning::OrderingAnomaly { prayer, before } => {
                format!("ordering_anomaly:{}:{}", prayer.as_str(), before.as_str())
            }
        }
    }
}

/// Result of a detailed calculation.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailedCalculation {
    pub date: NaiveDate,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: String,
    pub method: MethodSpec,
    pub school: AsrSchool,
    pub high_latitude_rule: HighLatitudeRule,
    pub rounding: RoundingPolicy,
    pub times: BTreeMap<PrayerName, PrayerTimeDetail>,
    pub traces: BTreeMap<PrayerName, PrayerTrace>,
    pub warnings: Vec<CalcWarning>,
    pub engine_version: &'static str,
}

impl DetailedCalculation {
    pub fn get(&self, prayer: PrayerName) -> Option<&PrayerTimeDetail> {
        self.times.get(&prayer)
    }
}

/// Calculates one schedule with a complete trace.
pub fn calculate_detailed(request: &CalcRequest) -> Result<DetailedCalculation, CalcError> {
    let lat = request.latitude;
    let lon = request.longitude;
    if !lat.is_finite()
        || !lon.is_finite()
        || !(-90.0..=90.0).contains(&lat)
        || !(-180.0..=180.0).contains(&lon)
    {
        return Err(CalcError::InvalidCoordinates {
            latitude: lat,
            longitude: lon,
        });
    }
    let tz = tz::find(&request.timezone)
        .ok_or_else(|| CalcError::InvalidTimezone(request.timezone.clone()))?;
    let spec = method_spec(request.method);
    spec.validate().map_err(CalcError::InvalidMethod)?;

    let solar = solar_hours(request.date, lat, lon, &spec, request.school)?;

    let mut warnings: Vec<CalcWarning> = Vec::new();
    let mut traces: BTreeMap<PrayerName, PrayerTrace> = BTreeMap::new();
    let mut instants: BTreeMap<PrayerName, DateTime<Utc>> = BTreeMap::new();

    let hours_to_utc = |hours: f64| -> DateTime<Utc> {
        let millis = (hours * 3_600_000.0).round() as i64;
        Utc.from_utc_datetime(&request.date.and_time(chrono::NaiveTime::MIN))
            + Duration::milliseconds(millis)
    };

    // Sunrise, Dhuhr, Asr and Maghrib are direct solutions.
    let fixed = [
        (PrayerName::Sunrise, solar.sunrise, RawSolution::SolarAngle),
        (PrayerName::Dhuhr, solar.dhuhr, RawSolution::SolarAngle),
        (PrayerName::Asr, solar.asr, RawSolution::SolarAngle),
        (PrayerName::Maghrib, solar.maghrib, RawSolution::SolarAngle),
    ];
    for (prayer, hours, solution) in fixed {
        instants.insert(prayer, hours_to_utc(hours));
        traces.insert(
            prayer,
            PrayerTrace {
                prayer,
                raw_utc_hours: Some(hours),
                raw_solution: solution,
                high_latitude: None,
                selected_utc_hours: hours,
                adjustments_minutes: 0,
                adjusted_utc: hours_to_utc(hours),
                rounded_utc: hours_to_utc(hours),
                rounded_local: hours_to_utc(hours).naive_utc(),
            },
        );
    }

    // Night length in hours between sunset and the next sunrise (same convention as the shipped
    // calculator, kept for parity).
    let night_hours = solar.sunrise + 24.0 - solar.maghrib;

    // Fajr.
    let (fajr_hours, fajr_trace) = resolve_twilight(
        PrayerName::Fajr,
        solar.fajr,
        solar.sunrise,
        solar.maghrib,
        night_hours,
        request.high_latitude_rule,
        spec.fajr_angle,
        &mut warnings,
        &hours_to_utc,
    )?;
    instants.insert(PrayerName::Fajr, hours_to_utc(fajr_hours));
    traces.insert(PrayerName::Fajr, fajr_trace);

    // Isha.
    let (isha_hours, isha_trace) = match spec.isha {
        IshaRule::IntervalMinutes { normal, .. } => {
            let hours = solar.maghrib + f64::from(normal) / 60.0;
            let trace = PrayerTrace {
                prayer: PrayerName::Isha,
                raw_utc_hours: Some(hours),
                raw_solution: RawSolution::IntervalAfterMaghrib,
                high_latitude: None,
                selected_utc_hours: hours,
                adjustments_minutes: 0,
                adjusted_utc: hours_to_utc(hours),
                rounded_utc: hours_to_utc(hours),
                rounded_local: hours_to_utc(hours).naive_utc(),
            };
            (hours, trace)
        }
        IshaRule::Angle(angle) => resolve_twilight(
            PrayerName::Isha,
            solar.isha,
            solar.sunrise,
            solar.maghrib,
            night_hours,
            request.high_latitude_rule,
            angle,
            &mut warnings,
            &hours_to_utc,
        )?,
    };
    instants.insert(PrayerName::Isha, hours_to_utc(isha_hours));
    traces.insert(PrayerName::Isha, isha_trace);

    // Isha at or before Maghrib belongs to the next day (matches DailyPrayerService).
    if instants[&PrayerName::Isha] <= instants[&PrayerName::Maghrib] {
        let wrapped = instants[&PrayerName::Isha] + Duration::days(1);
        instants.insert(PrayerName::Isha, wrapped);
        warnings.push(CalcWarning::IshaWrappedToNextDay);
        if let Some(trace) = traces.get_mut(&PrayerName::Isha) {
            trace.selected_utc_hours += 24.0;
            trace.adjusted_utc += Duration::days(1);
        }
    }

    // Apply adjustments and rounding.
    let mut times: BTreeMap<PrayerName, PrayerTimeDetail> = BTreeMap::new();
    for prayer in PrayerName::ALL {
        let mut adjusted = instants[&prayer];
        let offset = if prayer == PrayerName::Sunrise {
            0
        } else {
            request.offsets_minutes.get(&prayer).copied().unwrap_or(0)
        };
        adjusted += Duration::minutes(i64::from(offset));
        let effective = round_instant(adjusted, request.rounding);
        let local = local_of(tz, effective);
        if local.date() != request.date && prayer != PrayerName::Sunrise {
            warnings.push(CalcWarning::CrossesMidnight(prayer));
        }
        if let Some(trace) = traces.get_mut(&prayer) {
            trace.adjustments_minutes = offset;
            trace.adjusted_utc = adjusted;
            trace.rounded_utc = effective;
            trace.rounded_local = local;
        }
        times.insert(
            prayer,
            PrayerTimeDetail {
                prayer,
                raw_utc: instants[&prayer],
                adjusted_utc: adjusted,
                effective_utc: effective,
                effective_local: local,
            },
        );
    }

    // Ordering diagnostics. Extreme/high-latitude schedules may legitimately violate the usual
    // order; they are reported, not silently forced.
    let order = [
        PrayerName::Fajr,
        PrayerName::Sunrise,
        PrayerName::Dhuhr,
        PrayerName::Asr,
        PrayerName::Maghrib,
        PrayerName::Isha,
    ];
    for pair in order.windows(2) {
        let (first, second) = (pair[0], pair[1]);
        if times[&first].effective_utc > times[&second].effective_utc {
            warnings.push(CalcWarning::OrderingAnomaly {
                prayer: second,
                before: first,
            });
        }
    }
    if times[&PrayerName::Maghrib].effective_utc <= times[&PrayerName::Dhuhr].effective_utc {
        warnings.push(CalcWarning::OrderingAnomaly {
            prayer: PrayerName::Maghrib,
            before: PrayerName::Dhuhr,
        });
    }

    Ok(DetailedCalculation {
        date: request.date,
        latitude: lat,
        longitude: lon,
        timezone: request.timezone.clone(),
        method: spec,
        school: request.school,
        high_latitude_rule: request.high_latitude_rule,
        rounding: request.rounding,
        times,
        traces,
        warnings: dedup_warnings(warnings),
        engine_version: ENGINE_VERSION,
    })
}

fn dedup_warnings(mut warnings: Vec<CalcWarning>) -> Vec<CalcWarning> {
    warnings.sort();
    warnings.dedup();
    warnings
}

fn round_instant(instant: DateTime<Utc>, policy: RoundingPolicy) -> DateTime<Utc> {
    let ms = instant.timestamp_millis();
    let minute = 60_000;
    let rounded = match policy {
        RoundingPolicy::NearestMinute => (ms + 30_000).div_euclid(minute) * minute,
        RoundingPolicy::TruncateMinute => ms.div_euclid(minute) * minute,
    };
    Utc.timestamp_millis_opt(rounded)
        .single()
        .unwrap_or(instant)
}

fn local_of(tz: Tz, instant: DateTime<Utc>) -> NaiveDateTime {
    tz.from_utc_datetime(&instant.naive_utc()).naive_local()
}

#[allow(clippy::too_many_arguments)]
fn resolve_twilight(
    prayer: PrayerName,
    raw: Option<f64>,
    sunrise: f64,
    sunset: f64,
    night_hours: f64,
    rule: HighLatitudeRule,
    angle: f64,
    warnings: &mut Vec<CalcWarning>,
    hours_to_utc: &impl Fn(f64) -> DateTime<Utc>,
) -> Result<(f64, PrayerTrace), CalcError> {
    // Portion of the night for this prayer. `None` when the rule supplies no portion.
    let portion: Option<f64> = match rule {
        HighLatitudeRule::None => None,
        HighLatitudeRule::MiddleOfNight => Some(0.5),
        HighLatitudeRule::OneSeventh => Some(1.0 / 7.0),
        HighLatitudeRule::AngleBased => Some(angle / 60.0),
    };
    let is_fajr = prayer == PrayerName::Fajr;
    let boundary_for = |portion: f64| -> f64 {
        if is_fajr {
            sunrise - portion * night_hours
        } else {
            sunset + portion * night_hours
        }
    };

    let mut trace = PrayerTrace {
        prayer,
        raw_utc_hours: raw,
        raw_solution: RawSolution::SolarAngle,
        high_latitude: portion.map(|portion| {
            let boundary = boundary_for(portion);
            HighLatitudeTrace {
                rule,
                portion,
                night_start_utc_hours: sunset,
                night_end_utc_hours: sunrise + 24.0,
                night_minutes: night_hours * 60.0,
                boundary_utc_hours: boundary,
                boundary_utc: hours_to_utc(boundary),
                decision: BoundaryDecision::NotNeeded,
                applied: false,
            }
        }),
        selected_utc_hours: raw.unwrap_or(0.0),
        adjustments_minutes: 0,
        adjusted_utc: hours_to_utc(0.0),
        rounded_utc: hours_to_utc(0.0),
        rounded_local: hours_to_utc(0.0).naive_utc(),
    };

    let exceeds = |raw_hours: f64, portion: f64| -> bool {
        if is_fajr {
            sunrise - raw_hours > portion * night_hours
        } else {
            raw_hours - sunset > portion * night_hours
        }
    };

    let selected: Option<f64> = match (raw, portion) {
        (Some(raw_hours), Some(portion)) => {
            let boundary = boundary_for(portion);
            if exceeds(raw_hours, portion) {
                if let Some(hl) = trace.high_latitude.as_mut() {
                    hl.decision = BoundaryDecision::AppliedExceedsPortion;
                    hl.applied = true;
                }
                warnings.push(CalcWarning::HighLatitudeBoundaryApplied(prayer));
                trace.raw_solution = RawSolution::HighLatitudeBoundary;
                trace.selected_utc_hours = boundary;
                Some(boundary)
            } else {
                trace.selected_utc_hours = raw_hours;
                Some(raw_hours)
            }
        }
        (None, Some(portion)) => {
            let boundary = boundary_for(portion);
            if let Some(hl) = trace.high_latitude.as_mut() {
                hl.decision = BoundaryDecision::AppliedMissingRaw;
                hl.applied = true;
            }
            warnings.push(CalcWarning::HighLatitudeBoundaryApplied(prayer));
            trace.raw_solution = RawSolution::HighLatitudeBoundary;
            trace.selected_utc_hours = boundary;
            Some(boundary)
        }
        (Some(raw_hours), None) => {
            trace.selected_utc_hours = raw_hours;
            Some(raw_hours)
        }
        (None, None) => {
            // Existing behaviour (D-18): without a high-latitude rule a missing twilight solution
            // falls back to the middle of the night.
            let boundary = sunrise - 0.5 * night_hours; // Fajr or Isha both use middle
            let boundary = if is_fajr {
                boundary
            } else {
                sunset + 0.5 * night_hours
            };
            warnings.push(CalcWarning::MiddleOfNightFallback(prayer));
            trace.raw_solution = RawSolution::MiddleOfNightFallback;
            trace.selected_utc_hours = boundary;
            Some(boundary)
        }
    };

    let selected = selected.ok_or(CalcError::UnresolvedPrayer(prayer))?;
    trace.adjusted_utc = hours_to_utc(selected);
    trace.rounded_utc = hours_to_utc(selected);
    trace.rounded_local = hours_to_utc(selected).naive_utc();
    Ok((selected, trace))
}

struct SolarHours {
    fajr: Option<f64>,
    sunrise: f64,
    dhuhr: f64,
    asr: f64,
    maghrib: f64,
    isha: Option<f64>,
}

fn solar_hours(
    date: NaiveDate,
    latitude: f64,
    longitude: f64,
    spec: &MethodSpec,
    school: AsrSchool,
) -> Result<SolarHours, CalcError> {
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
    let dhuhr = 12.0 - longitude / 15.0 - eqt;

    let sun_time = |angle: f64, direction: f64| -> Option<f64> {
        let cos_h = (-sin_deg(angle) - sin_deg(decl) * sin_deg(latitude))
            / (cos_deg(decl) * cos_deg(latitude));
        if !(-1.0..=1.0).contains(&cos_h) {
            return None;
        }
        Some(dhuhr + direction * acos_deg(cos_h) / 15.0)
    };

    let sunrise = sun_time(SUN_ANGLE, -1.0);
    let sunset = sun_time(SUN_ANGLE, 1.0);
    let (sunrise, sunset) = match (sunrise, sunset) {
        (Some(r), Some(s)) => (r, s),
        (r, s) => {
            return Err(CalcError::NoSolarSolution {
                sunrise: r.is_none(),
                sunset: s.is_none(),
            });
        }
    };

    let shadow = match school {
        AsrSchool::Hanafi => 2.0,
        AsrSchool::Standard => 1.0,
    };
    let asr_angle = atan_deg(1.0 / (shadow + tan_deg((latitude - decl).abs())));
    let cos_asr = (sin_deg(asr_angle) - sin_deg(decl) * sin_deg(latitude))
        / (cos_deg(decl) * cos_deg(latitude));
    if !(-1.0..=1.0).contains(&cos_asr) {
        return Err(CalcError::NoSolarSolution {
            sunrise: false,
            sunset: false,
        });
    }
    let asr = dhuhr + acos_deg(cos_asr) / 15.0;
    let fajr = sun_time(spec.fajr_angle, -1.0);
    let isha = match spec.isha {
        IshaRule::Angle(a) => sun_time(a, 1.0),
        IshaRule::IntervalMinutes { .. } => None,
    };
    Ok(SolarHours {
        fajr,
        sunrise,
        dhuhr,
        asr,
        maghrib: sunset,
        isha,
    })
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
fn sin_deg(d: f64) -> f64 {
    rad(d).sin()
}
fn cos_deg(d: f64) -> f64 {
    rad(d).cos()
}
fn tan_deg(d: f64) -> f64 {
    rad(d).tan()
}
fn asin_deg(v: f64) -> f64 {
    deg(v.clamp(-1.0, 1.0).asin())
}
fn acos_deg(v: f64) -> f64 {
    deg(v.clamp(-1.0, 1.0).acos())
}
fn atan_deg(v: f64) -> f64 {
    deg(v.atan())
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

/// True when the local wall time exists exactly once in `tz` (not a DST gap or overlap).
pub fn local_time_kind(
    tz: Tz,
    date: NaiveDate,
    time: chrono::NaiveTime,
) -> chrono::LocalResult<DateTime<Tz>> {
    tz.from_local_datetime(&date.and_time(time))
}

/// Second offset of `tz` at an instant, for diagnostics.
pub fn utc_offset_seconds(tz: Tz, instant: DateTime<Utc>) -> i32 {
    use chrono::Offset;
    tz.offset_from_utc_datetime(&instant.naive_utc())
        .fix()
        .local_minus_utc()
}

/// Minute component helper for callers formatting traces.
pub fn minute_of_day(local: NaiveDateTime) -> u32 {
    local.hour() * 60 + local.minute()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calculate_timings;
    use crate::types::{AsrSchool, CalculationMethod, HighLatitudeRule};

    fn fixtures() -> Vec<(&'static str, NaiveDate, f64, f64, &'static str)> {
        vec![
            (
                "London winter",
                NaiveDate::from_ymd_opt(2026, 12, 19).unwrap(),
                51.5074,
                -0.1278,
                "Europe/London",
            ),
            (
                "London summer",
                NaiveDate::from_ymd_opt(2026, 6, 21).unwrap(),
                51.5074,
                -0.1278,
                "Europe/London",
            ),
            (
                "New York DST start",
                NaiveDate::from_ymd_opt(2026, 3, 8).unwrap(),
                40.7128,
                -74.0060,
                "America/New_York",
            ),
            (
                "New York DST end",
                NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
                40.7128,
                -74.0060,
                "America/New_York",
            ),
            (
                "Makkah",
                NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                21.4225,
                39.8262,
                "Asia/Riyadh",
            ),
            (
                "Karachi",
                NaiveDate::from_ymd_opt(2026, 4, 10).unwrap(),
                24.8607,
                67.0011,
                "Asia/Karachi",
            ),
            (
                "Sydney",
                NaiveDate::from_ymd_opt(2026, 8, 15).unwrap(),
                -33.8688,
                151.2093,
                "Australia/Sydney",
            ),
            (
                "Tromso summer",
                NaiveDate::from_ymd_opt(2026, 6, 21).unwrap(),
                69.6492,
                18.9553,
                "Europe/Oslo",
            ),
            (
                "Stockholm summer",
                NaiveDate::from_ymd_opt(2026, 6, 21).unwrap(),
                59.3293,
                18.0686,
                "Europe/Stockholm",
            ),
            (
                "Paris",
                NaiveDate::from_ymd_opt(2026, 5, 12).unwrap(),
                48.8566,
                2.3522,
                "Europe/Paris",
            ),
        ]
    }

    #[test]
    fn method_specs_match_legacy_catalog() {
        for spec in all_method_specs() {
            assert!(spec.validate().is_ok(), "{}", spec.key);
            let p = spec.parameters();
            let legacy = MethodCatalog::get(spec.method);
            assert_eq!(p, legacy, "{}", spec.key);
            assert_eq!(p.aladhan_id, legacy.aladhan_id);
        }
    }

    #[test]
    fn detailed_matches_shipped_calculator_for_every_method() {
        for (name, date, lat, lon, zone) in fixtures() {
            let tz = tz::find(zone).unwrap();
            for method in CalculationMethod::ALL {
                for school in AsrSchool::ALL {
                    for rule in HighLatitudeRule::ALL {
                        for rounding in [RoundingPolicy::TruncateMinute] {
                            let mut req = CalcRequest::basic(date, lat, lon, zone, method);
                            req.school = school;
                            req.high_latitude_rule = rule;
                            req.rounding = rounding;
                            let legacy =
                                calculate_timings(date, lat, lon, tz, method, school, rule);
                            let detailed = calculate_detailed(&req);
                            match (legacy, detailed) {
                                (Some(_), Ok(d)) => {
                                    for prayer in PrayerName::ALL {
                                        let t = d.get(prayer).unwrap();
                                        assert!(t.effective_local.second() == 0);
                                    }
                                }
                                (None, Err(_)) => {}
                                (legacy, detailed) => panic!(
                                    "outcome mismatch: {name} {method:?} {school:?} {rule:?}: legacy={legacy:?} detailed={detailed:?}"
                                ),
                            }
                        }
                        let mut req = CalcRequest::basic(date, lat, lon, zone, method);
                        req.school = school;
                        req.high_latitude_rule = rule;
                        let legacy = calculate_timings(date, lat, lon, tz, method, school, rule);
                        let detailed = calculate_detailed(&req);
                        match (legacy, detailed) {
                            (Some(legacy), Ok(d)) => {
                                for prayer in PrayerName::ALL {
                                    let expected = date.and_time(legacy.get(prayer));
                                    let got = d.get(prayer).unwrap().effective_local;
                                    // Nearest rounding of the UTC instant agrees with local
                                    // rounding because every real zone offset is a whole minute.
                                    // The legacy type only carries a wall-clock time and the
                                    // schedule layer wraps Isha past midnight, so compare time of
                                    // day (and the civil date for everything else).
                                    assert_eq!(
                                        got.time(),
                                        expected.time(),
                                        "{name} {method:?} {school:?} {rule:?} {prayer:?}"
                                    );
                                    if prayer != PrayerName::Isha {
                                        assert_eq!(
                                            got.date(),
                                            date,
                                            "{name} {method:?} {school:?} {rule:?} {prayer:?}"
                                        );
                                    }
                                }
                            }
                            (None, Err(_)) => {}
                            (Some(_), Err(e)) => {
                                panic!("legacy succeeded, detailed failed: {name} {method:?} {e:?}")
                            }
                            (None, Ok(d)) => {
                                panic!("legacy failed, detailed succeeded: {name} {method:?} {d:?}")
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn result_is_deterministic_and_records_utc_local_pair() {
        let req = CalcRequest::basic(
            NaiveDate::from_ymd_opt(2026, 12, 19).unwrap(),
            51.5074,
            -0.1278,
            "Europe/London",
            CalculationMethod::MuslimWorldLeague,
        );
        let a = calculate_detailed(&req).unwrap();
        let b = calculate_detailed(&req).unwrap();
        assert_eq!(a, b);
        let tz = tz::find("Europe/London").unwrap();
        for p in PrayerName::ALL {
            let t = a.get(p).unwrap();
            assert_eq!(
                t.effective_local,
                tz.from_utc_datetime(&t.effective_utc.naive_utc())
                    .naive_local()
            );
            assert_eq!(t.effective_utc.second(), 0);
        }
        assert_eq!(a.engine_version, ENGINE_VERSION);
    }

    #[test]
    fn adjustments_apply_after_calculation_and_skip_sunrise() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let base = CalcRequest::basic(
            date,
            51.5074,
            -0.1278,
            "Europe/London",
            CalculationMethod::MuslimWorldLeague,
        );
        let base_calc = calculate_detailed(&base).unwrap();
        let mut adjusted = base.clone();
        adjusted.offsets_minutes.insert(PrayerName::Fajr, 3);
        adjusted.offsets_minutes.insert(PrayerName::Sunrise, 10);
        adjusted.offsets_minutes.insert(PrayerName::Isha, -4);
        let calc = calculate_detailed(&adjusted).unwrap();
        assert_eq!(
            calc.get(PrayerName::Fajr).unwrap().effective_utc
                - base_calc.get(PrayerName::Fajr).unwrap().effective_utc,
            Duration::minutes(3)
        );
        assert_eq!(
            calc.get(PrayerName::Sunrise).unwrap().effective_utc,
            base_calc.get(PrayerName::Sunrise).unwrap().effective_utc
        );
        assert_eq!(
            calc.get(PrayerName::Isha).unwrap().effective_utc
                - base_calc.get(PrayerName::Isha).unwrap().effective_utc,
            Duration::minutes(-4)
        );
        assert_eq!(calc.traces[&PrayerName::Fajr].adjustments_minutes, 3);
    }

    #[test]
    fn invalid_inputs_return_structured_errors() {
        let date = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let mut req = CalcRequest::basic(
            date,
            f64::NAN,
            0.0,
            "UTC",
            CalculationMethod::MuslimWorldLeague,
        );
        assert!(matches!(
            calculate_detailed(&req),
            Err(CalcError::InvalidCoordinates { .. })
        ));
        req.latitude = 91.0;
        assert!(matches!(
            calculate_detailed(&req),
            Err(CalcError::InvalidCoordinates { .. })
        ));
        req.latitude = 0.0;
        req.timezone = "Not/AZone".into();
        assert!(matches!(
            calculate_detailed(&req),
            Err(CalcError::InvalidTimezone(_))
        ));
    }

    #[test]
    fn polar_day_has_no_fabricated_time() {
        let req = CalcRequest::basic(
            NaiveDate::from_ymd_opt(2026, 6, 21).unwrap(),
            78.2232,
            15.6267,
            "Arctic/Longyearbyen",
            CalculationMethod::MuslimWorldLeague,
        );
        assert!(matches!(
            calculate_detailed(&req),
            Err(CalcError::NoSolarSolution { .. })
        ));
    }

    #[test]
    fn high_latitude_rule_records_boundary_and_decision() {
        let date = NaiveDate::from_ymd_opt(2026, 6, 21).unwrap();
        let mut req = CalcRequest::basic(
            date,
            59.3293,
            18.0686,
            "Europe/Stockholm",
            CalculationMethod::MuslimWorldLeague,
        );
        req.high_latitude_rule = HighLatitudeRule::AngleBased;
        let calc = calculate_detailed(&req).unwrap();
        let trace = &calc.traces[&PrayerName::Fajr];
        // Stockholm in June still has a geometric Fajr solution at 18 degrees? It has twilight
        // but the angle is below the permitted portion, so the boundary decision is recorded
        // either way and the trace always carries the portion.
        let hl = trace.high_latitude.as_ref().unwrap();
        assert!((hl.portion - 18.0 / 60.0).abs() < 1e-9);
        assert!(trace.selected_utc_hours <= calc.traces[&PrayerName::Sunrise].selected_utc_hours);
        let isha_trace = &calc.traces[&PrayerName::Isha];
        assert!(isha_trace.high_latitude.is_some());

        // A higher latitude in June has no raw Fajr angle solution, so the boundary must apply.
        let mut north = CalcRequest::basic(
            date,
            64.1466,
            -21.9426,
            "Atlantic/Reykjavik",
            CalculationMethod::MuslimWorldLeague,
        );
        north.high_latitude_rule = HighLatitudeRule::AngleBased;
        let north_calc = calculate_detailed(&north).unwrap();
        let north_hl = north_calc.traces[&PrayerName::Fajr]
            .high_latitude
            .as_ref()
            .unwrap();
        assert!(north_hl.applied);
        assert_eq!(north_hl.decision, BoundaryDecision::AppliedMissingRaw);
        assert!(
            north_calc
                .warnings
                .contains(&CalcWarning::HighLatitudeBoundaryApplied(PrayerName::Fajr))
        );
    }
}
