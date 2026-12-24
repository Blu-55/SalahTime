//! Calculation playground exports: method comparison tables, month timetable CSV and calendar
//! (ICS) files generated from schedules. All exports are local and deterministic.

use std::fmt::Write as _;

use chrono::{DateTime, NaiveDate, Utc};
use prayer_engine::{AsrSchool, CalculationMethod, HighLatitudeRule, PrayerName};
use serde::{Deserialize, Serialize};

use crate::comparison::{MethodComparison, compare_methods};
use crate::storage::OfflineCalendarCache;
use crate::trust::{Freshness, ScheduleModel};

fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn ics_escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\r', "")
        .replace('\n', "\\n")
}

/// Folds an ICS content line to at most 75 octets per physical line (CRLF + single space
/// continuation), never splitting a UTF-8 code point.
fn fold_ics_line(line: &str) -> String {
    let mut out = String::new();
    let mut current = String::new();
    let mut current_bytes = 0usize;
    for ch in line.chars() {
        let len = ch.len_utf8();
        // Continuation lines start with one space, so they hold at most 74 content bytes.
        let limit = if out.is_empty() { 75 } else { 74 };
        if current_bytes + len > limit && !current.is_empty() {
            out.push_str(&current);
            out.push_str("\r\n ");
            current.clear();
            current_bytes = 0;
        }
        current.push(ch);
        current_bytes += len;
    }
    out.push_str(&current);
    out
}

/// Pretty JSON export of a method comparison (round-trips into [`MethodComparison`]).
pub fn comparison_to_json(comparison: &MethodComparison) -> Result<String, String> {
    serde_json::to_string_pretty(comparison).map_err(|e| e.to_string())
}

/// CSV export of a method comparison: one row per method and prayer.
pub fn comparison_to_csv(comparison: &MethodComparison) -> String {
    let mut out = String::from(
        "date,timezone,baseline_method,method,method_key,prayer,local_time,offset_from_baseline_minutes,crosses_midnight,max_abs_offset_minutes\r\n",
    );
    let mut write_schedule = |schedule: &crate::comparison::MethodSchedule, is_baseline: bool| {
        for time in &schedule.times {
            let row = [
                comparison.date.to_string(),
                csv_field(&comparison.timezone),
                comparison.baseline.key.clone(),
                csv_field(&schedule.display_name),
                schedule.key.clone(),
                time.prayer.as_str().to_string(),
                time.local.format("%Y-%m-%dT%H:%M:%S").to_string(),
                time.offset_from_baseline_minutes.to_string(),
                time.crosses_midnight.to_string(),
                schedule.max_abs_offset_minutes.to_string(),
            ];
            let _ = is_baseline;
            let _ = writeln!(out, "{}", row.join(","));
        }
    };
    write_schedule(&comparison.baseline, true);
    for schedule in &comparison.others {
        write_schedule(schedule, false);
    }
    out
}

/// Runs a comparison and returns the CSV export.
#[allow(clippy::too_many_arguments)]
pub fn compare_methods_csv(
    date: NaiveDate,
    latitude: f64,
    longitude: f64,
    timezone: &str,
    school: AsrSchool,
    rule: HighLatitudeRule,
    baseline: CalculationMethod,
    others: &[CalculationMethod],
) -> Result<String, String> {
    let comparison = compare_methods(
        date, latitude, longitude, timezone, school, rule, baseline, others,
    )
    .map_err(|e| e.code().to_string())?;
    Ok(comparison_to_csv(&comparison))
}

/// CSV of all cached days: one row per prayer time, including UTC instants and provenance.
pub fn cache_to_csv(cache: &OfflineCalendarCache) -> String {
    let mut out = String::from(
        "date,timezone,prayer,effective_local,effective_utc,schedule_fingerprint,origin,freshness,source\r\n",
    );
    for (date, model) in &cache.days {
        let source = match &model.receipt.source {
            crate::trust::ScheduleSource::LocalCalculated { .. } => "local_calculated",
            crate::trust::ScheduleSource::Provider { .. } => "provider",
            crate::trust::ScheduleSource::MosqueImport { .. } => "mosque_import",
        };
        for (prayer, time) in &model.times {
            let row = [
                date.to_string(),
                csv_field(&model.timezone),
                prayer.as_str().to_string(),
                time.effective_local.format("%Y-%m-%dT%H:%M:%S").to_string(),
                time.effective_utc
                    .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                model.receipt.schedule_fingerprint.clone(),
                model.receipt.source.kind().as_str().to_string(),
                model.receipt.freshness.as_str().to_string(),
                source.to_string(),
            ];
            let _ = writeln!(out, "{}", row.join(","));
        }
    }
    out
}

/// One ICS calendar event built from a prayer time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IcsEvent {
    pub uid: String,
    pub summary: String,
    pub description: String,
    pub start_utc: DateTime<Utc>,
}

impl IcsEvent {
    fn uid_for(model: &ScheduleModel, prayer: PrayerName) -> String {
        format!(
            "{}-{}@slahtime.local",
            model.receipt.schedule_fingerprint,
            prayer.as_str().to_ascii_lowercase()
        )
    }
}

/// Builds calendar events for every prayer time present in `schedules`. Events are UTC-based so
/// they stay correct across time-zone changes and DST.
pub fn calendar_events(schedules: &[&ScheduleModel]) -> Vec<IcsEvent> {
    let mut events = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for model in schedules {
        for prayer in PrayerName::ALL {
            let Some(time) = model.get(prayer) else {
                continue;
            };
            let uid = IcsEvent::uid_for(model, prayer);
            if !seen.insert(uid.clone()) {
                continue;
            }
            let display = format!("{} — {}", model.receipt.location_name, prayer.as_str());
            let description = model.receipt.summary(prayer, time.effective_local);
            events.push(IcsEvent {
                uid,
                summary: display,
                description,
                start_utc: time.effective_utc,
            });
        }
    }
    events.sort_by(|a, b| (a.start_utc, &a.uid).cmp(&(b.start_utc, &b.uid)));
    events
}

/// Complete VCALENDAR text with CRLF line endings. No alarms are embedded; the phone/calendar
/// app's own notification settings apply to exported events.
pub fn events_to_ics(events: &[IcsEvent], generated_at: DateTime<Utc>) -> String {
    let stamp = generated_at.format("%Y%m%dT%H%M%SZ").to_string();
    let mut lines: Vec<String> = vec![
        "BEGIN:VCALENDAR".into(),
        "PRODID:-//SalahTime//Prayer Times//EN".into(),
        "VERSION:2.0".into(),
        "CALSCALE:GREGORIAN".into(),
        "METHOD:PUBLISH".into(),
        "X-WR-CALNAME:SalahTime Prayer Times".into(),
    ];
    for event in events {
        lines.push("BEGIN:VEVENT".into());
        lines.push(format!("UID:{}", ics_escape(&event.uid)));
        lines.push(format!("DTSTAMP:{stamp}"));
        lines.push(format!(
            "DTSTART:{}",
            event.start_utc.format("%Y%m%dT%H%M%SZ")
        ));
        lines.push(format!("SUMMARY:{}", ics_escape(&event.summary)));
        lines.push(format!("DESCRIPTION:{}", ics_escape(&event.description)));
        lines.push("END:VEVENT".into());
    }
    lines.push("END:VCALENDAR".into());
    let mut out = String::new();
    for line in lines {
        out.push_str(&fold_ics_line(&line));
        out.push_str("\r\n");
    }
    out
}

/// Exports a set of schedules as an ICS calendar string.
pub fn schedules_to_ics(schedules: &[&ScheduleModel], generated_at: DateTime<Utc>) -> String {
    events_to_ics(&calendar_events(schedules), generated_at)
}

/// Exports every schedule in an offline cache as ICS (deterministic order by date).
pub fn cache_to_ics(cache: &OfflineCalendarCache, generated_at: DateTime<Utc>) -> String {
    let schedules: Vec<&ScheduleModel> = cache.days.values().collect();
    schedules_to_ics(&schedules, generated_at)
}

/// Plain-text playground table for UI/console use.
pub fn comparison_to_text(comparison: &MethodComparison) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} — {} (lat {:.4}, lon {:.4}, {:?}, {:?})",
        comparison.date,
        comparison.timezone,
        comparison.latitude,
        comparison.longitude,
        comparison.school,
        comparison.high_latitude_rule
    );
    for (label, schedule) in std::iter::once(("baseline", &comparison.baseline))
        .chain(comparison.others.iter().map(|s| ("other", s)))
    {
        let _ = writeln!(
            out,
            "[{label}] {} ({})",
            schedule.display_name,
            schedule.method.as_str()
        );
        if schedule.times.is_empty() {
            let _ = writeln!(out, "  not available: {}", schedule.warnings.join("; "));
            continue;
        }
        for time in &schedule.times {
            let _ = writeln!(
                out,
                "  {:<8} {}  ({:+} min)",
                time.prayer.as_str(),
                time.local.format("%H:%M"),
                time.offset_from_baseline_minutes
            );
        }
        let _ = writeln!(out, "  max offset: {} min", schedule.max_abs_offset_minutes);
    }
    out
}

/// Freshness label used for exported rows (re-exported for convenience).
pub fn freshness_label(freshness: Freshness) -> &'static str {
    freshness.as_str()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use crate::comparison::MethodComparison;
    use crate::seasonal::SeasonalRuleSet;
    use chrono::TimeZone;
    use prayer_engine::find_timezone;
    use settings::AppSettings;

    fn date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 19).unwrap()
    }

    fn comparison() -> MethodComparison {
        compare_methods(
            date(),
            51.5074,
            -0.1278,
            "Europe/London",
            AsrSchool::Standard,
            HighLatitudeRule::None,
            CalculationMethod::MuslimWorldLeague,
            &[CalculationMethod::UmmAlQura, CalculationMethod::Isna],
        )
        .unwrap()
    }

    #[test]
    fn comparison_json_and_csv_roundtrip() {
        let comparison = comparison();
        let json = comparison_to_json(&comparison).unwrap();
        let parsed: MethodComparison = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, comparison);

        let csv = comparison_to_csv(&comparison);
        let lines: Vec<&str> = csv.lines().collect();
        // 3 methods * 6 prayers + header
        assert_eq!(lines.len(), 19);
        assert!(lines[0].starts_with("date,timezone,baseline_method,method,method_key,prayer"));
        assert!(lines[1].starts_with("2026-12-19,Europe/London,muslim_world_league,Muslim World League,muslim_world_league,Fajr,"), "line was: {:?}", lines[1]);
        assert!(lines.iter().skip(1).all(|l| l.starts_with("2026-12-19,")));
        assert!(csv.contains("umm_al_qura"));
        assert!(csv.contains("isna"));
        // The method display name containing a comma is quoted so the row keeps 10 columns.
        assert!(
            csv.contains(",\"Umm Al-Qura University, Makkah\","),
            "{csv}"
        );
        assert!(lines.iter().skip(1).all(|l| l.matches(',').count() >= 9));

        // Same helper through the direct CSV entry point.
        let direct = compare_methods_csv(
            date(),
            51.5074,
            -0.1278,
            "Europe/London",
            AsrSchool::Standard,
            HighLatitudeRule::None,
            CalculationMethod::MuslimWorldLeague,
            &[CalculationMethod::UmmAlQura],
        )
        .unwrap();
        assert_eq!(direct.lines().count(), 13);
        // Invalid timezone becomes a structured error code, not fabricated output.
        assert_eq!(
            compare_methods_csv(
                date(),
                51.5,
                -0.1,
                "Bad/Zone",
                AsrSchool::Standard,
                HighLatitudeRule::None,
                CalculationMethod::MuslimWorldLeague,
                &[],
            ),
            Err("invalid_timezone".into())
        );
    }

    #[test]
    fn text_table_lists_all_methods() {
        let text = comparison_to_text(&comparison());
        assert!(text.contains("[baseline] Muslim World League"));
        assert!(text.contains("[other] Umm Al-Qura University, Makkah"));
        assert!(text.contains("Fajr"));
        assert!(text.contains("max offset:"));
    }

    fn london_cache() -> OfflineCalendarCache {
        let mut settings = AppSettings::default();
        settings.City = "London".into();
        settings.Country = "United Kingdom".into();
        settings.Latitude = Some(51.5074);
        settings.Longitude = Some(-0.1278);
        settings.Timezone = "Europe/London".into();
        settings.Method = CalculationMethod::MuslimWorldLeague;
        OfflineCalendarCache::generate(
            &settings,
            NaiveDate::from_ymd_opt(2026, 12, 19).unwrap(),
            NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
            Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap(),
            &SeasonalRuleSet::default(),
        )
        .unwrap()
    }

    #[test]
    fn cache_csv_has_utc_instants_and_provenance() {
        let cache = london_cache();
        let csv = cache_to_csv(&cache);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 1 + 2 * 6);
        let header: Vec<&str> = lines[0].split(',').collect();
        assert_eq!(
            header,
            [
                "date",
                "timezone",
                "prayer",
                "effective_local",
                "effective_utc",
                "schedule_fingerprint",
                "origin",
                "freshness",
                "source"
            ]
        );
        let fajr = lines
            .iter()
            .find(|l| l.starts_with("2026-12-19,Europe/London,Fajr,"))
            .unwrap();
        assert!(fajr.contains("Z,"));
        assert!(fajr.contains("local_calculated"));
        assert!(fajr.contains("calculated_on_device"));
        let parsed: DateTime<Utc> = fajr.split(',').nth(4).unwrap().parse().unwrap();
        let local_naive = chrono::NaiveDateTime::parse_from_str(
            fajr.split(',').nth(3).unwrap(),
            "%Y-%m-%dT%H:%M:%S",
        )
        .unwrap();
        let tz = find_timezone("Europe/London").unwrap();
        assert_eq!(
            parsed,
            chrono::TimeZone::from_local_datetime(&tz, &local_naive)
                .unwrap()
                .with_timezone(&Utc)
        );
    }

    #[test]
    fn ics_contains_utc_events_unique_uids_and_correct_escaping() {
        let cache = london_cache();
        let generated = Utc.with_ymd_and_hms(2026, 12, 1, 9, 0, 0).unwrap();
        let ics = cache_to_ics(&cache, generated);
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));
        assert_eq!(ics.matches("BEGIN:VEVENT").count(), 12);
        assert_eq!(ics.matches("END:VEVENT").count(), 12);
        assert_eq!(ics.matches("UID:").count(), 12);
        assert!(ics.contains("DTSTAMP:20261201T090000Z"));
        assert!(ics.contains("DTSTART:20261219T"));
        // Every physical line is at most 75 bytes (plus CRLF).
        for line in ics.split("\r\n") {
            assert!(
                line.len() <= 75,
                "line too long ({} bytes): {line}",
                line.len()
            );
        }
        // Unfolding restores the escaped description text.
        let unfolded = ics.replace("\r\n ", "");
        assert!(unfolded.contains("SUMMARY:London\\, United Kingdom — Fajr"));
        assert!(unfolded.contains("DESCRIPTION:Fajr "));

        // Deterministic output.
        assert_eq!(ics, cache_to_ics(&cache, generated));

        // Commas, semicolons and newlines inside values are escaped by ics_escape / summary.
        let event = IcsEvent {
            uid: "u1".into(),
            summary: "A, B; C\nD".into(),
            description: "Line1\nLine2, with; punctuation".into(),
            start_utc: Utc.with_ymd_and_hms(2026, 12, 19, 6, 0, 0).unwrap(),
        };
        let custom = events_to_ics(&[event], generated);
        assert!(custom.contains("SUMMARY:A\\, B\\; C\\nD"));
        assert!(custom.contains("DESCRIPTION:Line1\\nLine2\\, with\\; punctuation"));
        // Overlong lines are folded and can be unfolded back.
        assert!(
            custom
                .replace("\r\n ", "")
                .contains("SUMMARY:A\\, B\\; C\\nD")
        );
        let long = IcsEvent {
            uid: "long".into(),
            summary: "x".repeat(200),
            description: "é".repeat(100),
            start_utc: generated,
        };
        let folded = events_to_ics(&[long], generated);
        for line in folded.split("\r\n") {
            assert!(line.len() <= 75, "line too long: {}", line.len());
        }
        assert!(
            folded
                .replace("\r\n ", "")
                .contains(&format!("SUMMARY:{}", "x".repeat(200)))
        );
        assert!(
            folded
                .replace("\r\n ", "")
                .contains(&format!("DESCRIPTION:{}", "é".repeat(100)))
        );
    }

    #[test]
    fn calendar_events_deduplicate_and_skip_missing_prayers() {
        let cache = london_cache();
        let model = &cache.days[&NaiveDate::from_ymd_opt(2026, 12, 19).unwrap()];
        let mut partial = model.clone();
        partial.times.remove(&PrayerName::Dhuhr);
        let events = calendar_events(&[model, model, &partial]);
        // Same schedule passed twice is deduplicated; the partial schedule adds no duplicate Fajr
        // and has no Dhuhr event.
        assert_eq!(events.len(), 6);
        assert!(events.iter().all(|e| !e.summary.ends_with("Dhuhr")
            || e.uid.contains(&model.receipt.schedule_fingerprint)));
        assert!(events.windows(2).all(|w| w[0].start_utc <= w[1].start_utc));
        assert_eq!(freshness_label(Freshness::Cached), "cached");
    }
}
