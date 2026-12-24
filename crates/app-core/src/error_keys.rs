//! Localization resource keys for errors. Values are resource names, never user-facing text.

pub struct ErrorKeys;

impl ErrorKeys {
    pub const NETWORK_UNAVAILABLE: &'static str = "ErrNoInternet";
    pub const API_TIMEOUT: &'static str = "ErrApiTimeout";
    pub const API_INVALID_RESPONSE: &'static str = "ErrApiInvalidResponse";
    pub const MISSING_COORDINATES: &'static str = "ErrMissingCoordinates";
    pub const INVALID_TIMEZONE: &'static str = "ErrInvalidTimezone";
    pub const CALCULATION_FAILED: &'static str = "ErrCalculationFailed";
    pub const STRICT_OFFLINE: &'static str = "ErrStrictOffline";
    pub const UNKNOWN: &'static str = "ErrUnknown";
    /// Returned when the caller cancelled an in-flight operation (the C# `OperationCanceledException`).
    pub const CANCELLED: &'static str = "Cancelled";
}
