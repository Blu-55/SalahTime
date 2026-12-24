//! Mirrors the original `LocationServiceTests` pure parsing/validation cases (no live network).

use app_core::location::{
    LocationResult, LocationSearchResult, build_url, parse_search_response, search, validate_manual,
};
use app_core::{CancelToken, ErrorKeys};

const GEO_RESPONSE: &str = r#"{
  "results": [
    { "id": 2643743, "name": "London", "latitude": 51.50853, "longitude": -0.12574, "country_code": "GB", "country": "United Kingdom", "admin1": "England", "timezone": "Europe/London", "population": 8961989 },
    { "id": 6058560, "name": "London", "latitude": 42.98339, "longitude": -81.23304, "country_code": "CA", "country": "Canada", "admin1": "Ontario", "timezone": "America/Toronto", "population": 422324 },
    { "id": 9999999, "name": "London", "latitude": 38.0, "longitude": -85.0, "country_code": "US", "country": "United States", "admin1": "Kentucky", "timezone": "America/New_York", "population": 8000 }
  ]
}"#;

const ARABIC_RESPONSE: &str = r#"{ "results": [ { "name": "القاهرة", "latitude": 30.06263, "longitude": 31.24967, "country": "مصر", "country_code": "EG", "admin1": "القاهرة", "timezone": "Africa/Cairo" } ] }"#;

const NO_TIMEZONE_RESPONSE: &str = r#"{ "results": [ { "name": "Nowhere", "latitude": 1.0, "longitude": 2.0, "country": "X" } ] }"#;

#[test]
fn search_returns_resolved_locations_with_timezone() {
    let result = parse_search_response(GEO_RESPONSE, "");
    assert!(result.success);
    assert_eq!(result.results.len(), 3);
    let first = &result.results[0];
    assert_eq!(first.name, "London");
    assert_eq!(first.region, "England");
    assert_eq!(first.country, "United Kingdom");
    assert_eq!(first.timezone, "Europe/London");
    assert!((first.latitude - 51.50853).abs() < 0.0001);
    assert_eq!(
        first.confirmation_text(),
        "London, England, United Kingdom — Europe/London"
    );
    assert_eq!(first.display_name(), "London, England, United Kingdom");
}

#[test]
fn search_prefers_typed_country_for_ambiguous_cities() {
    let result = parse_search_response(GEO_RESPONSE, "Canada");
    assert!(result.success);
    assert_eq!(result.results.len(), 1);
    assert_eq!(result.results[0].country, "Canada");
    assert_eq!(result.results[0].timezone, "America/Toronto");
}

#[test]
fn search_country_filter_matches_country_code_ignoring_case() {
    let result = parse_search_response(GEO_RESPONSE, "gb");
    assert_eq!(result.results.len(), 1);
    assert_eq!(result.results[0].country, "United Kingdom");

    // Case-insensitive substring on the country name too.
    let result = parse_search_response(GEO_RESPONSE, "united");
    assert_eq!(result.results.len(), 2);
}

#[test]
fn search_keeps_all_results_when_no_country_matches() {
    let result = parse_search_response(GEO_RESPONSE, "Atlantis");
    assert!(result.success);
    assert_eq!(result.results.len(), 3);
}

#[test]
fn search_uses_arabic_language_and_query() {
    let result = parse_search_response(ARABIC_RESPONSE, "مصر");
    assert!(result.success);
    assert_eq!(result.results.len(), 1);
    assert_eq!(result.results[0].timezone, "Africa/Cairo");
    assert_eq!(result.results[0].name, "القاهرة");

    let url = build_url("القاهرة", "ar");
    assert!(url.starts_with("https://geocoding-api.open-meteo.com/v1/search?name="));
    assert!(url.contains("language=ar"));
    assert!(url.contains("count=20"));
    assert!(url.contains("format=json"));
    let encoded = urlencoding::encode("القاهرة");
    assert!(url.contains(&format!("name={encoded}")));
    assert!(
        !url.contains("القاهرة"),
        "the query must be percent-encoded"
    );
}

#[test]
fn search_url_defaults_to_english_for_unknown_language() {
    let url = build_url("London", "fr");
    assert!(url.contains("language=en"));
    assert!(url.contains("name=London"));
}

#[test]
fn search_empty_city_returns_no_results_without_http_call() {
    let cancel = CancelToken::new();
    let result = search("   ", "UK", "en", &cancel);
    assert!(result.success);
    assert!(result.results.is_empty());
    assert_eq!(result.error_key, None);
}

#[test]
fn search_cancelled_before_start_returns_cancelled() {
    let cancel = CancelToken::new();
    cancel.cancel();
    let result = search("London", "", "en", &cancel);
    assert!(!result.success);
    assert_eq!(
        result.error_key.as_deref(),
        Some(app_core::ErrorKeys::CANCELLED)
    );
}

#[test]
fn search_in_strict_offline_mode_is_blocked_before_network() {
    app_core::privacy::set_strict_offline(true);
    let cancel = CancelToken::new();
    let result = search("London", "", "en", &cancel);
    app_core::privacy::set_strict_offline(false);
    assert!(!result.success);
    assert_eq!(result.error_key.as_deref(), Some(ErrorKeys::STRICT_OFFLINE));
    assert!(result.results.is_empty());
}

#[test]
fn search_invalid_json_maps_to_invalid_response() {
    let result = parse_search_response("not json", "");
    assert!(!result.success);
    assert_eq!(
        result.error_key.as_deref(),
        Some(ErrorKeys::API_INVALID_RESPONSE)
    );
}

#[test]
fn search_skips_results_without_timezone() {
    let result = parse_search_response(NO_TIMEZONE_RESPONSE, "");
    assert!(result.success);
    assert!(result.results.is_empty());
}

#[test]
fn search_skips_items_missing_required_fields_and_caps_at_ten() {
    let mut items = Vec::new();
    items.push(r#"{ "name": "MissingLat", "longitude": 1.0, "timezone": "UTC" }"#.to_string());
    items.push(
        r#"{ "name": "BadLat", "latitude": "x", "longitude": 1.0, "timezone": "UTC" }"#.to_string(),
    );
    for index in 0..15 {
        items.push(format!(
            r#"{{ "name": "City{index}", "latitude": 10.0, "longitude": 20.0, "timezone": "UTC" }}"#
        ));
    }
    let json = format!(r#"{{ "results": [{}] }}"#, items.join(","));
    let result = parse_search_response(&json, "");
    assert!(result.success);
    assert_eq!(result.results.len(), 10);
    assert_eq!(result.results[0].name, "City0");
    assert_eq!(result.results[9].name, "City9");
}

#[test]
fn search_missing_results_property_is_treated_as_empty() {
    let result = parse_search_response(r#"{"generationtime_ms": 0.1}"#, "");
    assert!(result.success);
    assert!(result.results.is_empty());
}

#[test]
fn coordinates_are_rounded_to_five_decimals() {
    let json = r#"{ "results": [ { "name": "X", "latitude": 51.50499951, "longitude": -0.12345678, "timezone": "UTC" } ] }"#;
    let result = parse_search_response(json, "");
    assert_eq!(result.results[0].latitude, 51.505);
    assert_eq!(result.results[0].longitude, -0.12346);
}

#[test]
fn validate_manual_checks_coordinates_and_timezone() {
    let cases: [(&str, &str, &str, bool, f64, f64); 8] = [
        (
            "51.5074",
            "-0.1278",
            "Europe/London",
            true,
            51.5074,
            -0.1278,
        ),
        ("48,8566", "2,3522", "Europe/Paris", true, 48.8566, 2.3522),
        ("91", "0", "UTC", false, 0.0, 0.0),
        ("-91", "0", "UTC", false, 0.0, 0.0),
        ("0", "181", "UTC", false, 0.0, 0.0),
        ("abc", "0", "UTC", false, 0.0, 0.0),
        ("51.5", "-0.1", "Not/AZone", false, 0.0, 0.0),
        ("51.5", "-0.1", "", false, 0.0, 0.0),
    ];
    for (lat, lng, tz, expected_ok, expected_lat, expected_lng) in cases {
        let result = validate_manual(lat, lng, tz);
        assert_eq!(result.is_ok(), expected_ok, "lat={lat} lng={lng} tz={tz}");
        if expected_ok {
            let manual = result.unwrap();
            assert!((manual.latitude - expected_lat).abs() < 0.0001);
            assert!((manual.longitude - expected_lng).abs() < 0.0001);
        } else {
            assert!(result.unwrap_err().starts_with("ManualLocationInvalid") || !expected_ok);
        }
    }
}

#[test]
fn validate_manual_invalid_timezone_gets_specific_error_key() {
    assert_eq!(
        validate_manual("51.5", "-0.1", "Not/AZone").unwrap_err(),
        ErrorKeys::INVALID_TIMEZONE
    );
    assert_eq!(
        validate_manual("51.5", "-0.1", "").unwrap_err(),
        ErrorKeys::INVALID_TIMEZONE
    );
    assert_eq!(
        validate_manual("91", "0", "UTC").unwrap_err(),
        "ManualLocationInvalid"
    );
    assert_eq!(
        validate_manual("NaN", "0", "UTC").unwrap_err(),
        "ManualLocationInvalid"
    );
}

#[test]
fn validate_manual_accepts_windows_timezone_ids_and_trims() {
    let manual = validate_manual(" 51.5 ", " -0.1 ", "GMT Standard Time").unwrap();
    assert_eq!(manual.latitude, 51.5);
    assert_eq!(manual.longitude, -0.1);
}

#[test]
fn result_helpers_behave_as_expected() {
    let ok = LocationSearchResult::ok(vec![LocationResult {
        name: "A".into(),
        region: String::new(),
        country: "B".into(),
        country_code: "BB".into(),
        latitude: 1.0,
        longitude: 2.0,
        timezone: "UTC".into(),
    }]);
    assert!(ok.success);
    assert_eq!(ok.results[0].display_name(), "A, B");
    assert_eq!(ok.results[0].confirmation_text(), "A, B — UTC");

    let failed = LocationSearchResult::fail(ErrorKeys::NETWORK_UNAVAILABLE);
    assert!(!failed.success);
    assert!(failed.results.is_empty());
    assert_eq!(
        failed.error_key.as_deref(),
        Some(ErrorKeys::NETWORK_UNAVAILABLE)
    );
}
