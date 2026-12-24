//! Application identity and metadata, kept identical to the original `AppInfo`.

/// Product version shown in About and the installer.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Public project link (kept exactly as shipped by the original).
pub const GITHUB_URL: &str = "https://github.com/";
pub const APP_TITLE: &str = "SalahTime";
pub const USER_AGENT: &str = concat!("SalahTime/", env!("CARGO_PKG_VERSION"));
/// Attribution shown in Settings and the installer.
pub const PRAYER_API_ATTRIBUTION: &str = "AlAdhan Prayer Times API (aladhan.com)";
pub const LOCATION_API_ATTRIBUTION: &str = "Open-Meteo Geocoding API (open-meteo.com)";

/// Display label for the version line, for example `Version 2.2.0`.
pub fn version_label() -> String {
    format!("Version {VERSION}")
}
