//! Golden tests mirroring the original `OfflineCalculationTests`: the offline calculator must match
//! AlAdhan reference times within three minutes.

use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};
use prayer_engine::{
    AsrSchool, CalculationMethod, HighLatitudeRule, PrayerName, calculate, find_timezone,
    is_valid_timezone,
};
use serde_json::Value;

fn golden() -> Value {
    serde_json::from_str(include_str!("../../../tests/golden/prayer_cases.json"))
        .expect("valid golden json")
}

fn parse_school(text: &str) -> AsrSchool {
    match text {
        "Standard" => AsrSchool::Standard,
        "Hanafi" => AsrSchool::Hanafi,
        other => panic!("unknown school {other}"),
    }
}

fn parse_rule(text: &str) -> HighLatitudeRule {
    HighLatitudeRule::ALL
        .into_iter()
        .find(|r| r.as_str() == text)
        .unwrap_or_else(|| panic!("unknown rule {text}"))
}

fn parse_expected_time(text: &str) -> (NaiveTime, i64) {
    let (time_text, day_offset) = match text.strip_suffix("+1") {
        Some(t) => (t, 1),
        None => (text, 0),
    };
    let time = NaiveTime::parse_from_str(time_text, "%H:%M").expect("HH:mm");
    (time, day_offset)
}

#[test]
fn golden_cases_match_reference_times() {
    let document = golden();
    let tolerance_minutes = document["tolerance_minutes"].as_i64().expect("tolerance");
    let cases = document["cases"].as_array().expect("cases");
    assert!(cases.len() >= 12);

    for case in cases {
        let id = case["id"].as_str().expect("id");
        let date = NaiveDate::parse_from_str(case["date"].as_str().expect("date"), "%Y-%m-%d")
            .expect("date");
        let latitude = case["latitude"].as_f64().expect("latitude");
        let longitude = case["longitude"].as_f64().expect("longitude");
        let tz = find_timezone(case["timezone"].as_str().expect("timezone"))
            .unwrap_or_else(|| panic!("{id}: unknown timezone"));
        let method =
            CalculationMethod::parse(case["method"].as_str().expect("method")).expect("method");
        let school = parse_school(case["school"].as_str().expect("school"));
        let rule = parse_rule(case["rule"].as_str().expect("rule"));

        let result = calculate(date, latitude, longitude, tz, method, school, rule);
        let expected = &case["expected"];
        if expected.is_null() {
            assert!(result.is_none(), "{id}: expected no result");
            continue;
        }
        let actual = result.unwrap_or_else(|| panic!("{id}: expected a result"));
        for (key, value) in expected.as_object().expect("expected object") {
            let (time, day_offset) = parse_expected_time(value.as_str().expect("expected time"));
            let expected_at: NaiveDateTime = (date + Duration::days(day_offset)).and_time(time);
            let actual_at = match key.as_str() {
                "fajr" => actual.fajr,
                "sunrise" => actual.sunrise,
                "dhuhr" => actual.dhuhr,
                "asr" => actual.asr,
                "maghrib" => actual.maghrib,
                "isha" => actual.isha,
                other => panic!("unknown key {other}"),
            };
            let difference = (actual_at - expected_at).num_seconds().abs();
            assert!(
                difference <= tolerance_minutes * 60,
                "{id}/{key}: expected {expected_at}, got {actual_at} (difference {} s)",
                difference
            );
        }
    }
}

fn london_tz() -> prayer_engine::Tz {
    find_timezone("Europe/London").expect("Europe/London")
}

#[test]
fn london_winter_exact_reference_values() {
    // The offline provider must produce the documented reference values for 19-12-2026 exactly.
    let date = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
    let t = calculate(
        date,
        51.5074,
        -0.1278,
        london_tz(),
        CalculationMethod::MuslimWorldLeague,
        AsrSchool::Standard,
        HighLatitudeRule::None,
    )
    .expect("times");
    assert_eq!(t.fajr.time(), NaiveTime::from_hms_opt(5, 58, 0).unwrap());
    assert_eq!(t.isha.time(), NaiveTime::from_hms_opt(17, 50, 0).unwrap());
}

#[test]
fn umm_al_qura_isha_is_ninety_minutes_after_maghrib() {
    let date = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
    let tz = find_timezone("Asia/Riyadh").unwrap();
    let t = calculate(
        date,
        21.4225,
        39.8262,
        tz,
        CalculationMethod::UmmAlQura,
        AsrSchool::Standard,
        HighLatitudeRule::None,
    )
    .expect("times");
    let maghrib = t.maghrib.time();
    let isha = t.isha.time();
    assert_eq!((isha - maghrib).num_minutes(), 90);
    assert!(t.fajr < t.sunrise && t.sunrise < t.dhuhr && t.dhuhr < t.asr && t.asr < t.maghrib);
}

#[test]
fn isha_interval_methods_use_ninety_minutes() {
    let date = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
    let tz = find_timezone("Asia/Riyadh").unwrap();
    for method in [
        CalculationMethod::UmmAlQura,
        CalculationMethod::Gulf,
        CalculationMethod::Qatar,
    ] {
        let t = calculate(
            date,
            21.4225,
            39.8262,
            tz,
            method,
            AsrSchool::Standard,
            HighLatitudeRule::None,
        )
        .expect("times");
        assert_eq!(
            (t.isha.time() - t.maghrib.time()).num_minutes(),
            90,
            "{method:?}"
        );
    }
}

#[test]
fn hanafi_asr_is_later_than_standard() {
    let date = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
    let standard = calculate(
        date,
        51.5074,
        -0.1278,
        london_tz(),
        CalculationMethod::MuslimWorldLeague,
        AsrSchool::Standard,
        HighLatitudeRule::None,
    )
    .unwrap();
    let hanafi = calculate(
        date,
        51.5074,
        -0.1278,
        london_tz(),
        CalculationMethod::MuslimWorldLeague,
        AsrSchool::Hanafi,
        HighLatitudeRule::None,
    )
    .unwrap();
    assert!(hanafi.asr > standard.asr);
}

#[test]
fn extreme_latitude_without_rule_returns_none() {
    let tz = find_timezone("Europe/Oslo").unwrap();
    let result = calculate(
        NaiveDate::from_ymd_opt(2026, 6, 21).unwrap(),
        69.6492,
        18.9553,
        tz,
        CalculationMethod::MuslimWorldLeague,
        AsrSchool::Standard,
        HighLatitudeRule::None,
    );
    assert!(result.is_none());
}

#[test]
fn high_latitude_angle_based_returns_times_when_sun_still_sets() {
    let tz = find_timezone("Europe/Stockholm").unwrap();
    let result = calculate(
        NaiveDate::from_ymd_opt(2026, 6, 21).unwrap(),
        59.3293,
        18.0686,
        tz,
        CalculationMethod::MuslimWorldLeague,
        AsrSchool::Standard,
        HighLatitudeRule::AngleBased,
    )
    .expect("times");
    assert!(result.fajr < result.sunrise);
    assert!(result.isha > result.maghrib);
}

#[test]
fn invalid_coordinates_return_none() {
    let zone = find_timezone("UTC").unwrap();
    let date = NaiveDate::from_ymd_opt(2026, 6, 21).unwrap();
    for (lat, lon) in [
        (91.0, 0.0),
        (-91.0, 0.0),
        (0.0, 181.0),
        (0.0, -181.0),
        (f64::NAN, 0.0),
        (0.0, f64::NAN),
        (f64::INFINITY, 0.0),
    ] {
        let result = calculate(
            date,
            lat,
            lon,
            zone,
            CalculationMethod::MuslimWorldLeague,
            AsrSchool::Standard,
            HighLatitudeRule::None,
        );
        assert!(result.is_none(), "lat={lat} lon={lon}");
    }
}

#[test]
fn timezone_helper_accepts_iana_and_windows_ids() {
    assert!(find_timezone("Europe/London").is_some());
    assert!(find_timezone("European/London").is_some());
    assert!(find_timezone("GMT Standard Time").is_some());
    assert!(find_timezone("Not/AZone").is_none());
    assert!(find_timezone("").is_none());
    assert!(find_timezone("   ").is_none());
}

#[test]
fn golden_timezone_list() {
    let document: Value =
        serde_json::from_str(include_str!("../../../tests/golden/timezones.json")).unwrap();
    for id in document["valid"].as_array().unwrap() {
        let id = id.as_str().unwrap();
        assert!(is_valid_timezone(id), "expected valid: {id}");
    }
    for id in document["invalid"].as_array().unwrap() {
        let id = id.as_str().unwrap();
        assert!(!is_valid_timezone(id), "expected invalid: {id}");
    }
}

#[test]
fn local_conversion_rounds_seconds_at_thirty() {
    let date = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
    let before = prayer_engine::calculator::local_from_utc_hours(
        date,
        12.0 + 29.0 / 3600.0,
        find_timezone("UTC").unwrap(),
    );
    let at = prayer_engine::calculator::local_from_utc_hours(
        date,
        12.0 + 30.0 / 3600.0,
        find_timezone("UTC").unwrap(),
    );
    assert_eq!(before.time(), NaiveTime::from_hms_opt(12, 0, 0).unwrap());
    assert_eq!(at.time(), NaiveTime::from_hms_opt(12, 1, 0).unwrap());

    // 12:30 UTC is 13:30 in Paris (winter) and 21:30 in Tokyo (UTC+9).
    let paris = prayer_engine::calculator::local_from_utc_hours(
        date,
        12.5,
        find_timezone("Europe/Paris").unwrap(),
    );
    assert_eq!(
        paris,
        date.and_time(NaiveTime::from_hms_opt(13, 30, 0).unwrap())
    );
    let tokyo = prayer_engine::calculator::local_from_utc_hours(
        date,
        12.5,
        find_timezone("Asia/Tokyo").unwrap(),
    );
    assert_eq!(
        tokyo,
        date.and_time(NaiveTime::from_hms_opt(21, 30, 0).unwrap())
    );
}

#[test]
fn method_catalog_matches_reference_values() {
    let expected = [
        (CalculationMethod::MuslimWorldLeague, 3, 18.0, 17.0, 0),
        (CalculationMethod::Egyptian, 5, 19.5, 17.5, 0),
        (CalculationMethod::Karachi, 1, 18.0, 18.0, 0),
        (CalculationMethod::UmmAlQura, 4, 18.5, 0.0, 90),
        (CalculationMethod::Isna, 2, 15.0, 15.0, 0),
        (CalculationMethod::Gulf, 8, 19.5, 0.0, 90),
        (CalculationMethod::Kuwait, 9, 18.0, 17.5, 0),
        (CalculationMethod::Qatar, 10, 18.0, 0.0, 90),
        (CalculationMethod::Singapore, 11, 20.0, 18.0, 0),
        (CalculationMethod::Turkey, 13, 18.0, 17.0, 0),
        (CalculationMethod::France, 12, 12.0, 12.0, 0),
        (CalculationMethod::Dubai, 16, 18.2, 18.2, 0),
        (CalculationMethod::Jakim, 17, 20.0, 18.0, 0),
        (CalculationMethod::Tunisia, 18, 18.0, 18.0, 0),
        (CalculationMethod::Algeria, 19, 18.0, 17.0, 0),
        (CalculationMethod::Indonesia, 20, 20.0, 18.0, 0),
        (CalculationMethod::Morocco, 21, 19.0, 17.0, 0),
        (CalculationMethod::Jordan, 23, 18.0, 18.0, 0),
        (CalculationMethod::Portugal, 22, 18.0, 17.0, 0),
    ];
    assert_eq!(CalculationMethod::ALL.len(), expected.len());
    for (method, id, fajr, isha, interval) in expected {
        let p = prayer_engine::MethodCatalog::get(method);
        assert_eq!(p.aladhan_id, id, "{method:?}");
        assert_eq!(p.fajr_angle, fajr, "{method:?}");
        assert_eq!(p.isha_angle, isha, "{method:?}");
        assert_eq!(p.isha_interval_minutes, interval, "{method:?}");
        assert_eq!(CalculationMethod::parse(method.as_str()), Some(method));
    }
    assert_eq!(PrayerName::OBLIGATORY.len(), 5);
    assert!(!PrayerName::OBLIGATORY.contains(&PrayerName::Sunrise));
}
