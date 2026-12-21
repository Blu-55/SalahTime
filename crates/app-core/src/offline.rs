//! Local calculation provider. Needs no internet connection.

use prayer_engine::{ProviderResult, calculate_timings, find_timezone};

use crate::error_keys::ErrorKeys;
use crate::provider::{PrayerTimeProvider, ProviderRequest};

#[derive(Clone, Copy, Debug, Default)]
pub struct OfflinePrayerTimeProvider;

impl OfflinePrayerTimeProvider {
    pub const NAME: &'static str = "Offline calculation";

    pub fn new() -> Self {
        Self
    }
}

impl PrayerTimeProvider for OfflinePrayerTimeProvider {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn get_timings(&self, request: &ProviderRequest) -> ProviderResult {
        if request.cancel.is_cancelled() {
            return Err(ErrorKeys::CANCELLED.into());
        }
        let Some(tz) = find_timezone(&request.timezone) else {
            return Err(ErrorKeys::INVALID_TIMEZONE.into());
        };
        match calculate_timings(
            request.date,
            request.latitude,
            request.longitude,
            tz,
            request.method,
            request.school,
            request.high_latitude_rule,
        ) {
            Some(timings) => Ok(timings),
            None => Err(ErrorKeys::CALCULATION_FAILED.into()),
        }
    }
}
