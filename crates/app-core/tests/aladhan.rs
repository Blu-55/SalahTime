//! Mirrors the original `ApiProviderTests` pure parsing/validation cases (no live network).

use app_core::aladhan::{
    AladhanProvider, build_url, format_coordinate, parse_response, parse_value,
};
use app_core::{CancelToken, ErrorKeys, PrayerTimeProvider, ProviderRequest};
use chrono::{NaiveDate, NaiveTime};
use prayer_engine::{AsrSchool, CalculationMethod, HighLatitudeRule, PrayerName, ProviderTimings};
use serde_json::Value;

const VALID_RESPONSE: &str = r#"{
  "code": 200,
  "status": "OK",
  "data": {
    "timings": {
      "Fajr": "05:58",
      "Sunrise": "08:03",
      "Dhuhr": "11:58",
      "Asr": "13:37",
      "Sunset": "15:53",
      "Maghrib": "15:53",
      "Isha": "17:50",
      "Imsak": "05:48",
      "Midnight": "23:58"
    },
    "date": {
      "readable": "19 Dec 2026",
      "timestamp": "1797663600",
      "gregorian": { "date": "19-12-2026", "format": "DD-MM-YYYY", "day": "19", "month": { "number": 12 }, "year": "2026" }
    },
    "meta": {
      "latitude": 51.5074,
      "longitude": -0.1278,
      "timezone": "Europe/London",
      "method": { "id": 3, "name": "Muslim World League" }
    }
  }
}"#;

fn date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 19).unwrap()
}

fn parse(body: &str, rule: HighLatitudeRule) -> Result<ProviderTimings, String> {
    parse_response(body, date(), "Europe/London", rule)
}

fn hm(hour: u32, minute: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(hour, minute, 0).unwrap()
}

#[test]
fn build_url_uses_coordinates_method_school_and_high_latitude() {
    let url = build_url(
        date(),
        51.5074,
        -0.1278,
        CalculationMethod::MuslimWorldLeague,
        AsrSchool::Hanafi,
        HighLatitudeRule::OneSeventh,
    );
    assert_eq!(
        url,
        "https://api.aladhan.com/v1/timings/19-12-2026?latitude=51.5074&longitude=-0.1278&method=3&school=1&latitudeAdjustmentMethod=2"
    );
}

#[test]
fn coordinate_formatting_matches_invariant_five_decimals() {
    assert_eq!(format_coordinate(51.5074), "51.5074");
    assert_eq!(format_coordinate(-0.1278), "-0.1278");
    assert_eq!(format_coordinate(51.50853), "51.50853");
    assert_eq!(format_coordinate(24.0), "24");
    assert_eq!(format_coordinate(0.0), "0");
    assert_eq!(format_coordinate(1.23456789), "1.23457");
}

#[test]
fn success_parses_all_times() {
    let timings = parse(VALID_RESPONSE, HighLatitudeRule::None).expect("timings");
    assert_eq!(timings.get(PrayerName::Fajr), hm(5, 58));
    assert_eq!(timings.get(PrayerName::Sunrise), hm(8, 3));
    assert_eq!(timings.get(PrayerName::Dhuhr), hm(11, 58));
    assert_eq!(timings.get(PrayerName::Asr), hm(13, 37));
    assert_eq!(timings.get(PrayerName::Maghrib), hm(15, 53));
    assert_eq!(timings.get(PrayerName::Isha), hm(17, 50));
}

#[test]
fn success_strips_timezone_suffix_from_times() {
    let json = VALID_RESPONSE
        .replace("\"05:58\"", "\"05:58 (GMT)\"")
        .replace("\"17:50\"", "\"17:50 (GMT)\"");
    let timings = parse(&json, HighLatitudeRule::None).expect("timings");
    assert_eq!(timings.get(PrayerName::Fajr), hm(5, 58));
    assert_eq!(timings.get(PrayerName::Isha), hm(17, 50));
}

#[test]
fn wrong_date_is_rejected() {
    let json = VALID_RESPONSE.replace("\"date\": \"19-12-2026\"", "\"date\": \"18-12-2026\"");
    assert_eq!(
        parse(&json, HighLatitudeRule::None).unwrap_err(),
        ErrorKeys::API_INVALID_RESPONSE
    );
}

#[test]
fn wrong_timezone_is_rejected() {
    let json = VALID_RESPONSE.replace(
        "\"timezone\": \"Europe/London\"",
        "\"timezone\": \"America/New_York\"",
    );
    assert_eq!(
        parse(&json, HighLatitudeRule::None).unwrap_err(),
        ErrorKeys::API_INVALID_RESPONSE
    );
}

#[test]
fn missing_meta_timezone_is_accepted_like_the_original() {
    // The original only compares the returned timezone when `data.meta.timezone` is a string.
    let json = VALID_RESPONSE.replace("\"timezone\": \"Europe/London\",", "");
    assert!(parse(&json, HighLatitudeRule::None).is_ok());
}

#[test]
fn timezone_comparison_ignores_case() {
    let json = VALID_RESPONSE.replace(
        "\"timezone\": \"Europe/London\"",
        "\"timezone\": \"europe/london\"",
    );
    assert!(parse(&json, HighLatitudeRule::None).is_ok());
}

#[test]
fn invalid_time_is_rejected() {
    let json = VALID_RESPONSE.replace("\"Fajr\": \"05:58\"", "\"Fajr\": \"not-a-time\"");
    assert_eq!(
        parse(&json, HighLatitudeRule::None).unwrap_err(),
        ErrorKeys::API_INVALID_RESPONSE
    );
}

#[test]
fn out_of_order_times_are_rejected() {
    // Dhuhr after Asr is not a valid schedule.
    let json = VALID_RESPONSE.replace("\"Dhuhr\": \"11:58\"", "\"Dhuhr\": \"14:58\"");
    assert_eq!(
        parse(&json, HighLatitudeRule::None).unwrap_err(),
        ErrorKeys::API_INVALID_RESPONSE
    );
}

#[test]
fn none_rule_rejects_isha_not_after_maghrib() {
    let json = VALID_RESPONSE.replace("\"Isha\": \"17:50\"", "\"Isha\": \"15:50\"");
    assert_eq!(
        parse(&json, HighLatitudeRule::None).unwrap_err(),
        ErrorKeys::API_INVALID_RESPONSE
    );
}

#[test]
fn none_rule_rejects_fajr_not_before_sunrise() {
    let json = VALID_RESPONSE.replace("\"Fajr\": \"05:58\"", "\"Fajr\": \"08:03\"");
    assert_eq!(
        parse(&json, HighLatitudeRule::None).unwrap_err(),
        ErrorKeys::API_INVALID_RESPONSE
    );
}

#[test]
fn high_latitude_allows_isha_before_maghrib() {
    // Middle-of-night mode can produce an Isha time just after midnight, shown before Fajr.
    let json = VALID_RESPONSE
        .replace("\"Fajr\": \"05:58\"", "\"Fajr\": \"01:52\"")
        .replace("\"Sunrise\": \"08:03\"", "\"Sunrise\": \"05:47\"")
        .replace("\"Dhuhr\": \"11:58\"", "\"Dhuhr\": \"13:52\"")
        .replace("\"Asr\": \"13:37\"", "\"Asr\": \"18:10\"")
        .replace("\"Maghrib\": \"15:53\"", "\"Maghrib\": \"21:58\"")
        .replace("\"Isha\": \"17:50\"", "\"Isha\": \"01:07\"");
    let timings = parse(&json, HighLatitudeRule::MiddleOfNight).expect("timings");
    assert_eq!(timings.get(PrayerName::Isha), hm(1, 7));
}

#[test]
fn invalid_json_is_rejected() {
    assert_eq!(
        parse("<html>oops</html>", HighLatitudeRule::None).unwrap_err(),
        ErrorKeys::API_INVALID_RESPONSE
    );
}

#[test]
fn error_code_in_body_is_rejected() {
    let json = VALID_RESPONSE.replace("\"code\": 200", "\"code\": 400");
    assert_eq!(
        parse(&json, HighLatitudeRule::None).unwrap_err(),
        ErrorKeys::API_INVALID_RESPONSE
    );
}

#[test]
fn parse_with_json_value_returns_timings() {
    let value: Value = serde_json::from_str(VALID_RESPONSE).unwrap();
    let timings =
        parse_value(&value, date(), "Europe/London", HighLatitudeRule::None).expect("timings");
    assert_eq!(timings.get(PrayerName::Fajr), hm(5, 58));
}

#[test]
fn non_object_root_is_rejected() {
    assert_eq!(
        parse("[]", HighLatitudeRule::None).unwrap_err(),
        ErrorKeys::API_INVALID_RESPONSE
    );
    assert_eq!(
        parse("null", HighLatitudeRule::None).unwrap_err(),
        ErrorKeys::API_INVALID_RESPONSE
    );
}

#[test]
fn missing_timing_field_is_rejected() {
    let value: Value = serde_json::from_str(VALID_RESPONSE).unwrap();
    let mut value = value;
    value["data"]["timings"]
        .as_object_mut()
        .unwrap()
        .remove("Asr");
    assert_eq!(
        parse_value(&value, date(), "Europe/London", HighLatitudeRule::None).unwrap_err(),
        ErrorKeys::API_INVALID_RESPONSE
    );
}

#[test]
fn strict_time_requires_two_digit_hours_and_minutes() {
    for bad in ["5:58", "05:5", "24:00", "05:60", "05:58:00", ""] {
        let json = VALID_RESPONSE.replace("\"05:58\"", &format!("\"{bad}\""));
        assert_eq!(
            parse(&json, HighLatitudeRule::None).unwrap_err(),
            ErrorKeys::API_INVALID_RESPONSE,
            "time '{bad}'"
        );
    }
}

#[test]
fn strict_offline_mode_blocks_before_network() {
    app_core::privacy::set_strict_offline(true);
    let provider = AladhanProvider::new();
    let cancel = CancelToken::new();
    let request = ProviderRequest {
        date: date(),
        latitude: 51.5074,
        longitude: -0.1278,
        timezone: "Europe/London".into(),
        method: CalculationMethod::MuslimWorldLeague,
        school: AsrSchool::Standard,
        high_latitude_rule: HighLatitudeRule::None,
        cancel,
    };
    let result = provider.get_timings(&request);
    app_core::privacy::set_strict_offline(false);
    assert_eq!(result.unwrap_err(), ErrorKeys::STRICT_OFFLINE);
    assert!(!app_core::privacy::strict_offline());
}

#[test]
fn cancelled_request_is_returned_as_cancelled_without_network() {
    let provider = AladhanProvider::new();
    let cancel = CancelToken::new();
    cancel.cancel();
    let request = ProviderRequest {
        date: date(),
        latitude: 51.5074,
        longitude: -0.1278,
        timezone: "Europe/London".into(),
        method: CalculationMethod::MuslimWorldLeague,
        school: AsrSchool::Standard,
        high_latitude_rule: HighLatitudeRule::None,
        cancel,
    };
    assert_eq!(
        provider.get_timings(&request).unwrap_err(),
        ErrorKeys::CANCELLED
    );
    assert_eq!(provider.name(), AladhanProvider::NAME);
}
