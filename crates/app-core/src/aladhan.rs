//! Online provider for the documented AlAdhan Prayer Times API.
//!
//! Requests use coordinates and the selected method, school and high-latitude adjustment. The
//! provider never logs or stores an API secret; the API needs none.

use std::time::Duration;

use chrono::{Datelike, NaiveDate};
use prayer_engine::{AsrSchool, HighLatitudeRule, MethodCatalog, ProviderResult, ProviderTimings};
use serde_json::Value;
use settings::cache::parse_hh_mm;

use crate::error_keys::ErrorKeys;
use crate::provider::{PrayerTimeProvider, ProviderRequest};

pub const BASE_URL: &str = "https://api.aladhan.com/v1/timings/";
pub const ATTRIBUTION: &str = "AlAdhan Prayer Times API (aladhan.com)";
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Formats a coordinate like the original `ToString("0.#####", InvariantCulture)`: up to five
/// decimals, no trailing zeros, ASCII digits and a `-` sign.
pub fn format_coordinate(value: f64) -> String {
    let mut text = format!("{value:.5}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        text = "-0".to_string();
    }
    text
}

/// Builds the request URL for the AlAdhan timings endpoint.
pub fn build_url(
    date: NaiveDate,
    latitude: f64,
    longitude: f64,
    method: prayer_engine::CalculationMethod,
    school: AsrSchool,
    high_latitude_rule: HighLatitudeRule,
) -> String {
    let parameters = MethodCatalog::get(method);
    let lat = format_coordinate(latitude);
    let lng = format_coordinate(longitude);
    let school_id = if school == AsrSchool::Hanafi { 1 } else { 0 };
    let date_text = format!("{:02}-{:02}-{:04}", date.day(), date.month(), date.year());
    format!(
        "{BASE_URL}{date_text}?latitude={lat}&longitude={lng}&method={}&school={school_id}&latitudeAdjustmentMethod={}",
        parameters.aladhan_id,
        high_latitude_rule.aladhan_id()
    )
}

/// Reads a time value like `"05:58"` or `"05:58 (GMT)"` and strictly parses `HH:mm`.
fn read_time(timings: &serde_json::Map<String, Value>, name: &str) -> Option<chrono::NaiveTime> {
    let raw = timings.get(name)?.as_str()?;
    if raw.trim().is_empty() {
        return None;
    }
    let trimmed = raw.trim();
    let text = match trimmed.find(' ') {
        Some(index) if index > 0 => &trimmed[..index],
        _ => trimmed,
    };
    parse_hh_mm(text)
}

/// Validates and parses one API response. Separate from HTTP so it can be tested directly.
pub fn parse_response(
    body: &str,
    date: NaiveDate,
    timezone: &str,
    high_latitude_rule: HighLatitudeRule,
) -> ProviderResult {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Err(ErrorKeys::API_INVALID_RESPONSE.into());
    };
    parse_value(&root, date, timezone, high_latitude_rule)
}

/// Validates and parses an already-decoded JSON value.
pub fn parse_value(
    root: &Value,
    date: NaiveDate,
    timezone: &str,
    high_latitude_rule: HighLatitudeRule,
) -> ProviderResult {
    let invalid = || Err(ErrorKeys::API_INVALID_RESPONSE.to_string());
    let Value::Object(root) = root else {
        return invalid();
    };

    if let Some(code) = root.get("code") {
        match code.as_i64() {
            Some(200) if code.is_number() => {}
            _ => return invalid(),
        }
    }

    let Some(Value::Object(data)) = root.get("data") else {
        return invalid();
    };

    // The returned date must be the requested local date.
    let expected_date = format!("{:02}-{:02}-{:04}", date.day(), date.month(), date.year());
    let returned_date = data
        .get("date")
        .and_then(|d| d.get("gregorian"))
        .and_then(|g| g.get("date"))
        .and_then(Value::as_str);
    if returned_date != Some(expected_date.as_str()) {
        return invalid();
    }

    // The returned timezone must match the saved timezone.
    if let Some(meta) = data.get("meta")
        && let Some(Value::String(returned_timezone)) = meta.get("timezone")
        && !returned_timezone.is_empty()
        && !returned_timezone.eq_ignore_ascii_case(timezone)
    {
        return invalid();
    }

    let Some(Value::Object(timings)) = data.get("timings") else {
        return invalid();
    };

    let Some(fajr) = read_time(timings, "Fajr") else {
        return invalid();
    };
    let Some(sunrise) = read_time(timings, "Sunrise") else {
        return invalid();
    };
    let Some(dhuhr) = read_time(timings, "Dhuhr") else {
        return invalid();
    };
    let Some(asr) = read_time(timings, "Asr") else {
        return invalid();
    };
    let Some(maghrib) = read_time(timings, "Maghrib") else {
        return invalid();
    };
    let Some(isha) = read_time(timings, "Isha") else {
        return invalid();
    };

    // Basic sanity checks. In high-latitude modes Fajr or Isha may wrap past midnight.
    if sunrise >= dhuhr || dhuhr >= asr || asr >= maghrib {
        return invalid();
    }
    if high_latitude_rule == HighLatitudeRule::None && (fajr >= sunrise || isha <= maghrib) {
        return invalid();
    }

    Ok(ProviderTimings {
        fajr,
        sunrise,
        dhuhr,
        asr,
        maghrib,
        isha,
    })
}

fn timeout_error() -> String {
    ErrorKeys::API_TIMEOUT.to_string()
}

/// Online provider backed by `ureq` (rustls). One agent is created per request so the 10-second
/// global timeout applies to the whole exchange.
#[derive(Clone, Copy, Debug, Default)]
pub struct AladhanProvider;

impl AladhanProvider {
    pub const NAME: &'static str = "AlAdhan Prayer Times API";

    pub fn new() -> Self {
        Self
    }

    /// Performs the HTTP request and maps transport failures to the same resource keys as the
    /// original provider.
    pub fn fetch(&self, request: &ProviderRequest) -> ProviderResult {
        if request.cancel.is_cancelled() {
            return Err(ErrorKeys::CANCELLED.into());
        }
        let url = build_url(
            request.date,
            request.latitude,
            request.longitude,
            request.method,
            request.school,
            request.high_latitude_rule,
        );
        // Outbound requests go through the privacy gateway: Strict Offline Mode blocks here,
        // before any transport is created, and only allowlisted HTTPS provider hosts pass.
        if let Err(block) = crate::privacy::check_outbound(&url, "prayer_refresh") {
            return Err(match block {
                crate::privacy::OutboundBlock::StrictOffline => ErrorKeys::STRICT_OFFLINE,
                _ => ErrorKeys::NETWORK_UNAVAILABLE,
            }
            .into());
        }
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(REQUEST_TIMEOUT))
            .http_status_as_error(false)
            .user_agent(crate::info::USER_AGENT)
            .build();
        let agent = ureq::Agent::new_with_config(config);
        let response = match agent.get(&url).call() {
            Ok(response) => response,
            Err(error) => return Err(map_transport_error(&error)),
        };
        if request.cancel.is_cancelled() {
            return Err(ErrorKeys::CANCELLED.into());
        }
        if !response.status().is_success() {
            return Err(ErrorKeys::API_INVALID_RESPONSE.into());
        }
        let body = match response.into_body().read_to_string() {
            Ok(body) => body,
            Err(error) => return Err(map_transport_error(&error)),
        };
        if request.cancel.is_cancelled() {
            return Err(ErrorKeys::CANCELLED.into());
        }
        parse_response(
            &body,
            request.date,
            &request.timezone,
            request.high_latitude_rule,
        )
    }
}

fn map_transport_error(error: &ureq::Error) -> String {
    match error {
        ureq::Error::Timeout(_) => timeout_error(),
        ureq::Error::Io(io) => match io.kind() {
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => timeout_error(),
            _ => ErrorKeys::NETWORK_UNAVAILABLE.to_string(),
        },
        _ => ErrorKeys::NETWORK_UNAVAILABLE.to_string(),
    }
}

impl PrayerTimeProvider for AladhanProvider {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn get_timings(&self, request: &ProviderRequest) -> ProviderResult {
        self.fetch(request)
    }
}
