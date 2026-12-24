//! Owns `today.json` and the source priority: valid cache, then online provider, then offline
//! calculation. No historical data is stored.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, Utc};
use prayer_engine::{
    DailySchedule, PrayerName, ProviderTimings, ScheduleOrigin, ScheduleResult, find_timezone,
    tz::local_date,
};
use settings::{AppSettings, DailyTimesCache};

use crate::cancel::CancelToken;
use crate::error_keys::ErrorKeys;
use crate::provider::{PrayerTimeProvider, ProviderRequest};

type Logger = Arc<dyn Fn(&str) + Send + Sync>;

fn no_log(_: &str) {}

/// Owns `today.json` and coordinates the online and offline providers.
pub struct DailyPrayerService {
    online: Arc<dyn PrayerTimeProvider>,
    offline: Arc<dyn PrayerTimeProvider>,
    cache_path: PathBuf,
    log: Logger,
}

impl DailyPrayerService {
    pub fn new(
        online: Arc<dyn PrayerTimeProvider>,
        offline: Arc<dyn PrayerTimeProvider>,
        cache_path: impl Into<PathBuf>,
    ) -> Self {
        Self {
            online,
            offline,
            cache_path: cache_path.into(),
            log: Arc::new(no_log),
        }
    }

    /// Routes diagnostic messages to `log` (in the app this is the rolling log file).
    pub fn with_logger(mut self, log: Arc<dyn Fn(&str) + Send + Sync>) -> Self {
        self.log = log;
        self
    }

    pub fn cache_path(&self) -> &Path {
        &self.cache_path
    }

    /// Local calendar date in the configured time zone.
    pub fn get_local_date(utc_now: DateTime<Utc>, timezone: &str) -> Option<NaiveDate> {
        let tz = find_timezone(timezone)?;
        Some(local_date(utc_now, tz))
    }

    fn local_date_or_err(
        &self,
        settings: &AppSettings,
        utc_now: DateTime<Utc>,
    ) -> Result<NaiveDate, String> {
        Self::get_local_date(utc_now, &settings.Timezone)
            .ok_or_else(|| ErrorKeys::INVALID_TIMEZONE.to_string())
    }

    /// True when `today.json` exists and matches today's date and the current configuration.
    pub fn has_valid_cache_for(&self, settings: &AppSettings, utc_now: DateTime<Utc>) -> bool {
        let Ok(today) = self.local_date_or_err(settings, utc_now) else {
            return false;
        };
        Self::is_cache_valid(self.read_cache().as_ref(), settings, today)
    }

    /// Returns today's schedule. Uses the cache first, then the online provider, then local
    /// calculation.
    pub fn get_today(
        &self,
        settings: &AppSettings,
        utc_now: DateTime<Utc>,
        force_refresh: bool,
        cancel: &CancelToken,
    ) -> ScheduleResult {
        let today = self.local_date_or_err(settings, utc_now)?;
        if !settings.has_valid_coordinates() {
            return Err(ErrorKeys::MISSING_COORDINATES.into());
        }

        let existing = self.read_cache();
        let has_valid_cache = Self::is_cache_valid(existing.as_ref(), settings, today);
        if has_valid_cache && !force_refresh {
            return Ok(Self::build_schedule(
                existing.as_ref().expect("valid cache exists"),
                settings,
                true,
            ));
        }

        let latitude = settings.Latitude.unwrap_or(0.0);
        let longitude = settings.Longitude.unwrap_or(0.0);

        // 1. Online provider.
        let request = ProviderRequest {
            date: today,
            latitude,
            longitude,
            timezone: settings.Timezone.clone(),
            method: settings.Method,
            school: settings.AsrSchool,
            high_latitude_rule: settings.HighLatitudeRule,
            cancel: cancel.clone(),
        };
        let online = self.online.get_timings(&request);
        if cancel.is_cancelled() {
            return Err(ErrorKeys::CANCELLED.into());
        }

        if let Ok(timings) = online {
            let cache = Self::create_cache(
                today,
                settings,
                &timings,
                ScheduleOrigin::OnlineProvider,
                utc_now,
            );
            self.try_write_cache(&cache);
            return Ok(Self::build_schedule(&cache, settings, false));
        }

        let error_key = online
            .err()
            .unwrap_or_else(|| ErrorKeys::NETWORK_UNAVAILABLE.to_string());
        (self.log)(&format!(
            "Online provider not available ({error_key}). Trying offline calculation."
        ));
        if cancel.is_cancelled() {
            return Err(ErrorKeys::CANCELLED.into());
        }

        // 2. Offline calculation.
        let offline = self.offline.get_timings(&request);
        if cancel.is_cancelled() {
            return Err(ErrorKeys::CANCELLED.into());
        }
        if let Ok(timings) = offline {
            let cache = Self::create_cache(
                today,
                settings,
                &timings,
                ScheduleOrigin::OfflineCalculation,
                utc_now,
            );
            self.try_write_cache(&cache);
            return Ok(Self::build_schedule(&cache, settings, false));
        }

        // A forced refresh that fails keeps a valid same-day cache instead of losing today's schedule.
        if has_valid_cache {
            return Ok(Self::build_schedule(
                existing.as_ref().expect("valid cache exists"),
                settings,
                true,
            ));
        }

        Err(offline
            .err()
            .unwrap_or_else(|| ErrorKeys::CALCULATION_FAILED.to_string()))
    }

    /// Calculates tomorrow's schedule in memory (offline). Used after Isha to show the next Fajr.
    /// Nothing is written to disk.
    pub fn get_tomorrow(
        &self,
        settings: &AppSettings,
        utc_now: DateTime<Utc>,
        cancel: &CancelToken,
    ) -> ScheduleResult {
        let today = self.local_date_or_err(settings, utc_now)?;
        if !settings.has_valid_coordinates() {
            return Err(ErrorKeys::MISSING_COORDINATES.into());
        }
        let tomorrow = today + Duration::days(1);
        let request = ProviderRequest {
            date: tomorrow,
            latitude: settings.Latitude.unwrap_or(0.0),
            longitude: settings.Longitude.unwrap_or(0.0),
            timezone: settings.Timezone.clone(),
            method: settings.Method,
            school: settings.AsrSchool,
            high_latitude_rule: settings.HighLatitudeRule,
            cancel: cancel.clone(),
        };
        let result = self.offline.get_timings(&request);
        if cancel.is_cancelled() {
            return Err(ErrorKeys::CANCELLED.into());
        }
        match result {
            Ok(timings) => {
                let cache = Self::create_cache(
                    tomorrow,
                    settings,
                    &timings,
                    ScheduleOrigin::OfflineCalculation,
                    utc_now,
                );
                Ok(Self::build_schedule(&cache, settings, false))
            }
            Err(error) => Err(error),
        }
    }

    /// Reads `today.json`. A damaged file is renamed and treated as missing.
    pub fn read_cache(&self) -> Option<DailyTimesCache> {
        if !self.cache_path.exists() {
            return None;
        }
        let text = match fs::read_to_string(&self.cache_path) {
            Ok(text) => text,
            Err(_) => {
                (self.log)("Cache file could not be read: IoError");
                self.try_move_corrupt_cache();
                return None;
            }
        };
        // `null` deserializes to no cache in the original without being treated as corrupt.
        if text.trim() == "null" {
            return None;
        }
        match DailyTimesCache::from_json_str(&text) {
            Ok(cache) => Some(cache),
            Err(_) => {
                (self.log)("Cache file could not be read: JsonException");
                self.try_move_corrupt_cache();
                None
            }
        }
    }

    /// Writes `today.json` atomically: a temporary file replaces the old cache only when complete.
    pub fn try_write_cache(&self, cache: &DailyTimesCache) -> bool {
        let result = (|| -> std::io::Result<()> {
            if let Some(directory) = self.cache_path.parent()
                && !directory.as_os_str().is_empty()
            {
                fs::create_dir_all(directory)?;
            }
            let mut temp = self.cache_path.clone().into_os_string();
            temp.push(".tmp");
            let temp_path = PathBuf::from(temp);
            let json = serde_json::to_string_pretty(cache)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            fs::write(&temp_path, json)?;
            fs::rename(&temp_path, &self.cache_path)?;
            Ok(())
        })();
        match result {
            Ok(()) => true,
            Err(error) => {
                (self.log)(&format!(
                    "Cache file could not be written: {}",
                    error.kind()
                ));
                false
            }
        }
    }

    fn try_move_corrupt_cache(&self) {
        if !self.cache_path.exists() {
            return;
        }
        let backup = format!(
            "{}.corrupt-{}",
            self.cache_path.display(),
            Local::now().format("%Y%m%d-%H%M%S")
        );
        if fs::rename(&self.cache_path, PathBuf::from(&backup)).is_err() {
            (self.log)("Damaged cache file could not be renamed.");
            return;
        }
        // Keep only the freshly renamed copy: older damaged caches are useless and would
        // otherwise accumulate in the data folder forever.
        let Some(directory) = self.cache_path.parent() else {
            return;
        };
        let Some(name) = self.cache_path.file_name() else {
            return;
        };
        let prefix = format!("{}.corrupt-", name.to_string_lossy());
        let newest = PathBuf::from(&backup)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Ok(entries) = fs::read_dir(directory) {
            for entry in entries.flatten() {
                let file_name = entry.file_name();
                let file_name = file_name.to_string_lossy();
                if file_name.starts_with(&prefix) && file_name != newest {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }

    /// True when a cache belongs to `today` and matches the current schedule configuration.
    pub fn is_cache_valid(
        cache: Option<&DailyTimesCache>,
        settings: &AppSettings,
        today: NaiveDate,
    ) -> bool {
        let Some(cache) = cache else {
            return false;
        };
        if cache.SchemaVersion != DailyTimesCache::current_schema_version() {
            return false;
        }
        if cache.Date != format_date(today) {
            return false;
        }
        if !cache.Timezone.eq_ignore_ascii_case(&settings.Timezone) {
            return false;
        }
        let (Some(latitude), Some(longitude)) = (settings.Latitude, settings.Longitude) else {
            return false;
        };
        if (cache.Latitude - latitude).abs() > 0.0005
            || (cache.Longitude - longitude).abs() > 0.0005
        {
            return false;
        }
        if cache.Method != settings.Method
            || cache.AsrSchool != settings.AsrSchool
            || cache.HighLatitudeRule != settings.HighLatitudeRule
        {
            return false;
        }
        if !cache.enums_defined {
            return false;
        }
        for prayer in PrayerName::ALL {
            if cache.try_parse(prayer).is_none() {
                return false;
            }
        }
        true
    }

    /// Applies user minute adjustments and converts cache strings to local wall-clock DateTimes.
    pub fn build_schedule(
        cache: &DailyTimesCache,
        settings: &AppSettings,
        from_cache: bool,
    ) -> DailySchedule {
        let date = parse_cache_date(&cache.Date)
            .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).expect("valid date"));
        let mut times: BTreeMap<PrayerName, NaiveDateTime> = BTreeMap::new();
        for prayer in PrayerName::ALL {
            let Some(time) = cache.try_parse(prayer) else {
                continue;
            };
            let mut local = date.and_time(time);
            if prayer != PrayerName::Sunrise {
                local += Duration::minutes(i64::from(settings.Adjustments.get(prayer)));
            }
            times.insert(prayer, local);
        }

        // In high-latitude modes Isha can pass local midnight. It belongs to the night after Maghrib.
        if let (Some(isha), Some(maghrib)) = (
            times.get(&PrayerName::Isha).copied(),
            times.get(&PrayerName::Maghrib).copied(),
        ) && isha <= maghrib
        {
            times.insert(PrayerName::Isha, isha + Duration::days(1));
        }

        DailySchedule::new(
            date,
            cache.Timezone.clone(),
            times,
            cache.Origin,
            from_cache,
            cache.RetrievedUtc,
        )
    }

    /// Creates the cache entry for one provider result.
    pub fn create_cache(
        date: NaiveDate,
        settings: &AppSettings,
        timings: &ProviderTimings,
        origin: ScheduleOrigin,
        utc_now: DateTime<Utc>,
    ) -> DailyTimesCache {
        let mut cache = DailyTimesCache {
            SchemaVersion: DailyTimesCache::current_schema_version(),
            Date: format_date(date),
            Timezone: settings.Timezone.clone(),
            Latitude: settings.Latitude.unwrap_or(0.0),
            Longitude: settings.Longitude.unwrap_or(0.0),
            Method: settings.Method,
            AsrSchool: settings.AsrSchool,
            HighLatitudeRule: settings.HighLatitudeRule,
            Origin: origin,
            RetrievedUtc: utc_now,
            enums_defined: true,
            ..DailyTimesCache::default()
        };
        for prayer in PrayerName::ALL {
            cache.set(prayer, format_hh_mm(timings.get(prayer)));
        }
        cache
    }
}

/// `yyyy-MM-dd` with ASCII digits.
pub fn format_date(date: NaiveDate) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// Parses `yyyy-MM-dd` strictly.
pub fn parse_cache_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

fn format_hh_mm(time: chrono::NaiveTime) -> String {
    use chrono::Timelike;
    format!("{:02}:{:02}", time.hour(), time.minute())
}
