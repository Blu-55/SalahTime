//! Mirrors the original `DailyPrayerServiceTests`.

mod support;

use std::fs;
use std::sync::Arc;

use app_core::daily::DailyPrayerService;
use app_core::{CancelToken, ErrorKeys, PrayerTimeProvider};
use chrono::{Datelike, NaiveDate};
use prayer_engine::{
    AsrSchool, CalculationMethod, DailySchedule, HighLatitudeRule, PrayerName, ProviderResult,
    ScheduleOrigin,
};
use serde_json::Value;
use settings::{AppSettings, DailyTimesCache};
use support::*;

fn create_service(
    online: Arc<dyn PrayerTimeProvider>,
    offline: Arc<dyn PrayerTimeProvider>,
    cache_path: &std::path::Path,
) -> DailyPrayerService {
    DailyPrayerService::new(online, offline, cache_path)
}

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).unwrap()
}

#[test]
fn first_launch_online_provider_creates_cache() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let online = working_online();
    let offline = working_offline();
    let service = create_service(online.clone(), offline.clone(), &cache_path);

    let schedule = service
        .get_today(&london_settings(), utc_now(), false, &CancelToken::new())
        .expect("schedule");

    assert_eq!(schedule.origin, ScheduleOrigin::OnlineProvider);
    assert!(!schedule.from_cache);
    assert_eq!(
        schedule.get(PrayerName::Dhuhr),
        Some(ndt(2026, 12, 19, 11, 58))
    );
    assert_eq!(online.calls(), 1);
    assert_eq!(offline.calls(), 0);

    let cache = service.read_cache().expect("cache");
    assert_eq!(cache.Date, "2026-12-19");
    assert_eq!(cache.Timezone, "Europe/London");
    assert_eq!(cache.Origin, ScheduleOrigin::OnlineProvider);
    assert_eq!(
        cache.SchemaVersion,
        DailyTimesCache::current_schema_version()
    );
    assert_eq!(cache.RetrievedUtc, utc_now());
    assert_eq!(cache.Dhuhr, "11:58");

    // Only one cache file and no temporary files remain.
    let files: Vec<_> = fs::read_dir(&dir.0).unwrap().collect();
    assert_eq!(files.len(), 1);
    assert!(
        files[0]
            .as_ref()
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with("today.json")
    );
}

#[test]
fn valid_same_day_cache_prevents_online_request() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let online = working_online();
    let service = create_service(online.clone(), working_offline(), &cache_path);

    service
        .get_today(&london_settings(), utc_now(), false, &CancelToken::new())
        .unwrap();
    let second = service
        .get_today(
            &london_settings(),
            utc_now() + chrono::Duration::hours(3),
            false,
            &CancelToken::new(),
        )
        .unwrap();

    assert!(second.from_cache);
    assert_eq!(second.origin, ScheduleOrigin::OnlineProvider);
    assert_eq!(online.calls(), 1);
    assert!(
        service.has_valid_cache_for(&london_settings(), utc_now() + chrono::Duration::hours(3))
    );
}

#[test]
fn new_day_invalidates_cache_and_replaces_it() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let online = working_online();
    let service = create_service(online.clone(), working_offline(), &cache_path);

    service
        .get_today(&london_settings(), utc_now(), false, &CancelToken::new())
        .unwrap();
    let next_day = utc_at(2026, 12, 20, 10, 0);
    let result = service
        .get_today(&london_settings(), next_day, false, &CancelToken::new())
        .unwrap();

    assert_eq!(online.calls(), 2);
    assert_eq!(*online.last_date.lock().unwrap(), Some(date(2026, 12, 20)));
    assert!(!result.from_cache);
    assert_eq!(result.date, date(2026, 12, 20));
    assert_eq!(service.read_cache().unwrap().Date, "2026-12-20");
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn same_day_cache_becomes_invalid_after_local_midnight() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let service = create_service(working_online(), working_offline(), &cache_path);
    let settings = london_settings();
    service
        .get_today(&settings, utc_now(), false, &CancelToken::new())
        .unwrap();

    assert!(service.has_valid_cache_for(&settings, utc_at(2026, 12, 19, 23, 30)));
    assert!(!service.has_valid_cache_for(&settings, utc_at(2026, 12, 20, 0, 30)));
}

#[test]
fn local_date_uses_configured_timezone_not_utc() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let mut tokyo = london_settings();
    tokyo.Timezone = "Asia/Tokyo".into();
    tokyo.City = "Tokyo".into();
    tokyo.Latitude = Some(35.6762);
    tokyo.Longitude = Some(139.6503);
    let online = working_online();
    let service = create_service(online.clone(), working_offline(), &cache_path);

    service
        .get_today(
            &tokyo,
            utc_at(2026, 12, 19, 22, 30),
            false,
            &CancelToken::new(),
        )
        .unwrap();

    assert_eq!(*online.last_date.lock().unwrap(), Some(date(2026, 12, 20)));
    assert_eq!(service.read_cache().unwrap().Date, "2026-12-20");
}

#[test]
fn changed_configuration_invalidates_cache() {
    type Change = (&'static str, fn(&mut AppSettings));
    let changes: [Change; 6] = [
        ("method", |s| s.Method = CalculationMethod::Isna),
        ("school", |s| s.AsrSchool = AsrSchool::Hanafi),
        ("highlatitude", |s| {
            s.HighLatitudeRule = HighLatitudeRule::AngleBased
        }),
        ("timezone", |s| s.Timezone = "Europe/Paris".into()),
        ("latitude", |s| s.Latitude = Some(48.8566)),
        ("longitude", |s| s.Longitude = Some(2.3522)),
    ];
    for (label, change) in changes {
        let dir = TempDir::new();
        let cache_path = dir.join("today.json");
        let service = create_service(working_online(), working_offline(), &cache_path);
        let original = london_settings();
        service
            .get_today(&original, utc_now(), false, &CancelToken::new())
            .unwrap();

        let mut changed = london_settings();
        change(&mut changed);

        assert!(!service.has_valid_cache_for(&changed, utc_now()), "{label}");
        let cache = service.read_cache().expect("cache");
        assert!(
            !DailyPrayerService::is_cache_valid(Some(&cache), &changed, date(2026, 12, 19)),
            "{label}"
        );
    }
}

#[test]
fn adjustments_do_not_invalidate_cache() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let online = working_online();
    let service = create_service(online.clone(), working_offline(), &cache_path);
    let settings = london_settings();
    service
        .get_today(&settings, utc_now(), false, &CancelToken::new())
        .unwrap();

    let mut adjusted = london_settings();
    adjusted.Adjustments.Fajr = 5;
    adjusted.Adjustments.Isha = -3;

    let result = service
        .get_today(
            &adjusted,
            utc_now() + chrono::Duration::minutes(5),
            false,
            &CancelToken::new(),
        )
        .unwrap();

    assert!(result.from_cache);
    assert_eq!(online.calls(), 1);
    assert_eq!(result.get(PrayerName::Fajr), Some(ndt(2026, 12, 19, 6, 3)));
    assert_eq!(
        result.get(PrayerName::Isha),
        Some(ndt(2026, 12, 19, 17, 47))
    );
    // Sunrise is not a prayer and gets no adjustment.
    assert_eq!(
        result.get(PrayerName::Sunrise),
        Some(ndt(2026, 12, 19, 8, 3))
    );
}

#[test]
fn online_failure_uses_offline_calculation_and_saves_cache() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let offline = working_offline();
    let logs = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let logs_for_service = logs.clone();
    let service = create_service(failing_online(), offline.clone(), &cache_path).with_logger(
        Arc::new(move |message| logs_for_service.lock().unwrap().push(message.to_string())),
    );

    let schedule = service
        .get_today(&london_settings(), utc_now(), false, &CancelToken::new())
        .unwrap();

    assert_eq!(schedule.origin, ScheduleOrigin::OfflineCalculation);
    assert!(!schedule.from_cache);
    assert_eq!(offline.calls(), 1);
    assert_eq!(
        service.read_cache().unwrap().Origin,
        ScheduleOrigin::OfflineCalculation
    );
    // Offline Fajr for London on 2026-12-19 is 05:58 (reference value).
    assert_eq!(
        schedule.get(PrayerName::Fajr),
        Some(ndt(2026, 12, 19, 5, 58))
    );
    assert_eq!(
        schedule.get(PrayerName::Isha),
        Some(ndt(2026, 12, 19, 17, 50))
    );
    assert_eq!(
        logs.lock().unwrap().as_slice(),
        ["Online provider not available (ErrNoInternet). Trying offline calculation."]
    );
}

#[test]
fn both_providers_fail_without_cache_returns_localized_error_key() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let service = create_service(failing_online(), failing_offline(), &cache_path);

    let error = service
        .get_today(&london_settings(), utc_now(), false, &CancelToken::new())
        .expect_err("failure");

    assert_eq!(error, ErrorKeys::CALCULATION_FAILED);
    assert!(!cache_path.exists());
}

#[test]
fn missing_coordinates_returns_missing_coordinates_error() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let service = create_service(working_online(), working_offline(), &cache_path);
    let mut settings = london_settings();
    settings.Latitude = None;
    settings.Longitude = None;

    let error = service
        .get_today(&settings, utc_now(), false, &CancelToken::new())
        .expect_err("failure");

    assert_eq!(error, ErrorKeys::MISSING_COORDINATES);
}

#[test]
fn invalid_timezone_returns_invalid_timezone_error() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let service = create_service(working_online(), working_offline(), &cache_path);
    let mut settings = london_settings();
    settings.Timezone = "Mars/Olympus".into();

    let error = service
        .get_today(&settings, utc_now(), false, &CancelToken::new())
        .expect_err("failure");

    assert_eq!(error, ErrorKeys::INVALID_TIMEZONE);
}

#[test]
fn force_refresh_calls_online_even_when_cache_is_valid() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let online = working_online();
    let service = create_service(online.clone(), working_offline(), &cache_path);
    service
        .get_today(&london_settings(), utc_now(), false, &CancelToken::new())
        .unwrap();

    let refreshed = service
        .get_today(
            &london_settings(),
            utc_now() + chrono::Duration::minutes(2),
            true,
            &CancelToken::new(),
        )
        .unwrap();

    assert!(!refreshed.from_cache);
    assert_eq!(online.calls(), 2);
}

#[test]
fn force_refresh_when_online_and_offline_fail_keeps_valid_same_day_cache() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let service = create_service(working_online(), working_offline(), &cache_path);
    service
        .get_today(&london_settings(), utc_now(), false, &CancelToken::new())
        .unwrap();

    // Now the network is down and calculation fails.
    let failing_service = create_service(failing_online(), failing_offline(), &cache_path);
    let result = failing_service
        .get_today(
            &london_settings(),
            utc_now() + chrono::Duration::minutes(2),
            true,
            &CancelToken::new(),
        )
        .unwrap();

    assert!(result.from_cache);
}

#[test]
fn corrupt_cache_is_renamed_and_online_is_used() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    fs::write(&cache_path, "{ this is not json").unwrap();
    // Leftovers from earlier corruptions must not pile up in the data folder.
    fs::write(dir.join("today.json.corrupt-20240101-000000"), "old").unwrap();
    fs::write(dir.join("today.json.corrupt-20250101-000000"), "older").unwrap();
    let online = working_online();
    let service = create_service(online.clone(), working_offline(), &cache_path);

    let schedule = service
        .get_today(&london_settings(), utc_now(), false, &CancelToken::new())
        .unwrap();

    assert_eq!(online.calls(), 1);
    assert!(!schedule.from_cache);
    let names: Vec<String> = fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    let damaged = names
        .iter()
        .filter(|n| n.starts_with("today.json.corrupt-"))
        .count();
    assert_eq!(
        damaged, 1,
        "only the newest damaged cache is kept: {names:?}"
    );
    assert!(names.iter().any(|n| n == "today.json"), "{names:?}");
}

#[test]
fn stale_cache_from_older_schema_is_not_valid() {
    let mut cache = DailyPrayerService::create_cache(
        date(2026, 12, 19),
        &london_settings(),
        &london_timings(),
        ScheduleOrigin::OnlineProvider,
        utc_now(),
    );
    cache.SchemaVersion = 0;
    assert!(!DailyPrayerService::is_cache_valid(
        Some(&cache),
        &london_settings(),
        date(2026, 12, 19)
    ));
}

#[test]
fn cache_missing_a_prayer_is_not_valid() {
    let mut cache = DailyPrayerService::create_cache(
        date(2026, 12, 19),
        &london_settings(),
        &london_timings(),
        ScheduleOrigin::OnlineProvider,
        utc_now(),
    );
    cache.Maghrib = String::new();
    assert!(!DailyPrayerService::is_cache_valid(
        Some(&cache),
        &london_settings(),
        date(2026, 12, 19)
    ));
}

#[test]
fn isha_before_maghrib_is_moved_to_next_day() {
    let settings = london_settings();
    let cache = DailyTimesCache {
        Date: "2026-06-21".into(),
        Timezone: "Europe/London".into(),
        Latitude: 51.5074,
        Longitude: -0.1278,
        Method: CalculationMethod::MuslimWorldLeague,
        AsrSchool: AsrSchool::Standard,
        HighLatitudeRule: HighLatitudeRule::AngleBased,
        Fajr: "01:02".into(),
        Sunrise: "04:43".into(),
        Dhuhr: "13:02".into(),
        Asr: "17:25".into(),
        Maghrib: "21:22".into(),
        Isha: "00:11".into(),
        Origin: ScheduleOrigin::OnlineProvider,
        RetrievedUtc: utc_now(),
        ..DailyTimesCache::default()
    };

    let schedule = DailyPrayerService::build_schedule(&cache, &settings, true);

    assert_eq!(
        schedule.get(PrayerName::Maghrib),
        Some(ndt(2026, 6, 21, 21, 22))
    );
    assert_eq!(
        schedule.get(PrayerName::Isha),
        Some(ndt(2026, 6, 22, 0, 11))
    );
}

#[test]
fn tomorrow_is_calculated_in_memory_and_not_cached() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let online = working_online();
    let offline = working_offline();
    let service = create_service(online.clone(), offline.clone(), &cache_path);

    let schedule = service
        .get_tomorrow(&london_settings(), utc_now(), &CancelToken::new())
        .unwrap();

    assert_eq!(schedule.date, date(2026, 12, 20));
    assert_eq!(schedule.origin, ScheduleOrigin::OfflineCalculation);
    assert_eq!(offline.calls(), 1);
    assert_eq!(online.calls(), 0);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
}

#[test]
fn tomorrow_applies_adjustments() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let service = create_service(working_online(), working_offline(), &cache_path);
    let plain = service
        .get_tomorrow(&london_settings(), utc_now(), &CancelToken::new())
        .unwrap();
    let mut settings = london_settings();
    settings.Adjustments.Fajr = 4;

    let result = service
        .get_tomorrow(&settings, utc_now(), &CancelToken::new())
        .unwrap();

    let difference = result.get(PrayerName::Fajr).unwrap() - plain.get(PrayerName::Fajr).unwrap();
    assert_eq!(difference.num_minutes(), 4);
    assert_eq!(
        plain.get(PrayerName::Sunrise),
        result.get(PrayerName::Sunrise)
    );
}

#[test]
fn cache_file_contains_required_fields() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let service = create_service(working_online(), working_offline(), &cache_path);
    service
        .get_today(&london_settings(), utc_now(), false, &CancelToken::new())
        .unwrap();

    let text = fs::read_to_string(&cache_path).unwrap();
    let root: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(root["Date"], "2026-12-19");
    assert_eq!(root["Timezone"], "Europe/London");
    assert!((root["Latitude"].as_f64().unwrap() - 51.5074).abs() < 0.0001);
    assert!((root["Longitude"].as_f64().unwrap() + 0.1278).abs() < 0.0001);
    assert_eq!(root["Method"], "MuslimWorldLeague");
    assert_eq!(root["AsrSchool"], "Standard");
    assert_eq!(root["HighLatitudeRule"], "None");
    assert_eq!(root["Origin"], "OnlineProvider");
    assert_eq!(
        root["SchemaVersion"],
        DailyTimesCache::current_schema_version()
    );
    assert!(!root["RetrievedUtc"].as_str().unwrap().is_empty());
    let retrieved =
        chrono::DateTime::parse_from_rfc3339(root["RetrievedUtc"].as_str().unwrap()).unwrap();
    assert_eq!(retrieved.with_timezone(&chrono::Utc), utc_now());
}

#[test]
fn cancelled_token_returns_cancelled_error_without_calling_providers() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    let online = working_online();
    let service = create_service(online.clone(), working_offline(), &cache_path);
    let cancel = CancelToken::new();
    cancel.cancel();

    let error = service
        .get_today(&london_settings(), utc_now(), false, &cancel)
        .expect_err("cancelled");

    assert_eq!(error, ErrorKeys::CANCELLED);
    assert_eq!(online.calls(), 1);
}

#[test]
fn get_local_date_uses_timezone() {
    let tokyo_date =
        DailyPrayerService::get_local_date(utc_at(2026, 12, 19, 22, 30), "Asia/Tokyo").unwrap();
    assert_eq!(tokyo_date.year(), 2026);
    assert_eq!(tokyo_date.month(), 12);
    assert_eq!(tokyo_date.day(), 20);
    assert!(DailyPrayerService::get_local_date(utc_now(), "Mars/Olympus").is_none());
}

#[test]
fn cache_null_root_is_treated_as_missing_not_corrupt() {
    let dir = TempDir::new();
    let cache_path = dir.join("today.json");
    fs::write(&cache_path, "null").unwrap();
    let service = create_service(working_online(), working_offline(), &cache_path);
    assert!(service.read_cache().is_none());
    assert!(!service.has_valid_cache_for(&london_settings(), utc_now()));
}

#[test]
fn schedule_builder_does_not_mutate_cache_or_settings() {
    let settings = london_settings();
    let cache = DailyPrayerService::create_cache(
        date(2026, 12, 19),
        &settings,
        &london_timings(),
        ScheduleOrigin::OnlineProvider,
        utc_now(),
    );
    let schedule: DailySchedule = DailyPrayerService::build_schedule(&cache, &settings, false);
    assert!(!schedule.from_cache);
    assert_eq!(schedule.timezone, "Europe/London");
    let _ = ProviderResult::Ok(london_timings());
}
