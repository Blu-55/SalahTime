//! Resolves city names to coordinates and timezone with the documented Open-Meteo Geocoding API.
//! Accepts city names in English or Arabic, and validates manually entered coordinates.

use std::time::Duration;

use prayer_engine::is_valid_timezone;
use serde_json::Value;

use crate::cancel::CancelToken;
use crate::error_keys::ErrorKeys;

pub const BASE_URL: &str = "https://geocoding-api.open-meteo.com/v1/search";
pub const ATTRIBUTION: &str = "Open-Meteo Geocoding API (open-meteo.com)";
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// One resolved location.
#[derive(Clone, Debug, PartialEq)]
pub struct LocationResult {
    pub name: String,
    pub region: String,
    pub country: String,
    pub country_code: String,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: String,
}

impl LocationResult {
    /// Example: `London, England, United Kingdom — Europe/London`.
    pub fn confirmation_text(&self) -> String {
        format!("{} — {}", self.display_name(), self.timezone)
    }

    /// Example: `London, England, United Kingdom` (empty parts skipped).
    pub fn display_name(&self) -> String {
        [
            self.name.as_str(),
            self.region.as_str(),
            self.country.as_str(),
        ]
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join(", ")
    }
}

/// Outcome of a city search.
#[derive(Clone, Debug, PartialEq)]
pub struct LocationSearchResult {
    pub success: bool,
    pub results: Vec<LocationResult>,
    pub error_key: Option<String>,
}

impl LocationSearchResult {
    pub fn ok(results: Vec<LocationResult>) -> Self {
        Self {
            success: true,
            results,
            error_key: None,
        }
    }

    pub fn fail(error_key: &str) -> Self {
        Self {
            success: false,
            results: Vec::new(),
            error_key: Some(error_key.to_string()),
        }
    }
}

/// Builds the search URL. `language` is `ar` or anything else for English.
pub fn build_url(city: &str, language: &str) -> String {
    let lang = if language == "ar" { "ar" } else { "en" };
    format!(
        "{BASE_URL}?name={}&count=20&language={lang}&format=json",
        urlencoding::encode(city.trim())
    )
}

/// Rounds to five decimals like `Math.Round(value, 5)` (banker's rounding).
fn round5(value: f64) -> f64 {
    (value * 100_000.0).round_ties_even() / 100_000.0
}

fn parse_item(item: &Value) -> Option<LocationResult> {
    let Value::Object(map) = item else {
        return None;
    };
    let name = map.get("name")?.as_str()?.to_string();
    let latitude = map.get("latitude")?.as_f64()?;
    let longitude = map.get("longitude")?.as_f64()?;
    let get_string = |key: &str| -> String {
        map.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let timezone = get_string("timezone");
    if timezone.trim().is_empty() {
        return None;
    }
    Some(LocationResult {
        name,
        region: get_string("admin1"),
        country: get_string("country"),
        country_code: get_string("country_code"),
        latitude: round5(latitude),
        longitude: round5(longitude),
        timezone,
    })
}

/// Parses one geocoding response, applies the country preference and returns at most 10 results.
pub fn parse_search_response(body: &str, country: &str) -> LocationSearchResult {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return LocationSearchResult::fail(ErrorKeys::API_INVALID_RESPONSE);
    };
    parse_search_value(&root, country)
}

/// Same as [`parse_search_response`] for an already-decoded JSON value.
pub fn parse_search_value(root: &Value, country: &str) -> LocationSearchResult {
    let mut results = Vec::new();
    if let Some(Value::Array(items)) = root.get("results") {
        for item in items {
            if let Some(parsed) = parse_item(item) {
                results.push(parsed);
            }
        }
    }

    let country = country.trim();
    // Prefer results in the typed country. If none match, keep all results so the user can choose.
    if !country.is_empty() {
        let filtered: Vec<LocationResult> = results
            .iter()
            .filter(|r| {
                r.country.to_lowercase().contains(&country.to_lowercase())
                    || r.country_code.eq_ignore_ascii_case(country)
            })
            .cloned()
            .collect();
        if !filtered.is_empty() {
            results = filtered;
        }
    }

    results.truncate(10);
    LocationSearchResult::ok(results)
}

fn map_transport_error(error: &ureq::Error) -> &'static str {
    match error {
        ureq::Error::Timeout(_) => ErrorKeys::API_TIMEOUT,
        ureq::Error::Io(io) => match io.kind() {
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => ErrorKeys::API_TIMEOUT,
            _ => ErrorKeys::NETWORK_UNAVAILABLE,
        },
        _ => ErrorKeys::NETWORK_UNAVAILABLE,
    }
}

/// Searches for a city using the live Open-Meteo Geocoding API.
pub fn search(
    city: &str,
    country: &str,
    language: &str,
    cancel: &CancelToken,
) -> LocationSearchResult {
    let city = city.trim();
    let country = country.trim();
    if city.is_empty() {
        return LocationSearchResult::ok(Vec::new());
    }
    if cancel.is_cancelled() {
        return LocationSearchResult::fail(ErrorKeys::CANCELLED);
    }

    let url = build_url(city, language);
    // City search uses the same audited gateway as prayer-time refresh.
    if let Err(block) = crate::privacy::check_outbound(&url, "city_search") {
        return LocationSearchResult::fail(match block {
            crate::privacy::OutboundBlock::StrictOffline => ErrorKeys::STRICT_OFFLINE,
            _ => ErrorKeys::NETWORK_UNAVAILABLE,
        });
    }
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .http_status_as_error(false)
        .user_agent(crate::info::USER_AGENT)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let response = match agent.get(&url).call() {
        Ok(response) => response,
        Err(error) => return LocationSearchResult::fail(map_transport_error(&error)),
    };
    if cancel.is_cancelled() {
        return LocationSearchResult::fail(ErrorKeys::CANCELLED);
    }
    if !response.status().is_success() {
        return LocationSearchResult::fail(ErrorKeys::API_INVALID_RESPONSE);
    }
    let body = match response.into_body().read_to_string() {
        Ok(body) => body,
        Err(error) => return LocationSearchResult::fail(map_transport_error(&error)),
    };
    if cancel.is_cancelled() {
        return LocationSearchResult::fail(ErrorKeys::CANCELLED);
    }
    parse_search_response(&body, country)
}

/// Result of manual coordinate validation.
#[derive(Clone, Debug, PartialEq)]
pub struct ManualLocation {
    pub latitude: f64,
    pub longitude: f64,
}

/// Validates manual coordinates and timezone. Returns the resource key on failure.
pub fn validate_manual(
    latitude_text: &str,
    longitude_text: &str,
    timezone: &str,
) -> Result<ManualLocation, String> {
    let latitude = latitude_text.trim().replace(',', ".").parse::<f64>();
    let longitude = longitude_text.trim().replace(',', ".").parse::<f64>();
    let (Ok(latitude), Ok(longitude)) = (latitude, longitude) else {
        return Err("ManualLocationInvalid".into());
    };
    if !latitude.is_finite()
        || !longitude.is_finite()
        || !(-90.0..=90.0).contains(&latitude)
        || !(-180.0..=180.0).contains(&longitude)
    {
        return Err("ManualLocationInvalid".into());
    }
    if !is_valid_timezone(timezone) {
        return Err(ErrorKeys::INVALID_TIMEZONE.into());
    }
    Ok(ManualLocation {
        latitude: round5(latitude),
        longitude: round5(longitude),
    })
}
