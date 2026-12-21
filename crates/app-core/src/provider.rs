//! Common provider interface for online and offline prayer-time sources.

use chrono::NaiveDate;
use prayer_engine::{AsrSchool, CalculationMethod, HighLatitudeRule, ProviderResult};

use crate::cancel::CancelToken;

/// One prayer-time request.
#[derive(Clone, Debug)]
pub struct ProviderRequest {
    pub date: NaiveDate,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: String,
    pub method: CalculationMethod,
    pub school: AsrSchool,
    pub high_latitude_rule: HighLatitudeRule,
    pub cancel: CancelToken,
}

/// Common interface for online and offline prayer-time sources. The error is a resource key.
pub trait PrayerTimeProvider: Send + Sync {
    fn name(&self) -> &str;
    fn get_timings(&self, request: &ProviderRequest) -> ProviderResult;
}
