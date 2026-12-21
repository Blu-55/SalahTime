//! Shared helpers for app-core integration tests.

#![allow(dead_code, non_snake_case)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use app_core::provider::{PrayerTimeProvider, ProviderRequest};
use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use prayer_engine::{
    AsrSchool, CalculationMethod, DailySchedule, HighLatitudeRule, PrayerName, ProviderResult,
    ProviderTimings, ScheduleOrigin,
};
use settings::AppSettings;

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir()
            .join("SalahTimeRustTests")
            .join(format!("core-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn utc_now() -> DateTime<Utc> {
    // 19-12-2026 10:00 UTC = 10:00 in London (winter).
    DateTime::from_timestamp(1_797_674_400, 0).expect("valid timestamp")
}

/// 2026-12-19 10:00:00 UTC.
pub const UTC_NOW_SECONDS: i64 = 1_797_674_400;

pub fn utc_at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    use chrono::TimeZone;
    Utc.with_ymd_and_hms(year, month, day, hour, minute, 0)
        .unwrap()
}

pub fn london_settings() -> AppSettings {
    AppSettings {
        Language: "en".into(),
        Country: "United Kingdom".into(),
        City: "London".into(),
        Latitude: Some(51.5074),
        Longitude: Some(-0.1278),
        Timezone: "Europe/London".into(),
        Method: CalculationMethod::MuslimWorldLeague,
        AsrSchool: AsrSchool::Standard,
        HighLatitudeRule: HighLatitudeRule::None,
        IsConfigured: true,
        ..AppSettings::default()
    }
}

pub fn london_timings() -> ProviderTimings {
    ProviderTimings {
        fajr: hm(5, 58),
        sunrise: hm(8, 3),
        dhuhr: hm(11, 58),
        asr: hm(13, 37),
        maghrib: hm(15, 53),
        isha: hm(17, 50),
    }
}

pub fn hm(hour: u32, minute: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(hour, minute, 0).unwrap()
}

pub fn ndt(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(year, month, day)
        .unwrap()
        .and_time(hm(hour, minute))
}

pub type ProviderFn = dyn Fn(&ProviderRequest) -> ProviderResult + Send + Sync;

/// Recording fake provider mirroring the original `FakeProvider`.
pub struct FakeProvider {
    result: Box<ProviderFn>,
    name: String,
    pub call_count: AtomicUsize,
    pub last_date: Mutex<Option<NaiveDate>>,
}

impl FakeProvider {
    pub fn new(
        name: &str,
        result: impl Fn(&ProviderRequest) -> ProviderResult + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            result: Box::new(result),
            name: name.to_string(),
            call_count: AtomicUsize::new(0),
            last_date: Mutex::new(None),
        })
    }

    pub fn calls(&self) -> usize {
        self.call_count.load(Ordering::SeqCst)
    }
}

impl PrayerTimeProvider for FakeProvider {
    fn name(&self) -> &str {
        &self.name
    }

    fn get_timings(&self, request: &ProviderRequest) -> ProviderResult {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        *self.last_date.lock().unwrap() = Some(request.date);
        (self.result)(request)
    }
}

pub fn working_online() -> Arc<FakeProvider> {
    FakeProvider::new("Online", |_| Ok(london_timings()))
}

pub fn failing_online() -> Arc<FakeProvider> {
    FakeProvider::new("Online", |_| {
        Err(app_core::ErrorKeys::NETWORK_UNAVAILABLE.into())
    })
}

pub fn working_offline() -> Arc<FakeProvider> {
    FakeProvider::new("Offline", |request| {
        let tz = prayer_engine::find_timezone("Europe/London").unwrap();
        let t = prayer_engine::calculate_timings(
            request.date,
            51.5074,
            -0.1278,
            tz,
            CalculationMethod::MuslimWorldLeague,
            AsrSchool::Standard,
            HighLatitudeRule::None,
        )
        .ok_or_else(|| app_core::ErrorKeys::CALCULATION_FAILED.to_string())?;
        Ok(t)
    })
}

pub fn failing_offline() -> Arc<FakeProvider> {
    FakeProvider::new("Offline", |_| {
        Err(app_core::ErrorKeys::CALCULATION_FAILED.into())
    })
}

/// Mirrors `PrayerPlannerTests.MakeSchedule`.
pub fn make_schedule(date: NaiveDate) -> DailySchedule {
    let mut times = BTreeMap::new();
    times.insert(PrayerName::Fajr, date.and_time(hm(5, 58)));
    times.insert(PrayerName::Sunrise, date.and_time(hm(8, 3)));
    times.insert(PrayerName::Dhuhr, date.and_time(hm(11, 58)));
    times.insert(PrayerName::Asr, date.and_time(hm(13, 37)));
    times.insert(PrayerName::Maghrib, date.and_time(hm(15, 53)));
    times.insert(PrayerName::Isha, date.and_time(hm(17, 50)));
    DailySchedule::new(
        date,
        "Europe/London",
        times,
        ScheduleOrigin::OnlineProvider,
        false,
        utc_at(2026, 12, 19, 6, 0),
    )
}
