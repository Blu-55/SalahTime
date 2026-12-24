//! Explicit timetable imports (CSV, JSON, ICS) from mosques or other trusted sources.
//!
//! Parsing produces a preview first and never invents missing prayer times. Converted schedules
//! are labelled as mosque imports with the original wall-clock times resolved against the
//! location's IANA timezone, including explicit handling of DST gaps and overlaps.

use std::collections::BTreeMap;
use std::fmt;

use chrono::{DateTime, LocalResult, NaiveDate, NaiveTime, TimeZone, Utc};
use prayer_engine::{PrayerName, find_timezone};
use serde::{Deserialize, Serialize};

use crate::trust::{ScheduleModel, ScheduleTime};

pub const MAX_IMPORT_BYTES: usize = 512 * 1024;
pub const MAX_IMPORT_DAYS: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportFormat {
    Csv,
    Json,
    Ics,
}

impl ImportFormat {
    pub fn from_file_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".csv") || lower.ends_with(".tsv") {
            Some(ImportFormat::Csv)
        } else if lower.ends_with(".json") {
            Some(ImportFormat::Json)
        } else if lower.ends_with(".ics") || lower.ends_with(".ical") {
            Some(ImportFormat::Ics)
        } else {
            None
        }
    }
}

/// One civil day of an imported timetable. Only times present in the source are stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedDay {
    pub date: NaiveDate,
    pub times: BTreeMap<PrayerName, NaiveTime>,
    pub warnings: Vec<String>,
}

/// Validated preview shown before the user confirms an import.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportPreview {
    pub format: ImportFormat,
    pub days: Vec<ImportedDay>,
    pub warnings: Vec<String>,
    pub skipped_rows: usize,
    pub source_digest: String,
}

impl ImportPreview {
    /// Number of days that contain all five obligatory prayers.
    pub fn complete_days(&self) -> usize {
        self.days
            .iter()
            .filter(|d| {
                PrayerName::OBLIGATORY
                    .iter()
                    .all(|p| d.times.contains_key(p))
            })
            .count()
    }

    /// Total prayer times present across all days.
    pub fn time_count(&self) -> usize {
        self.days.iter().map(|d| d.times.len()).sum()
    }

    pub fn date_range(&self) -> Option<(NaiveDate, NaiveDate)> {
        let first = self.days.first()?.date;
        let last = self.days.last()?.date;
        Some((first, last))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportError {
    TooLarge {
        bytes: usize,
        limit: usize,
    },
    Empty,
    UnsupportedFormat,
    Parse {
        line: Option<usize>,
        message: String,
    },
    NoDays,
    TooManyDays {
        count: usize,
        limit: usize,
    },
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportError::TooLarge { bytes, limit } => {
                write!(
                    f,
                    "File is {bytes} bytes, which exceeds the {limit} byte import limit"
                )
            }
            ImportError::Empty => write!(f, "File is empty"),
            ImportError::UnsupportedFormat => {
                write!(f, "Unsupported file format; use CSV, JSON or ICS")
            }
            ImportError::Parse {
                line: Some(line),
                message,
            } => write!(f, "Line {line}: {message}"),
            ImportError::Parse {
                line: None,
                message,
            } => write!(f, "{message}"),
            ImportError::NoDays => write!(f, "No valid prayer-time days were found in the file"),
            ImportError::TooManyDays { count, limit } => {
                write!(
                    f,
                    "The file contains {count} days, which exceeds the {limit} day import limit"
                )
            }
        }
    }
}

impl std::error::Error for ImportError {}

/// FNV-1a digest of the source bytes, recorded so an import can be identified later.
fn digest(bytes: &[u8]) -> String {
    let mut hasher = crate::trust::StableHasher::new();
    hasher.write(bytes);
    format!("{:016x}", hasher.finish())
}

/// Detects the format from the file extension, falling back to content sniffing.
pub fn detect_format(file_name: &str, content: &str) -> Option<ImportFormat> {
    if let Some(format) = ImportFormat::from_file_name(file_name) {
        return Some(format);
    }
    let trimmed = content.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        Some(ImportFormat::Json)
    } else if trimmed.starts_with("BEGIN:VCALENDAR") || trimmed.contains("BEGIN:VEVENT") {
        Some(ImportFormat::Ics)
    } else if trimmed
        .lines()
        .next()
        .is_some_and(|l| l.to_ascii_lowercase().contains("date"))
    {
        Some(ImportFormat::Csv)
    } else {
        None
    }
}

fn prayer_from_key(key: &str) -> Option<PrayerName> {
    match key.trim().to_ascii_lowercase().as_str() {
        "fajr" | "fajar" | "subh" | "alfajr" => Some(PrayerName::Fajr),
        "sunrise" | "shuruq" | "shorooq" => Some(PrayerName::Sunrise),
        "dhuhr" | "zuhr" | "dhuhur" | "zohr" => Some(PrayerName::Dhuhr),
        "asr" => Some(PrayerName::Asr),
        "maghrib" | "maghreb" | "sunset" => Some(PrayerName::Maghrib),
        "isha" | "ishaa" | "esha" => Some(PrayerName::Isha),
        _ => None,
    }
}

fn prayer_from_summary(summary: &str) -> Option<PrayerName> {
    let lower = summary.to_ascii_lowercase();
    for token in lower.split(|c: char| !c.is_alphanumeric()) {
        if let Some(prayer) = prayer_from_key(token) {
            return Some(prayer);
        }
    }
    None
}

fn parse_time(text: &str) -> Result<NaiveTime, String> {
    let trimmed = text.trim();
    for format in ["%H:%M:%S", "%H:%M"] {
        if let Ok(time) = NaiveTime::parse_from_str(trimmed, format) {
            return Ok(time);
        }
    }
    Err(format!("invalid 24-hour time {trimmed:?} (expected HH:MM)"))
}

fn parse_date(text: &str) -> Result<NaiveDate, String> {
    let trimmed = text.trim();
    for format in ["%Y-%m-%d", "%d/%m/%Y"] {
        if let Ok(date) = NaiveDate::parse_from_str(trimmed, format) {
            return Ok(date);
        }
    }
    Err(format!("invalid date {trimmed:?} (expected YYYY-MM-DD)"))
}

/// Splits one CSV line, supporting double-quoted fields and doubled quotes.
fn split_csv_line(line: &str) -> Result<Vec<String>, String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    let mut quoted = false;
    let mut field_started = false;
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    quoted = false;
                }
            } else {
                current.push(c);
            }
        } else if c == '"' && !field_started {
            quoted = true;
            field_started = true;
        } else if c == ',' {
            fields.push(current.trim().to_string());
            current.clear();
            field_started = false;
        } else {
            if !c.is_whitespace() {
                field_started = true;
            }
            current.push(c);
        }
    }
    if quoted {
        return Err("unterminated quoted field".into());
    }
    fields.push(current.trim().to_string());
    Ok(fields)
}

fn push_day(
    map: &mut BTreeMap<NaiveDate, ImportedDay>,
    day: ImportedDay,
    warnings: &mut Vec<String>,
) {
    if let Some(existing) = map.get_mut(&day.date) {
        warnings.push(format!(
            "Duplicate date {} ignored; first entry kept",
            day.date
        ));
        // Only fill times missing from the first entry, never overwrite.
        for (prayer, time) in day.times {
            existing.times.entry(prayer).or_insert(time);
        }
    } else {
        map.insert(day.date, day);
    }
}

fn parse_csv(content: &str) -> Result<ImportPreview, ImportError> {
    let mut lines = content
        .trim_start_matches('\u{feff}')
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty());
    let Some((header_line, header)) = lines.next() else {
        return Err(ImportError::Empty);
    };
    let headers = split_csv_line(header).map_err(|message| ImportError::Parse {
        line: Some(header_line + 1),
        message,
    })?;
    let mut date_col: Option<usize> = None;
    let mut prayer_cols: Vec<(usize, PrayerName)> = Vec::new();
    let mut warnings = Vec::new();
    for (index, name) in headers.iter().enumerate() {
        let key = name
            .trim()
            .trim_start_matches('\u{feff}')
            .to_ascii_lowercase();
        if matches!(
            key.as_str(),
            "date" | "civil date" | "gregorian date" | "day"
        ) {
            date_col = Some(index);
        } else if let Some(prayer) = prayer_from_key(&key) {
            if prayer_cols.iter().any(|(_, p)| *p == prayer) {
                warnings.push(format!("Duplicate column for {} ignored", prayer.as_str()));
            } else {
                prayer_cols.push((index, prayer));
            }
        } else if !key.is_empty() {
            warnings.push(format!("Column {name:?} is not recognised and is ignored"));
        }
    }
    let Some(date_col) = date_col else {
        return Err(ImportError::Parse {
            line: Some(header_line + 1),
            message: "No 'date' column found".into(),
        });
    };
    if prayer_cols.is_empty() {
        return Err(ImportError::Parse {
            line: Some(header_line + 1),
            message: "No prayer-time columns found".into(),
        });
    }

    let mut map: BTreeMap<NaiveDate, ImportedDay> = BTreeMap::new();
    let mut skipped_rows = 0usize;
    for (line_index, line) in lines {
        let line_no = line_index + 1;
        let fields = match split_csv_line(line) {
            Ok(fields) => fields,
            Err(message) => {
                warnings.push(format!("Line {line_no}: {message}; row skipped"));
                skipped_rows += 1;
                continue;
            }
        };
        let date_text = fields.get(date_col).map(String::as_str).unwrap_or("");
        if date_text.trim().is_empty() {
            warnings.push(format!("Line {line_no}: missing date; row skipped"));
            skipped_rows += 1;
            continue;
        }
        let date = match parse_date(date_text) {
            Ok(date) => date,
            Err(message) => {
                warnings.push(format!("Line {line_no}: {message}; row skipped"));
                skipped_rows += 1;
                continue;
            }
        };
        let mut day = ImportedDay {
            date,
            times: BTreeMap::new(),
            warnings: Vec::new(),
        };
        for (index, prayer) in &prayer_cols {
            let Some(cell) = fields.get(*index).map(String::as_str) else {
                continue;
            };
            if cell.trim().is_empty() {
                continue;
            }
            match parse_time(cell) {
                Ok(time) => {
                    day.times.insert(*prayer, time);
                }
                Err(message) => {
                    day.warnings.push(format!(
                        "Line {line_no} ({}): {message}; time left unavailable",
                        date
                    ));
                }
            }
        }
        if day.times.is_empty() {
            warnings.push(format!(
                "Line {line_no} ({date}): no valid prayer times; row skipped"
            ));
            skipped_rows += 1;
            continue;
        }
        for warning in &day.warnings {
            warnings.push(warning.clone());
        }
        push_day(&mut map, day, &mut warnings);
    }
    finish(ImportFormat::Csv, map, warnings, skipped_rows, content)
}

fn parse_json(content: &str) -> Result<ImportPreview, ImportError> {
    let root: serde_json::Value = serde_json::from_str(content.trim_start_matches('\u{feff}'))
        .map_err(|e| ImportError::Parse {
            line: None,
            message: format!("Invalid JSON: {e}"),
        })?;
    let items = match &root {
        serde_json::Value::Array(items) => items.as_slice(),
        serde_json::Value::Object(map) => map
            .get("days")
            .and_then(|v| v.as_array())
            .map(Vec::as_slice)
            .ok_or_else(|| ImportError::Parse {
                line: None,
                message: "JSON object must contain a 'days' array".into(),
            })?,
        _ => {
            return Err(ImportError::Parse {
                line: None,
                message: "JSON root must be an array or an object with 'days'".into(),
            });
        }
    };
    let mut map: BTreeMap<NaiveDate, ImportedDay> = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut skipped_rows = 0usize;
    for (index, item) in items.iter().enumerate() {
        let row_no = index + 1;
        let Some(object) = item.as_object() else {
            warnings.push(format!("Day {row_no}: expected an object; entry skipped"));
            skipped_rows += 1;
            continue;
        };
        let date_value = object
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("date") || k.eq_ignore_ascii_case("civilDate"))
            .and_then(|(_, v)| v.as_str());
        let Some(date_text) = date_value else {
            warnings.push(format!("Day {row_no}: missing date; entry skipped"));
            skipped_rows += 1;
            continue;
        };
        let date = match parse_date(date_text) {
            Ok(date) => date,
            Err(message) => {
                warnings.push(format!("Day {row_no}: {message}; entry skipped"));
                skipped_rows += 1;
                continue;
            }
        };
        let mut day = ImportedDay {
            date,
            times: BTreeMap::new(),
            warnings: Vec::new(),
        };
        for (key, value) in object {
            let Some(prayer) = prayer_from_key(key) else {
                continue;
            };
            match value.as_str() {
                Some(text) if !text.trim().is_empty() => match parse_time(text) {
                    Ok(time) => {
                        day.times.insert(prayer, time);
                    }
                    Err(message) => day.warnings.push(format!(
                        "Day {row_no} ({date}, {}): {message}; time left unavailable",
                        prayer.as_str()
                    )),
                },
                Some(_) => {}
                None => day.warnings.push(format!(
                    "Day {row_no} ({date}, {}): expected a time string; time left unavailable",
                    prayer.as_str()
                )),
            }
        }
        if day.times.is_empty() {
            warnings.push(format!(
                "Day {row_no} ({date}): no valid prayer times; entry skipped"
            ));
            skipped_rows += 1;
            continue;
        }
        for warning in &day.warnings {
            warnings.push(warning.clone());
        }
        push_day(&mut map, day, &mut warnings);
    }
    finish(ImportFormat::Json, map, warnings, skipped_rows, content)
}

fn unfold_ics(content: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in content.replace("\r\n", "\n").replace('\r', "\n").lines() {
        if raw.starts_with(' ') || raw.starts_with('\t') {
            if let Some(last) = lines.last_mut() {
                last.push_str(&raw[1..]);
                continue;
            }
        }
        lines.push(raw.to_string());
    }
    lines
}

fn parse_ics_datetime(value: &str, params: &str) -> Result<(NaiveDate, NaiveTime), String> {
    let trimmed = value.trim();
    if params.to_ascii_uppercase().contains("VALUE=DATE") {
        return Err(format!("all-day DTSTART {trimmed:?} has no prayer time"));
    }
    if trimmed.ends_with('Z') {
        return Err(
            "UTC DTSTART values are not supported for wall-clock imports; export with a local TZID"
                .into(),
        );
    }
    let date_part = trimmed.get(0..8).unwrap_or("");
    let time_part = trimmed.get(8..).unwrap_or("").trim_start_matches('T');
    if date_part.len() != 8 || time_part.len() < 4 {
        return Err(format!("invalid DTSTART value {trimmed:?}"));
    }
    let date = NaiveDate::parse_from_str(date_part, "%Y%m%d")
        .map_err(|_| format!("invalid DTSTART date {trimmed:?}"))?;
    let time = if time_part.len() >= 6 {
        NaiveTime::parse_from_str(&time_part[..6], "%H%M%S")
    } else {
        NaiveTime::parse_from_str(&time_part[..4], "%H%M")
    }
    .map_err(|_| format!("invalid DTSTART time {trimmed:?}"))?;
    Ok((date, time))
}

fn parse_ics(content: &str) -> Result<ImportPreview, ImportError> {
    let lines = unfold_ics(content.trim_start_matches('\u{feff}'));
    let mut map: BTreeMap<NaiveDate, ImportedDay> = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut skipped_rows = 0usize;
    let mut event: Option<Vec<(String, String, String)>> = None;
    let mut events: Vec<Vec<(String, String, String)>> = Vec::new();
    for raw in &lines {
        let line = raw.trim_end();
        if line.eq_ignore_ascii_case("BEGIN:VEVENT") {
            event = Some(Vec::new());
            continue;
        }
        if line.eq_ignore_ascii_case("END:VEVENT") {
            if let Some(fields) = event.take() {
                events.push(fields);
            }
            continue;
        }
        let Some(fields) = event.as_mut() else {
            continue;
        };
        let Some((name_part, value)) = line.split_once(':') else {
            continue;
        };
        let mut pieces = name_part.split(';');
        let name = pieces.next().unwrap_or("").to_ascii_uppercase();
        let params = pieces.collect::<Vec<_>>().join(";").to_ascii_uppercase();
        fields.push((name, params, value.to_string()));
    }
    if event.is_some() {
        return Err(ImportError::Parse {
            line: None,
            message: "Unterminated VEVENT block".into(),
        });
    }

    for (index, fields) in events.iter().enumerate() {
        let event_no = index + 1;
        if fields.iter().any(|(name, _, _)| name == "RRULE") {
            warnings.push(format!(
                "Event {event_no}: recurring RRULE events are not expanded; event skipped"
            ));
            skipped_rows += 1;
            continue;
        }
        let get = |wanted: &str| fields.iter().find(|(name, _, _)| name == wanted);
        let Some((_, _, summary)) = get("SUMMARY") else {
            warnings.push(format!("Event {event_no}: missing SUMMARY; event skipped"));
            skipped_rows += 1;
            continue;
        };
        let Some(prayer) = prayer_from_summary(summary) else {
            continue; // Not a prayer event; ignored silently in a calendar export.
        };
        let Some((_, dt_params, dt_value)) = get("DTSTART") else {
            warnings.push(format!(
                "Event {event_no} ({summary}): missing DTSTART; event skipped"
            ));
            skipped_rows += 1;
            continue;
        };
        let (date, time) = match parse_ics_datetime(dt_value, dt_params) {
            Ok(parsed) => parsed,
            Err(message) => {
                warnings.push(format!(
                    "Event {event_no} ({summary}): {message}; event skipped"
                ));
                skipped_rows += 1;
                continue;
            }
        };
        let day = map.entry(date).or_insert_with(|| ImportedDay {
            date,
            times: BTreeMap::new(),
            warnings: Vec::new(),
        });
        if day.times.insert(prayer, time).is_some() {
            warnings.push(format!(
                "Event {event_no}: duplicate {} on {date} ignored",
                prayer.as_str()
            ));
        }
    }
    finish(ImportFormat::Ics, map, warnings, skipped_rows, content)
}

fn finish(
    format: ImportFormat,
    map: BTreeMap<NaiveDate, ImportedDay>,
    warnings: Vec<String>,
    skipped_rows: usize,
    content: &str,
) -> Result<ImportPreview, ImportError> {
    if map.len() > MAX_IMPORT_DAYS {
        return Err(ImportError::TooManyDays {
            count: map.len(),
            limit: MAX_IMPORT_DAYS,
        });
    }
    if map.is_empty() {
        return Err(ImportError::NoDays);
    }
    Ok(ImportPreview {
        format,
        days: map.into_values().collect(),
        warnings,
        skipped_rows,
        source_digest: digest(content.as_bytes()),
    })
}

/// Parses imported timetable content after checking size limits. This never touches the network.
pub fn parse_import(format: ImportFormat, content: &str) -> Result<ImportPreview, ImportError> {
    if content.len() > MAX_IMPORT_BYTES {
        return Err(ImportError::TooLarge {
            bytes: content.len(),
            limit: MAX_IMPORT_BYTES,
        });
    }
    if content.trim().is_empty() {
        return Err(ImportError::Empty);
    }
    match format {
        ImportFormat::Csv => parse_csv(content),
        ImportFormat::Json => parse_json(content),
        ImportFormat::Ics => parse_ics(content),
    }
}

/// Converts previewed wall-clock days into imported schedules, resolving each local time in
/// `timezone`. Times that fall in a DST gap are left unavailable with a warning; times in a DST
/// overlap use the first (earlier) occurrence and say so.
#[allow(clippy::too_many_arguments)]
pub fn build_imported_schedules(
    preview: &ImportPreview,
    location_id: &str,
    location_name: &str,
    timezone: &str,
    import_id: &str,
    mosque_name: &str,
    imported_at: DateTime<Utc>,
    latitude: f64,
    longitude: f64,
) -> Vec<(NaiveDate, Result<ScheduleModel, String>)> {
    let Some(tz) = find_timezone(timezone) else {
        return preview
            .days
            .iter()
            .map(|day| (day.date, Err("invalid_timezone".to_string())))
            .collect();
    };
    let mut results = Vec::new();
    for day in &preview.days {
        let mut warnings = day.warnings.clone();
        let mut times = BTreeMap::new();
        for (prayer, local_time) in &day.times {
            let local = day.date.and_time(*local_time);
            let resolved = match tz.from_local_datetime(&local) {
                LocalResult::Single(dt) => Some(dt.with_timezone(&Utc)),
                LocalResult::Ambiguous(earlier, _later) => {
                    warnings.push(format!(
                        "{} {} on {} is ambiguous during a DST change; the earlier occurrence was used",
                        prayer.as_str(),
                        local_time.format("%H:%M"),
                        day.date
                    ));
                    Some(earlier.with_timezone(&Utc))
                }
                LocalResult::None => {
                    warnings.push(format!(
                        "{} {} on {} does not exist in {timezone} (DST gap); time left unavailable",
                        prayer.as_str(),
                        local_time.format("%H:%M"),
                        day.date
                    ));
                    None
                }
            };
            if let Some(effective_utc) = resolved {
                times.insert(
                    *prayer,
                    ScheduleTime {
                        prayer: *prayer,
                        raw_utc: None,
                        effective_utc,
                        effective_local: local,
                    },
                );
            }
        }
        if times.is_empty() {
            results.push((
                day.date,
                Err("no valid times after timezone resolution".into()),
            ));
            continue;
        }
        let model = ScheduleModel::from_import(
            location_id,
            location_name,
            timezone,
            day.date,
            import_id,
            mosque_name,
            imported_at,
            latitude,
            longitude,
            times,
            warnings,
        );
        results.push((
            day.date,
            model.ok_or_else(|| "could not build imported schedule".to_string()),
        ));
    }
    results
}

/// Convenience helper for a typical mosque CSV with `date,fajr,sunrise,dhuhr,asr,maghrib,isha`.
pub fn mosque_csv_template() -> &'static str {
    "date,fajr,sunrise,dhuhr,asr,maghrib,isha\n2026-03-01,05:10,06:40,12:15,15:20,17:50,19:20\n"
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;

    fn csv() -> String {
        "\u{feff}Date,Fajr,Sunrise,Dhuhr,Asr,Maghrib,Isha,Notes\n\
         2026-03-01,05:10,06:40,12:15,15:20,17:50,19:20,spring\n\
         2026-03-02,05:08,06:38,12:15,15:21,17:51,19:22,\n\
         2026-03-03,25:99,06:36,12:15,15:22,17:52,19:24,bad fajr\n"
            .to_string()
    }

    #[test]
    fn csv_preview_keeps_valid_times_and_flags_bad_cells() {
        let preview = parse_import(ImportFormat::Csv, &csv()).unwrap();
        assert_eq!(preview.format, ImportFormat::Csv);
        assert_eq!(preview.days.len(), 3);
        assert_eq!(preview.complete_days(), 2);
        assert!(
            preview
                .warnings
                .iter()
                .any(|w| w.contains("Column \"Notes\""))
        );
        assert!(
            preview.days[2]
                .warnings
                .iter()
                .any(|w| w.contains("invalid 24-hour time"))
        );
        assert!(!preview.days[2].times.contains_key(&PrayerName::Fajr));
        assert!(preview.days[2].times.contains_key(&PrayerName::Dhuhr));
        assert_eq!(
            preview.days[0].times[&PrayerName::Fajr],
            NaiveTime::from_hms_opt(5, 10, 0).unwrap()
        );
        assert!(preview.skipped_rows == 0);
        assert_eq!(
            preview.date_range(),
            Some((
                NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
                NaiveDate::from_ymd_opt(2026, 3, 3).unwrap()
            ))
        );
        assert_eq!(preview.source_digest.len(), 16);
    }

    #[test]
    fn csv_handles_quotes_bad_rows_and_duplicate_dates() {
        let content = "date,fajr,dhuhr,maghrib,isha\n\
            2026-03-01,\"05:10\",12:15,17:50,19:20\n\
            not-a-date,05:00,12:00,17:00,19:00\n\
            2026-03-01,05:11,12:16,17:51,19:21\n\
            2026-03-04,,,,\n\
            2026-03-05,05:10,12:15,17:50,19:20,extra-unused\n";
        let preview = parse_import(ImportFormat::Csv, content).unwrap();
        assert_eq!(preview.days.len(), 2);
        assert_eq!(preview.days[0].times.len(), 4);
        assert_eq!(
            preview.days[0].times[&PrayerName::Fajr],
            NaiveTime::from_hms_opt(5, 10, 0).unwrap()
        );
        assert!(
            preview
                .warnings
                .iter()
                .any(|w| w.contains("Duplicate date"))
        );
        assert!(preview.warnings.iter().any(|w| w.contains("invalid date")));
        assert!(
            preview
                .warnings
                .iter()
                .any(|w| w.contains("no valid prayer times"))
        );
        assert!(
            preview
                .warnings
                .iter()
                .any(|w| w.contains("Line 3") && w.contains("invalid date"))
        );
        assert_eq!(preview.skipped_rows, 2);
        // Missing header columns are not errors; only the present columns are parsed.
        assert!(parse_import(ImportFormat::Csv, "date,fajr\n2026-03-01,05:10\n").is_ok());
        assert!(matches!(
            parse_import(ImportFormat::Csv, "fajr,dhuhr\n05:10,12:00\n"),
            Err(ImportError::Parse { .. })
        ));
        assert!(matches!(
            parse_import(ImportFormat::Csv, "date,name\n2026-03-01,x\n"),
            Err(ImportError::Parse { .. })
        ));
    }

    #[test]
    fn json_preview_supports_both_shapes_and_reports_bad_values() {
        let content = r#"{
          "days": [
            {"date":"2026-03-02","Fajr":"05:08","sunrise":"06:38","dhuhr":"12:15","asr":"15:21","maghrib":"17:51","isha":"19:22"},
            {"date":"2026-03-01","fajr":"05:10","dhuhr":"12:15","maghrib":"17:50","isha":"bad"},
            {"fajr":"05:10"},
            "garbage",
            {"date":"2026-03-03","fajr":510,"dhuhr":"12:15","maghrib":"17:50","isha":"19:20","extra":"x"}
          ]
        }"#;
        let preview = parse_import(ImportFormat::Json, content).unwrap();
        assert_eq!(preview.days.len(), 3);
        assert_eq!(
            preview.days[0].date,
            NaiveDate::from_ymd_opt(2026, 3, 1).unwrap()
        );
        assert!(!preview.days[0].times.contains_key(&PrayerName::Isha));
        assert!(
            preview.days[2]
                .warnings
                .iter()
                .any(|w| w.contains("expected a time string"))
        );
        assert_eq!(preview.days[2].times.len(), 3);
        assert_eq!(preview.skipped_rows, 2);
        let array = r#"[{"date":"2026-03-01","fajr":"05:10","dhuhr":"12:15","maghrib":"17:50","isha":"19:20"}]"#;
        assert_eq!(
            parse_import(ImportFormat::Json, array).unwrap().days.len(),
            1
        );
        assert!(matches!(
            parse_import(ImportFormat::Json, "{\"foo\":1}"),
            Err(ImportError::Parse { .. })
        ));
        assert!(matches!(
            parse_import(ImportFormat::Json, "[not json"),
            Err(ImportError::Parse { .. })
        ));
        assert!(matches!(
            parse_import(ImportFormat::Json, "[]"),
            Err(ImportError::NoDays)
        ));
    }

    #[test]
    fn ics_preview_unfolds_lines_and_groups_by_date() {
        let content = "BEGIN:VCALENDAR\r\n\
            BEGIN:VEVENT\r\n\
            SUMMARY:Fajr Prayer\r\n\
            DTSTART;TZID=Europe/London:20260301T051000\r\n\
            END:VEVENT\r\n\
            BEGIN:VEVENT\r\n\
            SUMMARY:Sunri\r\n\x20se\r\n\
            DTSTART;TZID=Europe/London:20260301T064000\r\n\
            END:VEVENT\r\n\
            BEGIN:VEVENT\r\n\
            SUMMARY:Dhuhr\r\n\
            DTSTART;TZID=Europe/London:20260301T121500\r\n\
            RRULE:FREQ=DAILY\r\n\
            END:VEVENT\r\n\
            BEGIN:VEVENT\r\n\
            SUMMARY:Isha\r\n\
            DTSTART:20260301T192000Z\r\n\
            END:VEVENT\r\n\
            BEGIN:VEVENT\r\n\
            SUMMARY:Dentist appointment\r\n\
            DTSTART:20260301T090000\r\n\
            END:VEVENT\r\n\
            BEGIN:VEVENT\r\n\
            SUMMARY:Maghrib\r\n\
            DTSTART;VALUE=DATE:20260302\r\n\
            END:VEVENT\r\n\
            BEGIN:VEVENT\r\n\
            SUMMARY:Asr\r\n\
            DTSTART;TZID=Europe/London:20260302T152100\r\n\
            END:VEVENT\r\n\
            END:VCALENDAR\r\n";
        let preview = parse_import(ImportFormat::Ics, content).unwrap();
        assert_eq!(preview.days.len(), 2);
        assert_eq!(
            preview.days[0].times[&PrayerName::Fajr],
            NaiveTime::from_hms_opt(5, 10, 0).unwrap()
        );
        assert_eq!(
            preview.days[0].times[&PrayerName::Sunrise],
            NaiveTime::from_hms_opt(6, 40, 0).unwrap()
        );
        // Dhuhr had RRULE, Isha was UTC, Maghrib was all-day: all left unavailable.
        assert!(!preview.days[0].times.contains_key(&PrayerName::Dhuhr));
        assert!(!preview.days[0].times.contains_key(&PrayerName::Isha));
        assert!(!preview.days[1].times.contains_key(&PrayerName::Maghrib));
        assert_eq!(
            preview.days[1].times[&PrayerName::Asr],
            NaiveTime::from_hms_opt(15, 21, 0).unwrap()
        );
        assert!(preview.warnings.iter().any(|w| w.contains("RRULE")));
        assert!(preview.warnings.iter().any(|w| w.contains("UTC DTSTART")));
        assert!(preview.warnings.iter().any(|w| w.contains("all-day")));
        assert!(matches!(
            parse_import(ImportFormat::Ics, "BEGIN:VEVENT\nSUMMARY:Fajr\n"),
            Err(ImportError::Parse { .. })
        ));
    }

    #[test]
    fn limits_and_empty_inputs_are_rejected() {
        assert!(matches!(
            parse_import(ImportFormat::Csv, "   \n\n"),
            Err(ImportError::Empty)
        ));
        let big = "x".repeat(MAX_IMPORT_BYTES + 1);
        assert!(matches!(
            parse_import(ImportFormat::Csv, &big),
            Err(ImportError::TooLarge { .. })
        ));
        let mut many = String::from("date,fajr\n");
        let mut date = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        for _ in 0..=MAX_IMPORT_DAYS {
            many.push_str(&format!("{date},05:00\n"));
            date = date.succ_opt().unwrap();
        }
        assert!(
            matches!(parse_import(ImportFormat::Csv, &many), Err(ImportError::TooManyDays { count, .. }) if count == MAX_IMPORT_DAYS + 1)
        );
    }

    #[test]
    fn format_detection_uses_extension_then_content() {
        assert_eq!(
            ImportFormat::from_file_name("Timetable.CSV"),
            Some(ImportFormat::Csv)
        );
        assert_eq!(
            ImportFormat::from_file_name("data.ics"),
            Some(ImportFormat::Ics)
        );
        assert_eq!(
            ImportFormat::from_file_name("x.json"),
            Some(ImportFormat::Json)
        );
        assert_eq!(ImportFormat::from_file_name("x.txt"), None);
        assert_eq!(
            detect_format("data.txt", "{\"days\":[]}"),
            Some(ImportFormat::Json)
        );
        assert_eq!(
            detect_format("data", "BEGIN:VCALENDAR\n"),
            Some(ImportFormat::Ics)
        );
        assert_eq!(
            detect_format("data", "date,fajr\n"),
            Some(ImportFormat::Csv)
        );
        assert_eq!(detect_format("data.txt", "hello"), None);
    }

    #[test]
    fn conversion_resolves_dst_gap_and_overlap_explicitly() {
        let content = "date,fajr,sunrise,dhuhr,asr,maghrib,isha\n\
            2026-03-29,01:30,06:40,13:05,16:30,19:30,21:00\n\
            2026-10-25,01:30,06:50,12:50,15:30,17:40,19:10\n\
            2026-03-30,04:50,06:38,13:06,16:32,19:32,21:02\n";
        let preview = parse_import(ImportFormat::Csv, content).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let built = build_imported_schedules(
            &preview,
            "central",
            "Central Mosque",
            "Europe/London",
            "imp-42",
            "Central Mosque",
            now,
            51.5,
            -0.1,
        );
        assert_eq!(built.len(), 3);

        // Spring forward (2026-03-29): 01:30 does not exist in London.
        let (spring_date, spring) = &built[0];
        assert_eq!(*spring_date, NaiveDate::from_ymd_opt(2026, 3, 29).unwrap());
        let spring = spring.as_ref().unwrap();
        assert!(!spring.times.contains_key(&PrayerName::Fajr));
        assert!(
            spring
                .receipt
                .warnings
                .iter()
                .any(|w| w.contains("DST gap"))
        );
        let dhuhr = spring.get(PrayerName::Dhuhr).unwrap();
        assert_eq!(
            dhuhr.effective_local,
            NaiveDate::from_ymd_opt(2026, 3, 29)
                .unwrap()
                .and_hms_opt(13, 5, 0)
                .unwrap()
        );
        assert_eq!(
            dhuhr.effective_utc,
            Utc.with_ymd_and_hms(2026, 3, 29, 12, 5, 0).unwrap()
        );

        // Fall back (2026-10-25): 01:30 occurs twice; earlier occurrence (BST, UTC+1) is used.
        let (autumn_date, autumn) = &built[2];
        assert_eq!(*autumn_date, NaiveDate::from_ymd_opt(2026, 10, 25).unwrap());
        let autumn = autumn.as_ref().unwrap();
        let fajr = autumn.get(PrayerName::Fajr).unwrap();
        assert_eq!(
            fajr.effective_utc,
            Utc.with_ymd_and_hms(2026, 10, 25, 0, 30, 0).unwrap()
        );
        assert!(
            autumn
                .receipt
                .warnings
                .iter()
                .any(|w| w.contains("ambiguous"))
        );

        // Normal day (2026-03-30) keeps wall times and the imported source receipt.
        let (normal_date, normal) = &built[1];
        assert_eq!(*normal_date, NaiveDate::from_ymd_opt(2026, 3, 30).unwrap());
        let normal = normal.as_ref().unwrap();
        assert_eq!(
            normal.receipt.source.kind(),
            crate::trust::SourceKind::MosqueImport
        );
        assert!(normal.receipt.method.is_none());
        assert!(normal.receipt.is_import());
        assert_eq!(normal.receipt.adjustments.len(), 0);
        let details = normal.receipt.technical_details(false);
        assert!(
            details
                .iter()
                .any(|(k, v)| k == "Calculation method" && v.contains("Not applicable"))
        );
        assert!(
            details
                .iter()
                .any(|(k, v)| k == "Source" && v.contains("Central Mosque"))
        );
        assert_eq!(
            normal.get(PrayerName::Isha).unwrap().effective_utc,
            Utc.with_ymd_and_hms(2026, 3, 30, 20, 2, 0).unwrap()
        );
    }

    #[test]
    fn conversion_rejects_invalid_timezone_without_fabricating() {
        let preview = parse_import(ImportFormat::Csv, &csv()).unwrap();
        let built = build_imported_schedules(
            &preview,
            "loc",
            "Mosque",
            "Not/AZone",
            "imp",
            "Mosque",
            Utc::now(),
            0.0,
            0.0,
        );
        assert!(
            built
                .iter()
                .all(|(_, result)| result == &Err("invalid_timezone".to_string()))
        );
    }

    #[test]
    fn template_roundtrips_through_csv_parser() {
        let preview = parse_import(ImportFormat::Csv, mosque_csv_template()).unwrap();
        assert_eq!(preview.complete_days(), 1);
        assert!(preview.warnings.is_empty());
    }
}
