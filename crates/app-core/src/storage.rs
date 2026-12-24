//! Durable local data: atomic JSON writes, backup recovery and an offline month/year schedule
//! cache keyed by a fingerprint of everything that affects the calculation.
//!
//! The cache stores UTC instants plus the original civil date and timezone. Serving from the
//! cache always labels the schedule as `Cached`; it never pretends to be live/online data.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use prayer_engine::PrayerName;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::seasonal::{self, MAX_PLAN_DAYS, SeasonalRuleSet};
use crate::trust::{Freshness, ScheduleModel, StableHasher};
use settings::AppSettings;

pub const CACHE_SCHEMA_VERSION: u32 = 1;

/// A load result that distinguishes a clean load from backup recovery and corruption.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadState<T> {
    /// Primary file loaded successfully.
    Loaded(T),
    /// Primary was corrupt and the backup was valid; primary has been repaired from the backup.
    Recovered(T),
    /// Neither file exists.
    Missing,
    /// Primary and backup are both unusable (or a schema/key check failed).
    Invalid(String),
}

impl<T> LoadState<T> {
    pub fn into_option(self) -> Option<T> {
        match self {
            LoadState::Loaded(value) | LoadState::Recovered(value) => Some(value),
            LoadState::Missing | LoadState::Invalid(_) => None,
        }
    }

    pub fn is_recovered(&self) -> bool {
        matches!(self, LoadState::Recovered(_))
    }
}

/// Path of the previous known-good backup for `path`.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".bak");
    path.with_file_name(name)
}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(format!(".tmp-{}", std::process::id()));
    path.with_file_name(name)
}

/// Writes `bytes` to a sibling temp file, flushes it to disk, then renames it over `path`.
/// The previous file (if any) is copied to the `.bak` sibling first.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    if path.exists()
        && let Ok(previous) = fs::read(path)
    {
        let backup = backup_path(path);
        replace_file(&backup, &previous)?;
    }
    replace_file(path, bytes)
}

/// Writes without changing the backup. Used for repairing the primary from a known-good backup.
fn replace_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = temp_path(path);
    let write_result = (|| -> io::Result<()> {
        use std::io::Write;
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = fs::remove_file(&tmp);
            Err(err)
        }
    }
}

/// Reads a JSON document with backup recovery. When the primary is corrupt but the backup is
/// valid, the primary is repaired from the backup and `Recovered` is returned.
pub fn load_json_with_recovery<T>(path: &Path) -> LoadState<T>
where
    T: Serialize + DeserializeOwned,
{
    let primary_exists = path.exists();
    let primary_bytes = if primary_exists {
        match fs::read(path) {
            Ok(bytes) => Some(bytes),
            Err(_) => Some(Vec::new()),
        }
    } else {
        None
    };
    if let Some(bytes) = &primary_bytes
        && let Ok(value) = serde_json::from_slice::<T>(bytes)
    {
        return LoadState::Loaded(value);
    }
    let backup = backup_path(path);
    if let Ok(backup_bytes) = fs::read(&backup)
        && let Ok(value) = serde_json::from_slice::<T>(&backup_bytes)
    {
        // Repair the primary with exactly the bytes of the valid backup.
        let _ = replace_file(path, &backup_bytes);
        return LoadState::Recovered(value);
    }
    if primary_exists {
        LoadState::Invalid(format!(
            "{} is not valid JSON for the expected document",
            path.display()
        ))
    } else {
        LoadState::Missing
    }
}

/// Writes a JSON document atomically (pretty-printed for stable diffs).
pub fn save_json_atomic<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    write_atomic(path, &bytes)
}

/// Stable key describing everything that affects calculated schedules. Any change to location,
/// timezone, method, school, high-latitude rule, manual/seasonal adjustments or engine version
/// produces a different key, so stale cache entries are never served.
pub fn cache_key(settings: &AppSettings, rules: &SeasonalRuleSet) -> String {
    let mut hasher = StableHasher::new();
    hasher.write(b"schedule-cache-v1");
    hasher.write(prayer_engine::ENGINE_VERSION.as_bytes());
    hasher.write(settings.Timezone.trim().to_ascii_lowercase().as_bytes());
    hasher.write(
        &settings
            .Latitude
            .unwrap_or(f64::NAN)
            .to_bits()
            .to_le_bytes(),
    );
    hasher.write(
        &settings
            .Longitude
            .unwrap_or(f64::NAN)
            .to_bits()
            .to_le_bytes(),
    );
    hasher.write(settings.Method.as_str().as_bytes());
    hasher.write(settings.AsrSchool.as_str().as_bytes());
    hasher.write(settings.HighLatitudeRule.as_str().as_bytes());
    for prayer in PrayerName::OBLIGATORY {
        hasher.write(prayer.as_str().as_bytes());
        hasher.write(&settings.Adjustments.get(prayer).to_le_bytes());
    }
    hasher.write(rules.fingerprint().as_bytes());
    format!("{:016x}", hasher.finish())
}

/// Offline cache of calculated days for a month/year, bound to one [`cache_key`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OfflineCalendarCache {
    pub schema_version: u32,
    pub key: String,
    pub timezone: String,
    /// Days that calculated successfully, keyed by civil date.
    pub days: BTreeMap<NaiveDate, ScheduleModel>,
    /// Dates that could not be calculated (for example polar day), with the structured reason.
    /// Missing days are never fabricated.
    #[serde(default)]
    pub failures: BTreeMap<NaiveDate, String>,
}

/// A calendar day either resolved from cache/generation or explicitly unavailable.
#[derive(Clone, Debug, PartialEq)]
pub enum CalendarDay {
    Available(Box<ScheduleModel>),
    Unavailable(String),
}

impl OfflineCalendarCache {
    pub fn new(key: impl Into<String>, timezone: impl Into<String>) -> Self {
        Self {
            schema_version: CACHE_SCHEMA_VERSION,
            key: key.into(),
            timezone: timezone.into(),
            days: BTreeMap::new(),
            failures: BTreeMap::new(),
        }
    }

    /// Generates an offline cache for `[first, last]` inclusive (at most [`MAX_PLAN_DAYS`].
    /// Dates that cannot be calculated are recorded in `failures`.
    pub fn generate(
        settings: &AppSettings,
        first: NaiveDate,
        last: NaiveDate,
        now: DateTime<Utc>,
        rules: &SeasonalRuleSet,
    ) -> Result<Self, String> {
        let rule_errors = rules.validate();
        if !rule_errors.is_empty() {
            return Err(format!(
                "invalid seasonal rules: {}",
                rule_errors.join("; ")
            ));
        }
        if last < first {
            return Err("last date is before first date".into());
        }
        if (last - first).num_days() + 1 > MAX_PLAN_DAYS as i64 {
            return Err(format!("offline cache is limited to {MAX_PLAN_DAYS} days"));
        }
        let key = cache_key(settings, rules);
        let mut cache = Self::new(key, settings.Timezone.clone());
        let mut date = first;
        loop {
            match seasonal::schedule_for_date(
                settings,
                date,
                now,
                Freshness::CalculatedOnDevice,
                rules,
            ) {
                Ok(model) => {
                    cache.days.insert(date, model);
                }
                Err(reason) => {
                    cache.failures.insert(date, reason);
                }
            }
            if date >= last {
                break;
            }
            match date.succ_opt() {
                Some(next) => date = next,
                None => break,
            }
        }
        Ok(cache)
    }

    fn usable(&self, expected_key: &str) -> bool {
        self.schema_version == CACHE_SCHEMA_VERSION && self.key == expected_key
    }

    /// Serves one day from the cache. The returned copy is always labelled `Cached`, even though
    /// the stored copy was originally calculated on device.
    pub fn serve(&self, date: NaiveDate, expected_key: &str) -> Option<ScheduleModel> {
        if !self.usable(expected_key) {
            return None;
        }
        let mut model = self.days.get(&date)?.clone();
        model.receipt.freshness = Freshness::Cached;
        Some(model)
    }

    /// Looks up a date for display: an explicit failure reason is kept separate from absence.
    pub fn lookup(&self, date: NaiveDate, expected_key: &str) -> Option<CalendarDay> {
        if !self.usable(expected_key) {
            return None;
        }
        if let Some(model) = self.serve(date, expected_key) {
            return Some(CalendarDay::Available(Box::new(model)));
        }
        self.failures
            .get(&date)
            .cloned()
            .map(CalendarDay::Unavailable)
    }

    /// Sorted dates available in `month` (1..=12) of `year`.
    pub fn month_dates(&self, year: i32, month: u32, expected_key: &str) -> Vec<NaiveDate> {
        if !self.usable(expected_key) {
            return Vec::new();
        }
        self.days
            .keys()
            .copied()
            .filter(|d| d.year() == year && d.month() == month)
            .collect()
    }

    /// Sorted dates available in `year`.
    pub fn year_dates(&self, year: i32, expected_key: &str) -> Vec<NaiveDate> {
        if !self.usable(expected_key) {
            return Vec::new();
        }
        self.days
            .keys()
            .copied()
            .filter(|d| d.year() == year)
            .collect()
    }

    /// Removes days and failures before `cutoff` to keep the cache bounded.
    pub fn prune_before(&mut self, cutoff: NaiveDate) -> usize {
        let before = self.days.len() + self.failures.len();
        self.days.retain(|date, _| *date >= cutoff);
        self.failures.retain(|date, _| *date >= cutoff);
        before - (self.days.len() + self.failures.len())
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        save_json_atomic(path, self)
    }

    /// Loads a cache file, rejecting a different cache key/schema even after backup recovery.
    pub fn load(path: &Path, expected_key: &str) -> LoadState<Self> {
        let (cache, recovered) = match load_json_with_recovery::<Self>(path) {
            LoadState::Loaded(cache) => (cache, false),
            LoadState::Recovered(cache) => (cache, true),
            LoadState::Missing => return LoadState::Missing,
            LoadState::Invalid(error) => return LoadState::Invalid(error),
        };
        if cache.schema_version != CACHE_SCHEMA_VERSION {
            return LoadState::Invalid(format!(
                "cache schema version {} is not supported (expected {CACHE_SCHEMA_VERSION})",
                cache.schema_version
            ));
        }
        if cache.key != expected_key {
            return LoadState::Invalid("cache key mismatch: settings changed".into());
        }
        if recovered {
            LoadState::Recovered(cache)
        } else {
            LoadState::Loaded(cache)
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use prayer_engine::CalculationMethod;
    use std::sync::atomic::{AtomicU32, Ordering};

    static NEXT_DIR: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let id = NEXT_DIR.fetch_add(1, Ordering::SeqCst);
            let dir = std::env::temp_dir().join(format!(
                "slahtime-app-core-test-{}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn settings() -> AppSettings {
        let mut s = AppSettings::default();
        s.Country = "United Kingdom".into();
        s.City = "London".into();
        s.Latitude = Some(51.5074);
        s.Longitude = Some(-0.1278);
        s.Timezone = "Europe/London".into();
        s.Method = CalculationMethod::MuslimWorldLeague;
        s
    }

    #[test]
    fn atomic_write_creates_backup_and_leaves_no_temp_files() {
        let dir = TempDir::new();
        let path = dir.path("data.json");
        write_atomic(&path, b"{\"value\":1}").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"{\"value\":1}");
        assert!(!backup_path(&path).exists());
        write_atomic(&path, b"{\"value\":2}").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"{\"value\":2}");
        assert_eq!(fs::read(backup_path(&path)).unwrap(), b"{\"value\":1}");
        let leftovers: Vec<_> = fs::read_dir(&dir.0)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn corrupt_primary_recovers_from_backup_and_repairs_primary() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Doc {
            value: i32,
        }
        let dir = TempDir::new();
        let path = dir.path("doc.json");
        save_json_atomic(&path, &Doc { value: 1 }).unwrap();
        save_json_atomic(&path, &Doc { value: 2 }).unwrap(); // backup = value 1
        fs::write(&path, b"not json{{{").unwrap();

        match load_json_with_recovery::<Doc>(&path) {
            LoadState::Recovered(doc) => assert_eq!(doc, Doc { value: 1 }),
            other => panic!("expected recovery, got {other:?}"),
        }
        // Primary was repaired from the backup.
        let repaired: Doc = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(repaired, Doc { value: 1 });
        // A clean load now succeeds.
        assert!(matches!(
            load_json_with_recovery::<Doc>(&path),
            LoadState::Loaded(Doc { value: 1 })
        ));

        // Missing file is reported as missing, and dual corruption as invalid.
        assert!(matches!(
            load_json_with_recovery::<Doc>(&dir.path("absent.json")),
            LoadState::Missing
        ));
        fs::write(&path, b"broken").unwrap();
        fs::write(backup_path(&path), b"also broken").unwrap();
        assert!(matches!(
            load_json_with_recovery::<Doc>(&path),
            LoadState::Invalid(_)
        ));
    }

    #[test]
    fn cache_key_changes_with_any_calculation_input() {
        let base = settings();
        let rules = SeasonalRuleSet::default();
        let key = cache_key(&base, &rules);
        let mut other = base.clone();
        other.Method = CalculationMethod::UmmAlQura;
        assert_ne!(key, cache_key(&other, &rules));
        let mut school = base.clone();
        school.AsrSchool = prayer_engine::AsrSchool::Hanafi;
        assert_ne!(key, cache_key(&school, &rules));
        let mut tz = base.clone();
        tz.Timezone = "Europe/Paris".into();
        assert_ne!(key, cache_key(&tz, &rules));
        let mut adj = base.clone();
        adj.Adjustments.Fajr = 1;
        assert_ne!(key, cache_key(&adj, &rules));
        let rule = SeasonalRuleSet {
            rules: vec![crate::seasonal::SeasonalRule::ramadan_isha_example()],
        };
        assert_ne!(key, cache_key(&base, &rule));
        assert_eq!(key, cache_key(&base, &SeasonalRuleSet::default()));
        assert_eq!(key.len(), 16);
    }

    #[test]
    fn generated_month_is_complete_and_served_as_cached() {
        let settings = settings();
        let rules = SeasonalRuleSet::default();
        let key = cache_key(&settings, &rules);
        let now = Utc::now();
        let first = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let last = NaiveDate::from_ymd_opt(2026, 1, 31).unwrap();
        let cache = OfflineCalendarCache::generate(&settings, first, last, now, &rules).unwrap();
        assert!(cache.failures.is_empty());
        assert_eq!(cache.days.len(), 31);
        assert_eq!(cache.month_dates(2026, 1, &key).len(), 31);
        assert_eq!(cache.year_dates(2026, &key).len(), 31);
        assert!(cache.month_dates(2026, 2, &key).is_empty());

        let served = cache.serve(first, &key).unwrap();
        assert_eq!(served.receipt.freshness, Freshness::Cached);
        assert_eq!(
            cache.days[&first].receipt.freshness,
            Freshness::CalculatedOnDevice
        );
        // Every stored time carries the UTC + local representation for the civil date.
        for (date, model) in &cache.days {
            assert_eq!(model.civil_date, *date);
            assert_eq!(model.timezone, "Europe/London");
            for prayer in PrayerName::ALL {
                let t = model.get(prayer).unwrap();
                assert_eq!(t.effective_utc.timestamp_subsec_nanos(), 0);
                assert_eq!(
                    t.effective_utc
                        .with_timezone(&prayer_engine::find_timezone("Europe/London").unwrap())
                        .naive_local(),
                    t.effective_local
                );
            }
        }
        assert!(cache.serve(first, "wrong-key").is_none());
        assert!(matches!(
            cache.lookup(first, &key),
            Some(CalendarDay::Available(_))
        ));

        let mut pruned = cache.clone();
        let removed = pruned.prune_before(NaiveDate::from_ymd_opt(2026, 1, 20).unwrap());
        assert_eq!(removed, 19);
        assert_eq!(pruned.days.len(), 12);
    }

    #[test]
    fn failed_dates_are_recorded_as_unavailable_not_fabricated() {
        let mut polar = settings();
        polar.City = "Longyearbyen".into();
        polar.Country = "Norway".into();
        polar.Latitude = Some(78.2232);
        polar.Longitude = Some(15.6267);
        polar.Timezone = "Arctic/Longyearbyen".into();
        let rules = SeasonalRuleSet::default();
        let cache = OfflineCalendarCache::generate(
            &polar,
            NaiveDate::from_ymd_opt(2026, 6, 19).unwrap(),
            NaiveDate::from_ymd_opt(2026, 6, 23).unwrap(),
            Utc::now(),
            &rules,
        )
        .unwrap();
        assert!(
            cache.days.is_empty(),
            "no times may be invented during polar day"
        );
        assert_eq!(cache.failures.len(), 5);
        let key = cache_key(&polar, &rules);
        assert!(matches!(
            cache.lookup(NaiveDate::from_ymd_opt(2026, 6, 21).unwrap(), &key),
            Some(CalendarDay::Unavailable(reason)) if reason == "no_solar_solution"
        ));
    }

    #[test]
    fn generation_limits_and_invalid_ranges_are_rejected() {
        let settings = settings();
        let rules = SeasonalRuleSet::default();
        let now = Utc::now();
        assert!(
            OfflineCalendarCache::generate(
                &settings,
                NaiveDate::from_ymd_opt(2026, 1, 2).unwrap(),
                NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
                now,
                &rules
            )
            .is_err()
        );
        assert!(
            OfflineCalendarCache::generate(
                &settings,
                NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
                NaiveDate::from_ymd_opt(2027, 6, 1).unwrap(),
                now,
                &rules
            )
            .is_err()
        );
        let mut invalid = SeasonalRuleSet {
            rules: vec![crate::seasonal::SeasonalRule::ramadan_isha_example()],
        };
        invalid.rules[0].offsets.insert(PrayerName::Fajr, 0);
        assert!(
            OfflineCalendarCache::generate(
                &settings,
                NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
                NaiveDate::from_ymd_opt(2026, 1, 2).unwrap(),
                now,
                &invalid
            )
            .is_err()
        );
    }

    #[test]
    fn cache_roundtrips_through_disk_and_rejects_other_keys() {
        let dir = TempDir::new();
        let path = dir.path("cache").join("schedule-cache.json");
        let settings = settings();
        let rules = SeasonalRuleSet::default();
        let key = cache_key(&settings, &rules);
        let cache = OfflineCalendarCache::generate(
            &settings,
            NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
            NaiveDate::from_ymd_opt(2026, 2, 28).unwrap(),
            Utc::now(),
            &rules,
        )
        .unwrap();
        cache.save(&path).unwrap();
        match OfflineCalendarCache::load(&path, &key) {
            LoadState::Loaded(loaded) => assert_eq!(loaded, cache),
            other => panic!("expected loaded cache, got {other:?}"),
        }
        assert!(matches!(
            OfflineCalendarCache::load(&path, "another-key"),
            LoadState::Invalid(_)
        ));
        assert!(matches!(
            OfflineCalendarCache::load(&dir.path("missing.json"), &key),
            LoadState::Missing
        ));

        // Corrupt primary after a newer save: backup recovers and still validates its key.
        let mut newer = cache.clone();
        newer.days.clear();
        newer.save(&path).unwrap(); // backup = original cache
        fs::write(&path, b"{broken").unwrap();
        match OfflineCalendarCache::load(&path, &key) {
            LoadState::Recovered(recovered) => assert_eq!(recovered, cache),
            other => panic!("expected recovered cache, got {other:?}"),
        }
    }
}
