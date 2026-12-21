//! Contents of `today.json`: one day of base prayer times for one configuration.
//!
//! Property names are PascalCase and enum values are strings, matching the original cache file so
//! existing `today.json` files keep working. Deserialization is case-insensitive and lenient in
//! the same places as the original serializer.

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use prayer_engine::{AsrSchool, CalculationMethod, HighLatitudeRule, PrayerName, ScheduleOrigin};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::app_settings::{get_ci, parse_i32};

pub const CURRENT_SCHEMA_VERSION: i32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyTimesCacheError(pub String);

/// One day of base prayer times for one configuration.
#[allow(non_snake_case)]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DailyTimesCache {
    pub SchemaVersion: i32,
    pub Date: String,
    pub Timezone: String,
    pub Latitude: f64,
    pub Longitude: f64,
    pub Method: CalculationMethod,
    pub AsrSchool: AsrSchool,
    pub HighLatitudeRule: HighLatitudeRule,
    pub Fajr: String,
    pub Sunrise: String,
    pub Dhuhr: String,
    pub Asr: String,
    pub Maghrib: String,
    pub Isha: String,
    pub Origin: ScheduleOrigin,
    pub RetrievedUtc: DateTime<Utc>,
    /// False when the file held an out-of-range numeric enum value; such a cache is never valid.
    #[serde(skip)]
    pub enums_defined: bool,
}

impl Default for DailyTimesCache {
    fn default() -> Self {
        Self {
            SchemaVersion: CURRENT_SCHEMA_VERSION,
            Date: String::new(),
            Timezone: String::new(),
            Latitude: 0.0,
            Longitude: 0.0,
            Method: CalculationMethod::MuslimWorldLeague,
            AsrSchool: AsrSchool::Standard,
            HighLatitudeRule: HighLatitudeRule::None,
            Fajr: String::new(),
            Sunrise: String::new(),
            Dhuhr: String::new(),
            Asr: String::new(),
            Maghrib: String::new(),
            Isha: String::new(),
            Origin: ScheduleOrigin::OnlineProvider,
            RetrievedUtc: DateTime::<Utc>::UNIX_EPOCH,
            enums_defined: true,
        }
    }
}

impl DailyTimesCache {
    pub const fn current_schema_version() -> i32 {
        CURRENT_SCHEMA_VERSION
    }

    pub fn get(&self, prayer: PrayerName) -> &str {
        match prayer {
            PrayerName::Fajr => &self.Fajr,
            PrayerName::Sunrise => &self.Sunrise,
            PrayerName::Dhuhr => &self.Dhuhr,
            PrayerName::Asr => &self.Asr,
            PrayerName::Maghrib => &self.Maghrib,
            PrayerName::Isha => &self.Isha,
        }
    }

    pub fn set(&mut self, prayer: PrayerName, value: impl Into<String>) {
        let value = value.into();
        match prayer {
            PrayerName::Fajr => self.Fajr = value,
            PrayerName::Sunrise => self.Sunrise = value,
            PrayerName::Dhuhr => self.Dhuhr = value,
            PrayerName::Asr => self.Asr = value,
            PrayerName::Maghrib => self.Maghrib = value,
            PrayerName::Isha => self.Isha = value,
        }
    }

    /// Strictly parses `HH:mm` (two digits each, invariant culture) like `TryParseExact`.
    pub fn try_parse(&self, prayer: PrayerName) -> Option<NaiveTime> {
        parse_hh_mm(self.get(prayer))
    }

    pub fn to_json_string(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// Deserializes `today.json`. Any non-object root, wrong field type or unknown enum string is
    /// an error (the caller renames the damaged file).
    pub fn from_json_str(json: &str) -> Result<Self, DailyTimesCacheError> {
        let value: Value =
            serde_json::from_str(json).map_err(|e| DailyTimesCacheError(e.to_string()))?;
        let Value::Object(map) = value else {
            return Err(DailyTimesCacheError("cache root must be an object".into()));
        };
        Self::from_map(&map)
    }

    fn from_map(map: &Map<String, Value>) -> Result<Self, DailyTimesCacheError> {
        let mut cache = Self::default();
        let err = |m: &str| DailyTimesCacheError(m.to_string());

        if let Some(v) = get_ci(map, "SchemaVersion") {
            cache.SchemaVersion =
                parse_i32(v, "SchemaVersion").map_err(|e| DailyTimesCacheError(e.0))?;
        }
        cache.Date = string_field(map, "Date")?;
        cache.Timezone = opt_string_default(map, "Timezone");
        if let Some(v) = get_ci(map, "Latitude") {
            cache.Latitude = as_f64(v).ok_or_else(|| err("Latitude must be a number"))?;
        }
        if let Some(v) = get_ci(map, "Longitude") {
            cache.Longitude = as_f64(v).ok_or_else(|| err("Longitude must be a number"))?;
        }
        cache.Method = enum_field(
            map,
            "Method",
            CalculationMethod::MuslimWorldLeague,
            |i| {
                CalculationMethod::ALL
                    .into_iter()
                    .find(|m| m.index() as i64 == i)
            },
            CalculationMethod::parse,
            &mut cache.enums_defined,
        )?;
        cache.AsrSchool = enum_field(
            map,
            "AsrSchool",
            AsrSchool::Standard,
            |i| match i {
                0 => Some(AsrSchool::Standard),
                1 => Some(AsrSchool::Hanafi),
                _ => None,
            },
            |s| match s {
                "Standard" => Some(AsrSchool::Standard),
                "Hanafi" => Some(AsrSchool::Hanafi),
                _ => None,
            },
            &mut cache.enums_defined,
        )?;
        cache.HighLatitudeRule = enum_field(
            map,
            "HighLatitudeRule",
            HighLatitudeRule::None,
            |i| {
                HighLatitudeRule::ALL
                    .into_iter()
                    .find(|r| i64::from(r.aladhan_id()) == i)
            },
            |s| HighLatitudeRule::ALL.into_iter().find(|r| r.as_str() == s),
            &mut cache.enums_defined,
        )?;
        cache.Fajr = opt_string_default(map, "Fajr");
        cache.Sunrise = opt_string_default(map, "Sunrise");
        cache.Dhuhr = opt_string_default(map, "Dhuhr");
        cache.Asr = opt_string_default(map, "Asr");
        cache.Maghrib = opt_string_default(map, "Maghrib");
        cache.Isha = opt_string_default(map, "Isha");
        cache.Origin = enum_field(
            map,
            "Origin",
            ScheduleOrigin::OnlineProvider,
            |i| match i {
                0 => Some(ScheduleOrigin::OnlineProvider),
                1 => Some(ScheduleOrigin::OfflineCalculation),
                _ => None,
            },
            |s| match s {
                "OnlineProvider" => Some(ScheduleOrigin::OnlineProvider),
                "OfflineCalculation" => Some(ScheduleOrigin::OfflineCalculation),
                _ => None,
            },
            &mut cache.enums_defined,
        )?;
        if let Some(v) = get_ci(map, "RetrievedUtc") {
            let Value::String(s) = v else {
                return Err(err("RetrievedUtc must be a string"));
            };
            cache.RetrievedUtc = DateTime::parse_from_rfc3339(s)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| err("RetrievedUtc is not a valid date"))?;
        }
        Ok(cache)
    }
}

/// String field: missing or null → empty string, non-string → error.
fn string_field(map: &Map<String, Value>, name: &str) -> Result<String, DailyTimesCacheError> {
    match get_ci(map, name) {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(Value::Null) | None => Ok(String::new()),
        Some(_) => Err(DailyTimesCacheError(format!("{name} must be a string"))),
    }
}

fn opt_string_default(map: &Map<String, Value>, name: &str) -> String {
    match get_ci(map, name) {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    }
}

fn as_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

fn enum_field<T: Copy>(
    map: &Map<String, Value>,
    name: &str,
    default: T,
    from_int: impl Fn(i64) -> Option<T>,
    from_str: impl Fn(&str) -> Option<T>,
    enums_defined: &mut bool,
) -> Result<T, DailyTimesCacheError> {
    match get_ci(map, name) {
        None => Ok(default),
        Some(Value::String(s)) => {
            from_str(s).ok_or_else(|| DailyTimesCacheError(format!("{name}: unknown value '{s}'")))
        }
        Some(Value::Number(n)) => {
            let i = n
                .as_i64()
                .ok_or_else(|| DailyTimesCacheError(format!("{name}: invalid enum value")))?;
            match from_int(i) {
                Some(v) => Ok(v),
                None => {
                    *enums_defined = false;
                    Ok(default)
                }
            }
        }
        Some(_) => Err(DailyTimesCacheError(format!(
            "{name} must be a string or integer"
        ))),
    }
}

/// Strict `HH:mm` parse requiring exactly two digits for hours and minutes.
pub fn parse_hh_mm(text: &str) -> Option<NaiveTime> {
    let bytes = text.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return None;
    }
    if !bytes[0].is_ascii_digit()
        || !bytes[1].is_ascii_digit()
        || !bytes[3].is_ascii_digit()
        || !bytes[4].is_ascii_digit()
    {
        return None;
    }
    let hour = u32::from(bytes[0] - b'0') * 10 + u32::from(bytes[1] - b'0');
    let minute = u32::from(bytes[3] - b'0') * 10 + u32::from(bytes[4] - b'0');
    NaiveTime::from_hms_opt(hour, minute, 0)
}

/// Formats a date as `yyyy-MM-dd` with ASCII digits.
pub fn format_date_iso(date: NaiveDate) -> String {
    use chrono::Datelike;
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}
