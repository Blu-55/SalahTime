//! Network egress policy, audited gateway, typed diagnostic redaction and privacy summary.
//!
//! Strict Offline Mode blocks every outbound request before any transport is touched. In normal
//! mode only HTTPS requests to an explicit allowlist of provider hosts may leave the machine, and
//! every attempt is recorded in an audit log with query values removed.

use std::collections::VecDeque;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Hosts SalahTime is allowed to contact in normal (online) mode.
pub const ALLOWED_HOSTS: [&str; 2] = ["api.aladhan.com", "geocoding-api.open-meteo.com"];
pub const MAX_AUDIT_ENTRIES: usize = 200;

/// Why an outbound request was refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum OutboundBlock {
    StrictOffline,
    SchemeNotHttps,
    InvalidUrl,
    HostNotAllowlisted { host: String },
}

impl OutboundBlock {
    pub fn code(&self) -> &'static str {
        match self {
            OutboundBlock::StrictOffline => "strict_offline_mode",
            OutboundBlock::SchemeNotHttps => "scheme_not_https",
            OutboundBlock::InvalidUrl => "invalid_url",
            OutboundBlock::HostNotAllowlisted { .. } => "host_not_allowlisted",
        }
    }
}

impl fmt::Display for OutboundBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OutboundBlock::StrictOffline => write!(
                f,
                "Strict Offline Mode is on; all network access is blocked"
            ),
            OutboundBlock::SchemeNotHttps => write!(f, "Only HTTPS requests are allowed"),
            OutboundBlock::InvalidUrl => write!(f, "The request URL is not valid"),
            OutboundBlock::HostNotAllowlisted { host } => {
                write!(f, "Host {host:?} is not an allowlisted provider")
            }
        }
    }
}

/// Egress policy. `allowed_hosts` must contain plain lowercase hostnames (no wildcards, no
/// schemes, no ports).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatewayPolicy {
    pub strict_offline: bool,
    pub allowed_hosts: Vec<String>,
}

impl Default for GatewayPolicy {
    fn default() -> Self {
        Self {
            strict_offline: false,
            allowed_hosts: ALLOWED_HOSTS.iter().map(|s| s.to_string()).collect(),
        }
    }
}

impl GatewayPolicy {
    pub fn strict_offline() -> Self {
        Self {
            strict_offline: true,
            allowed_hosts: Vec::new(),
        }
    }

    pub fn standard() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), String> {
        for host in &self.allowed_hosts {
            if host.is_empty()
                || host.contains('*')
                || host.contains('/')
                || host.contains(':')
                || host.contains('@')
                || host.chars().any(char::is_whitespace)
                || *host != host.to_ascii_lowercase()
            {
                return Err(format!("invalid allowlisted host {host:?}"));
            }
        }
        if self.strict_offline && !self.allowed_hosts.is_empty() {
            return Err("Strict Offline Mode must not carry an active allowlist".into());
        }
        Ok(())
    }
}

/// A validated request target that is safe to log: origin and path only, query removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditedRequest {
    pub host: String,
    pub origin: String,
    pub path: String,
    /// URL safe for diagnostics: query string and fragment replaced by `<redacted>`.
    pub redacted_url: String,
}

/// Validates `url` against `policy` without any network activity.
pub fn authorize_url(policy: &GatewayPolicy, url: &str) -> Result<AuditedRequest, OutboundBlock> {
    if policy.strict_offline {
        return Err(OutboundBlock::StrictOffline);
    }
    let trimmed = url.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        if trimmed.starts_with("http://") || trimmed.contains("://") {
            return Err(OutboundBlock::SchemeNotHttps);
        }
        return Err(OutboundBlock::InvalidUrl);
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') || authority.chars().any(char::is_whitespace)
    {
        return Err(OutboundBlock::InvalidUrl);
    }
    // Only the default HTTPS port is accepted; explicit `:443` is stripped for matching.
    let host = if let Some(stripped) = authority.strip_suffix(":443") {
        stripped
    } else {
        authority
    };
    if host.is_empty() || host.contains(':') || host.starts_with('.') || host.ends_with('.') {
        return Err(OutboundBlock::InvalidUrl);
    }
    let host = host.to_ascii_lowercase();
    if !policy.allowed_hosts.iter().any(|allowed| allowed == &host) {
        return Err(OutboundBlock::HostNotAllowlisted { host });
    }
    let after = &rest[authority_end..];
    let path_and_query = after.split('#').next().unwrap_or("");
    let (path, _query) = match path_and_query.split_once('?') {
        Some((path, _)) => (path, true),
        None => (path_and_query, false),
    };
    let path = if path.is_empty() {
        "/".to_string()
    } else {
        path.to_string()
    };
    let origin = format!("https://{host}");
    let redacted_url = if path_and_query.contains('?') {
        format!("https://{host}{path}?<redacted>")
    } else {
        format!("https://{host}{path}")
    };
    Ok(AuditedRequest {
        host,
        origin,
        path,
        redacted_url,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum AuditOutcome {
    Allowed,
    Blocked(OutboundBlock),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub at_utc: DateTime<Utc>,
    pub purpose: String,
    pub origin: String,
    pub path: String,
    pub outcome: AuditOutcome,
}

impl AuditEntry {
    /// Safe single-line representation; never includes query values.
    pub fn safe_line(&self) -> String {
        match &self.outcome {
            AuditOutcome::Allowed => {
                format!(
                    "{} ALLOWED {} {}{}",
                    self.at_utc.to_rfc3339(),
                    self.purpose,
                    self.origin,
                    self.path
                )
            }
            AuditOutcome::Blocked(block) => format!(
                "{} BLOCKED {} {} ({})",
                self.at_utc.to_rfc3339(),
                self.purpose,
                self.origin,
                block.code()
            ),
        }
    }
}

/// Bounded in-memory audit log of outbound attempts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditLog {
    entries: VecDeque<AuditEntry>,
    max_entries: usize,
}

impl Default for AuditLog {
    fn default() -> Self {
        Self::new(MAX_AUDIT_ENTRIES)
    }
}

impl AuditLog {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            max_entries: max_entries.max(1),
        }
    }

    pub fn entries(&self) -> &VecDeque<AuditEntry> {
        &self.entries
    }

    fn push(&mut self, entry: AuditEntry) {
        if self.entries.len() >= self.max_entries {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    /// Checks the URL and records the attempt. The returned request is safe to hand to a
    /// transport only when this succeeds.
    pub fn check_and_record(
        &mut self,
        policy: &GatewayPolicy,
        url: &str,
        purpose: &str,
        now: DateTime<Utc>,
    ) -> Result<AuditedRequest, OutboundBlock> {
        match authorize_url(policy, url) {
            Ok(request) => {
                self.push(AuditEntry {
                    at_utc: now,
                    purpose: purpose.to_string(),
                    origin: request.origin.clone(),
                    path: request.path.clone(),
                    outcome: AuditOutcome::Allowed,
                });
                Ok(request)
            }
            Err(block) => {
                let origin = url
                    .split_once("://")
                    .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(""))
                    .filter(|authority| !authority.contains('@') && authority.len() <= 64)
                    .unwrap_or("")
                    .to_string();
                self.push(AuditEntry {
                    at_utc: now,
                    purpose: purpose.to_string(),
                    origin: if origin.is_empty() {
                        "invalid".into()
                    } else {
                        format!("https://{origin}")
                    },
                    path: String::new(),
                    outcome: AuditOutcome::Blocked(block.clone()),
                });
                Err(block)
            }
        }
    }

    /// Entries for the recent past, newest last.
    pub fn recent(&self, count: usize) -> Vec<&AuditEntry> {
        let len = self.entries.len();
        self.entries
            .iter()
            .skip(len.saturating_sub(count))
            .collect()
    }
}

/// Transport abstraction so the gateway can be tested without real network calls.
pub trait Transport {
    /// Performs one GET request. The URL is only ever called for requests authorized by the
    /// gateway's policy.
    fn get(&self, url: &str) -> Result<String, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GatewayError {
    Blocked(OutboundBlock),
    Transport(String),
}

impl fmt::Display for GatewayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GatewayError::Blocked(block) => write!(f, "{block}"),
            GatewayError::Transport(message) => write!(f, "Transport error: {message}"),
        }
    }
}

/// Audited gateway: the only path through which application features may perform a request.
pub struct AuditedGateway<T: Transport> {
    policy: GatewayPolicy,
    transport: T,
    pub audit: AuditLog,
}

impl<T: Transport> AuditedGateway<T> {
    pub fn new(policy: GatewayPolicy, transport: T) -> Result<Self, String> {
        policy.validate()?;
        Ok(Self {
            policy,
            transport,
            audit: AuditLog::default(),
        })
    }

    pub fn policy(&self) -> &GatewayPolicy {
        &self.policy
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn get(
        &mut self,
        url: &str,
        purpose: &str,
        now: DateTime<Utc>,
    ) -> Result<String, GatewayError> {
        let _request = self
            .audit
            .check_and_record(&self.policy, url, purpose, now)
            .map_err(GatewayError::Blocked)?;
        self.transport.get(url).map_err(|error| {
            // Transport error text is redacted before being surfaced.
            GatewayError::Transport(redact(&error).as_str().to_string())
        })
    }
}

/// A string that has passed through [`redact`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Redacted(String);

impl Redacted {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn looks_like_path(token: &str) -> bool {
    let trimmed =
        token.trim_matches(|c| matches!(c, '"' | '\'' | '(' | ')' | '[' | ']' | ',' | ';'));
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        return true;
    }
    if trimmed.starts_with("\\\\") {
        return true;
    }
    trimmed.starts_with("/home/")
        || trimmed.starts_with("/Users/")
        || trimmed.starts_with("/root/")
        || trimmed.starts_with("/tmp/")
        || trimmed.starts_with("/var/")
        || trimmed.starts_with("~/")
}

fn looks_like_email(token: &str) -> bool {
    let trimmed =
        token.trim_matches(|c| matches!(c, '"' | '\'' | '(' | ')' | '[' | ']' | ',' | ';' | '.'));
    let Some((local, domain)) = trimmed.split_once('@') else {
        return false;
    };
    !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
}

fn is_coordinate_part(part: &str) -> bool {
    let trimmed =
        part.trim_matches(|c| matches!(c, '"' | '\'' | '(' | ')' | '[' | ']' | ';' | '='));
    let Some((whole, decimals)) = trimmed.trim_start_matches('-').split_once('.') else {
        return false;
    };
    !whole.is_empty()
        && decimals.len() >= 4
        && whole.chars().all(|c| c.is_ascii_digit())
        && decimals.chars().all(|c| c.is_ascii_digit())
        && trimmed.parse::<f64>().is_ok()
}

fn looks_like_coordinate(token: &str) -> bool {
    let trimmed =
        token.trim_matches(|c| matches!(c, '"' | '\'' | '(' | ')' | '[' | ']' | ';' | '='));
    let mut parts = trimmed
        .split(',')
        .filter(|part| !part.trim().is_empty())
        .peekable();
    if parts.peek().is_none() {
        return false;
    }
    // Either a single coordinate value or a comma-separated pair/list of coordinates.
    parts.all(is_coordinate_part)
}

fn looks_like_secret(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    lower.contains("token=")
        || lower.contains("key=")
        || lower.contains("secret=")
        || lower.contains("password=")
        || lower.contains("bearer")
        || lower.starts_with("authorization:")
}

/// Redacts paths, e-mail addresses, coordinate-like decimals and secret-looking parameters from
/// free-form diagnostic text. Ordinary words and times are preserved.
pub fn redact(input: &str) -> Redacted {
    let mut out: Vec<String> = Vec::new();
    for token in input.split_whitespace() {
        let replacement = if looks_like_secret(token) {
            "<secret>"
        } else if looks_like_path(token) {
            "<path>"
        } else if looks_like_email(token) {
            "<email>"
        } else if looks_like_coordinate(token) {
            "<coordinate>"
        } else {
            out.push(token.to_string());
            continue;
        };
        out.push(replacement.to_string());
    }
    Redacted(out.join(" "))
}

/// Whether a diagnostic field may appear in a shareable report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sensitivity {
    Public,
    Sensitive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticField {
    pub key: String,
    pub value: String,
    pub sensitivity: Sensitivity,
}

/// Diagnostics report whose sensitive fields are never serialized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticReport {
    pub generated_at: DateTime<Utc>,
    fields: Vec<DiagnosticField>,
}

impl DiagnosticReport {
    pub fn new(generated_at: DateTime<Utc>) -> Self {
        Self {
            generated_at,
            fields: Vec::new(),
        }
    }

    pub fn push_public(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.fields.push(DiagnosticField {
            key: key.into(),
            value: value.into(),
            sensitivity: Sensitivity::Public,
        });
    }

    /// Sensitive fields are stored privately on the report object and only ever exported as
    /// `<redacted>`; they are never included verbatim in shareable output.
    pub fn push_sensitive(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.fields.push(DiagnosticField {
            key: key.into(),
            value: value.into(),
            sensitivity: Sensitivity::Sensitive,
        });
    }

    pub fn fields(&self) -> &[DiagnosticField] {
        &self.fields
    }

    /// Redacted key/value pairs including placeholders for sensitive fields.
    pub fn redacted_pairs(&self) -> Vec<(String, String)> {
        self.fields
            .iter()
            .map(|field| match field.sensitivity {
                Sensitivity::Public => {
                    (field.key.clone(), redact(&field.value).as_str().to_string())
                }
                Sensitivity::Sensitive => (field.key.clone(), "<redacted>".to_string()),
            })
            .collect()
    }

    /// Redacted JSON object. Public fields are redacted; sensitive fields become placeholders.
    pub fn redacted_json(&self) -> String {
        let mut map = serde_json::Map::new();
        map.insert(
            "generated_at_utc".into(),
            serde_json::Value::String(self.generated_at.to_rfc3339()),
        );
        let mut fields = serde_json::Map::new();
        for (key, value) in self.redacted_pairs() {
            fields.insert(key, serde_json::Value::String(value));
        }
        map.insert("fields".into(), serde_json::Value::Object(fields));
        serde_json::Value::Object(map).to_string()
    }

    /// Human-readable report for copy/paste.
    pub fn redacted_text(&self) -> String {
        let mut lines = vec![format!(
            "SalahTime diagnostics (generated {})",
            self.generated_at.to_rfc3339()
        )];
        for (key, value) in self.redacted_pairs() {
            lines.push(format!("{key}: {value}"));
        }
        lines.join("\n")
    }
}

/// Description of one local data store shown in the privacy dashboard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataStoreInfo {
    pub label: String,
    pub purpose: String,
    pub path: PathBuf,
    pub contains_location: bool,
    pub exists: bool,
}

/// Privacy dashboard data: network behaviour, stored data and offline guarantees.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivacySummary {
    pub strict_offline: bool,
    pub allowed_hosts: Vec<String>,
    pub stores: Vec<DataStoreInfo>,
    pub offline_capable: bool,
    pub notes: Vec<String>,
}

/// Builds the privacy dashboard view for a data directory.
pub fn privacy_summary(policy: &GatewayPolicy, data_dir: &Path) -> PrivacySummary {
    let stores = [
        (
            "Settings",
            "Location, calculation method and notification preferences",
            "settings.json",
            true,
        ),
        (
            "Today cache",
            "Today's prayer times and origin receipt",
            "today.json",
            true,
        ),
        (
            "Schedule cache",
            "Offline month/year calculated prayer times",
            "schedule-cache.json",
            true,
        ),
        (
            "Alert ledger",
            "Which notifications were delivered or skipped",
            "alerts.json",
            false,
        ),
        (
            "Saved locations",
            "Saved places and travel plans",
            "locations.json",
            true,
        ),
        (
            "Journal and events",
            "Private worship journal and custom events",
            "personal.json",
            true,
        ),
    ]
    .into_iter()
    .map(|(label, purpose, file, contains_location)| {
        let path = data_dir.join(file);
        DataStoreInfo {
            label: label.into(),
            purpose: purpose.into(),
            exists: path.exists(),
            path,
            contains_location,
        }
    })
    .collect();
    let mut notes = vec![
        "All prayer times can be calculated on this device without any internet connection.".into(),
        "Calculation is performed locally; only online refresh and city search use the network."
            .into(),
    ];
    if policy.strict_offline {
        notes.push("Strict Offline Mode is on: every outbound request is blocked before it leaves the app.".into());
    }
    PrivacySummary {
        strict_offline: policy.strict_offline,
        allowed_hosts: policy.allowed_hosts.clone(),
        stores,
        offline_capable: true,
        notes,
    }
}

/// Outcome of deleting selected local data files.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClearResult {
    pub deleted: Vec<PathBuf>,
    pub missing: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
}

/// Deletes the listed files (plus their `.bak` backups). Never touches files outside the list.
pub fn clear_files(paths: &[PathBuf]) -> ClearResult {
    let mut result = ClearResult::default();
    for path in paths {
        let backup = crate::storage::backup_path(path);
        for candidate in [path.clone(), backup] {
            match fs::remove_file(&candidate) {
                Ok(()) => result.deleted.push(candidate),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    result.missing.push(candidate)
                }
                Err(err) => result.failed.push((candidate, err.to_string())),
            }
        }
    }
    result
}

/// Active runtime egress policy shared by the built-in providers. Strict Offline Mode is a
/// process-wide switch applied by the controller whenever settings are loaded or saved; every
/// outbound provider request passes through [`check_outbound`] before any transport is created.
static STRICT_OFFLINE: AtomicBool = AtomicBool::new(false);
static RUNTIME_AUDIT: OnceLock<Mutex<AuditLog>> = OnceLock::new();

/// Switches Strict Offline Mode for the current process.
pub fn set_strict_offline(enabled: bool) {
    STRICT_OFFLINE.store(enabled, Ordering::SeqCst);
}

/// True while Strict Offline Mode blocks all outbound requests.
pub fn strict_offline() -> bool {
    STRICT_OFFLINE.load(Ordering::SeqCst)
}

/// The egress policy currently in force for the built-in providers.
pub fn runtime_policy() -> GatewayPolicy {
    if strict_offline() {
        GatewayPolicy::strict_offline()
    } else {
        GatewayPolicy::standard()
    }
}

/// Authorizes an outbound provider URL against the active runtime policy and records the
/// attempt (allowed or blocked) in a bounded process-wide audit log. Query values are never
/// stored. Callers must not create a transport when this returns `Err`.
pub fn check_outbound(url: &str, purpose: &str) -> Result<AuditedRequest, OutboundBlock> {
    let policy = runtime_policy();
    let audit = RUNTIME_AUDIT.get_or_init(|| Mutex::new(AuditLog::default()));
    match audit.lock() {
        Ok(mut log) => log.check_and_record(&policy, url, purpose, chrono::Utc::now()),
        Err(_) => authorize_url(&policy, url),
    }
}

/// Most recent outbound attempts (allowed and blocked) for the privacy dashboard.
pub fn runtime_audit_recent(count: usize) -> Vec<AuditEntry> {
    let audit = RUNTIME_AUDIT.get_or_init(|| Mutex::new(AuditLog::default()));
    match audit.lock() {
        Ok(log) => log.recent(count).into_iter().cloned().collect(),
        Err(_) => Vec::new(),
    }
}

/// Empties the process-wide outbound audit log.
pub fn clear_runtime_audit() {
    let audit = RUNTIME_AUDIT.get_or_init(|| Mutex::new(AuditLog::default()));
    if let Ok(mut log) = audit.lock() {
        *log = AuditLog::default();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use chrono::TimeZone;
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicU32, Ordering};

    static NEXT_DIR: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "slahtime-privacy-test-{}-{}",
                std::process::id(),
                NEXT_DIR.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct FakeTransport {
        calls: RefCell<Vec<String>>,
        response: Result<String, String>,
    }
    impl FakeTransport {
        fn ok() -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                response: Ok("{}".into()),
            }
        }
        fn failing(message: &str) -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                response: Err(message.into()),
            }
        }
        fn calls(&self) -> Vec<String> {
            self.calls.borrow().clone()
        }
    }
    impl Transport for FakeTransport {
        fn get(&self, url: &str) -> Result<String, String> {
            self.calls.borrow_mut().push(url.to_string());
            self.response.clone()
        }
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 19, 12, 0, 0).unwrap()
    }

    #[test]
    fn strict_offline_blocks_everything_before_transport() {
        let mut gateway =
            AuditedGateway::new(GatewayPolicy::strict_offline(), FakeTransport::ok()).unwrap();
        for url in [
            "https://api.aladhan.com/v1/timings/19-12-2026?latitude=51.5&longitude=-0.1",
            "https://geocoding-api.open-meteo.com/v1/search?name=London",
            "http://api.aladhan.com/v1/timings",
            "https://example.com/",
        ] {
            let result = gateway.get(url, "prayer_refresh", now());
            assert_eq!(
                result,
                Err(GatewayError::Blocked(OutboundBlock::StrictOffline)),
                "{url}"
            );
        }
        assert!(gateway.transport().calls().is_empty());
        assert_eq!(gateway.audit.entries().len(), 4);
        assert!(gateway.audit.entries().iter().all(|e| matches!(
            e.outcome,
            AuditOutcome::Blocked(OutboundBlock::StrictOffline)
        )));
        // No query values leak into the audit log.
        let lines: Vec<String> = gateway
            .audit
            .entries()
            .iter()
            .map(AuditEntry::safe_line)
            .collect();
        assert!(
            lines
                .iter()
                .all(|l| !l.contains("latitude") && !l.contains("London"))
        );
    }

    #[test]
    fn standard_policy_allows_only_https_allowlisted_hosts() {
        let policy = GatewayPolicy::standard();
        assert!(policy.validate().is_ok());
        let good = authorize_url(
            &policy,
            "https://api.aladhan.com/v1/timings/19-12-2026?latitude=51.5074&longitude=-0.1278",
        )
        .unwrap();
        assert_eq!(good.host, "api.aladhan.com");
        assert_eq!(good.path, "/v1/timings/19-12-2026");
        assert_eq!(
            good.redacted_url,
            "https://api.aladhan.com/v1/timings/19-12-2026?<redacted>"
        );
        assert!(authorize_url(&policy, "https://API.ALADHAN.COM:443/v1/timings").is_ok());

        assert_eq!(
            authorize_url(&policy, "http://api.aladhan.com/v1/timings"),
            Err(OutboundBlock::SchemeNotHttps)
        );
        assert_eq!(
            authorize_url(&policy, "ftp://api.aladhan.com/x"),
            Err(OutboundBlock::SchemeNotHttps)
        );
        assert_eq!(
            authorize_url(&policy, "api.aladhan.com/v1/timings"),
            Err(OutboundBlock::InvalidUrl)
        );
        assert_eq!(
            authorize_url(&policy, "https://api.aladhan.com@evil.example/v1/timings"),
            Err(OutboundBlock::InvalidUrl)
        );
        assert_eq!(
            authorize_url(&policy, "https://evil.example/?next=api.aladhan.com"),
            Err(OutboundBlock::HostNotAllowlisted {
                host: "evil.example".into()
            })
        );
        assert_eq!(
            authorize_url(&policy, "https://api.aladhan.com:8443/v1/timings"),
            Err(OutboundBlock::InvalidUrl)
        );
        assert_eq!(
            authorize_url(
                &policy,
                "https://geocoding-api.open-meteo.com/v1/search?name=London"
            ),
            authorize_url(
                &policy,
                "https://geocoding-api.open-meteo.com/v1/search?name=London"
            )
        );

        // Invalid allowlists and strict-offline contradictions are rejected.
        let bad = GatewayPolicy {
            strict_offline: false,
            allowed_hosts: vec!["*.example.com".into()],
        };
        assert!(bad.validate().is_err());
        let contradiction = GatewayPolicy {
            strict_offline: true,
            allowed_hosts: vec!["api.aladhan.com".into()],
        };
        assert!(contradiction.validate().is_err());
        assert!(AuditedGateway::new(contradiction, FakeTransport::ok()).is_err());
        let custom = GatewayPolicy {
            strict_offline: false,
            allowed_hosts: vec!["prayer.example.org".into()],
        };
        assert!(authorize_url(&custom, "https://prayer.example.org/times").is_ok());
        assert!(authorize_url(&custom, "https://api.aladhan.com/v1/timings").is_err());
    }

    #[test]
    fn runtime_policy_blocks_in_strict_offline_and_audits_attempts() {
        let previous = strict_offline();
        set_strict_offline(true);
        clear_runtime_audit();
        let blocked = check_outbound(
            "https://api.aladhan.com/v1/timings/19-12-2026?latitude=51.5074&longitude=-0.1278",
            "prayer_refresh",
        );
        assert_eq!(blocked, Err(OutboundBlock::StrictOffline));
        let entries = runtime_audit_recent(10);
        assert_eq!(entries.len(), 1);
        assert!(matches!(
            entries[0].outcome,
            AuditOutcome::Blocked(OutboundBlock::StrictOffline)
        ));
        assert!(!entries[0].safe_line().contains("latitude"));

        set_strict_offline(false);
        assert!(
            check_outbound(
                "https://api.aladhan.com/v1/timings/19-12-2026",
                "prayer_refresh"
            )
            .is_ok()
        );
        assert_eq!(
            check_outbound("https://evil.example/x", "prayer_refresh"),
            Err(OutboundBlock::HostNotAllowlisted {
                host: "evil.example".into()
            })
        );
        assert_eq!(runtime_audit_recent(10).len(), 3);
        clear_runtime_audit();
        assert!(runtime_audit_recent(10).is_empty());
        set_strict_offline(previous);
    }

    #[test]
    fn gateway_records_attempts_and_redacts_transport_errors() {
        let mut gateway = AuditedGateway::new(
            GatewayPolicy::standard(),
            FakeTransport::failing(
                "failed at C:\\Users\\Hamza\\AppData\\Local\\x.json for hamza@example.com",
            ),
        )
        .unwrap();
        let result = gateway.get(
            "https://api.aladhan.com/v1/timings/19-12-2026?latitude=51.5074&longitude=-0.1278",
            "prayer_refresh",
            now(),
        );
        match result {
            Err(GatewayError::Transport(message)) => {
                assert!(!message.contains("Hamza"));
                assert!(!message.contains("hamza@example.com"));
                assert!(message.contains("<path>"));
                assert!(message.contains("<email>"));
            }
            other => panic!("expected redacted transport error, got {other:?}"),
        }
        // Allowed request was forwarded once and audited with the query stripped.
        assert_eq!(gateway.transport().calls().len(), 1);
        let entry = gateway.audit.recent(1)[0];
        assert!(matches!(entry.outcome, AuditOutcome::Allowed));
        assert!(!entry.safe_line().contains("latitude"));
        assert_eq!(entry.path, "/v1/timings/19-12-2026");

        // Blocked attempts never reach the transport.
        assert!(
            gateway
                .get("https://evil.example/x", "test", now())
                .is_err()
        );
        assert_eq!(gateway.transport().calls().len(), 1);
        assert_eq!(gateway.audit.entries().len(), 2);
    }

    #[test]
    fn audit_log_is_bounded() {
        let mut log = AuditLog::new(3);
        let policy = GatewayPolicy::standard();
        for i in 0..5 {
            let url = format!("https://api.aladhan.com/v1/timings/{i}");
            log.check_and_record(&policy, &url, "test", now() + chrono::Duration::seconds(i))
                .unwrap();
        }
        assert_eq!(log.entries().len(), 3);
        assert_eq!(log.entries().front().unwrap().path, "/v1/timings/2");
        assert_eq!(log.entries().back().unwrap().path, "/v1/timings/4");
    }

    #[test]
    fn redaction_removes_private_values_but_keeps_ordinary_text() {
        let input = "Version 2.1.2 time 17:45 at C:\\Users\\Hamza\\OneDrive\\Data\\settings.json contact hamza@example.com coords 51.5074,-0.1278 /home/hamza/.config/token=abc123 Authorization:Bearer-xyz";
        let redacted = redact(input).as_str().to_string();
        assert!(redacted.contains("Version 2.1.2"));
        assert!(redacted.contains("17:45"));
        assert!(!redacted.contains("Hamza"));
        assert!(!redacted.contains("hamza@example.com"));
        assert!(!redacted.contains("51.5074"));
        assert!(!redacted.contains("-0.1278"));
        assert!(!redacted.contains("abc123"));
        assert!(!redacted.contains("xyz"));
        assert!(redacted.contains("<path>"));
        assert!(redacted.contains("<email>"));
        assert!(redacted.contains("<coordinate>"));
        assert!(redacted.contains("<secret>"));
        assert_eq!(
            redact("nothing private here").as_str(),
            "nothing private here"
        );
        assert_eq!(redact("").as_str(), "");
        assert!(redacted.contains("<path>"));
    }

    #[test]
    fn typed_diagnostics_never_serialize_sensitive_values() {
        let mut report = DiagnosticReport::new(now());
        report.push_public("app_version", "2.1.2");
        report.push_public("note", "location file C:\\Users\\Hamza\\settings.json");
        report.push_sensitive("latitude", "51.5074");
        report.push_sensitive("user_email", "hamza@example.com");
        report.push_sensitive("city", "London");

        let json = report.redacted_json();
        assert!(json.contains("2.1.2"));
        assert!(!json.contains("Hamza"));
        assert!(!json.contains("hamza@example.com"));
        assert!(!json.contains("51.5074"));
        assert!(!json.contains("London"));
        assert!(json.contains("<redacted>"));
        assert!(json.contains("<path>"));

        let text = report.redacted_text();
        assert!(!text.contains("hamza@example.com"));
        assert!(text.contains("latitude: <redacted>"));
        assert!(text.contains("app_version: 2.1.2"));
        // The typed fields keep their classification for in-app use.
        assert_eq!(
            report
                .fields()
                .iter()
                .filter(|f| f.sensitivity == Sensitivity::Sensitive)
                .count(),
            3
        );
        let pairs = report.redacted_pairs();
        assert_eq!(
            pairs.iter().find(|(k, _)| k == "city").unwrap().1,
            "<redacted>"
        );
    }

    #[test]
    fn privacy_summary_and_clearing_data_files() {
        let dir = TempDir::new();
        let data_dir = dir.0.join("data");
        fs::create_dir_all(&data_dir).unwrap();
        fs::write(data_dir.join("settings.json"), b"{}").unwrap();
        fs::write(data_dir.join("settings.json.bak"), b"{}").unwrap();
        fs::write(data_dir.join("alerts.json"), b"{}").unwrap();

        let summary = privacy_summary(&GatewayPolicy::strict_offline(), &data_dir);
        assert!(summary.strict_offline);
        assert!(summary.offline_capable);
        assert!(summary.allowed_hosts.is_empty());
        assert_eq!(summary.stores.len(), 6);
        let settings = summary
            .stores
            .iter()
            .find(|s| s.label == "Settings")
            .unwrap();
        assert!(settings.exists && settings.contains_location);
        assert!(
            summary
                .notes
                .iter()
                .any(|n| n.contains("Strict Offline Mode is on"))
        );
        assert!(
            summary
                .stores
                .iter()
                .find(|s| s.label == "Alert ledger")
                .unwrap()
                .exists
        );
        assert!(
            !summary
                .stores
                .iter()
                .find(|s| s.label == "Saved locations")
                .unwrap()
                .exists
        );

        let result = clear_files(&[
            data_dir.join("settings.json"),
            data_dir.join("alerts.json"),
            data_dir.join("does-not-exist.json"),
        ]);
        assert_eq!(result.failed.len(), 0);
        assert!(result.deleted.iter().any(|p| p.ends_with("settings.json")));
        assert!(
            result
                .deleted
                .iter()
                .any(|p| p.ends_with("settings.json.bak"))
        );
        assert!(!data_dir.join("settings.json").exists());
        assert!(!data_dir.join("settings.json.bak").exists());
        assert!(!data_dir.join("alerts.json").exists());
        assert!(
            result
                .missing
                .iter()
                .any(|p| p.ends_with("alerts.json.bak"))
        );
        assert!(
            result
                .missing
                .iter()
                .any(|p| p.ends_with("does-not-exist.json"))
        );

        // Clearing an unrelated file list never deletes other files.
        let keep = clear_files(&[data_dir.join("missing.json")]);
        assert_eq!(keep.failed.len(), 0);
    }
}
