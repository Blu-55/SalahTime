//! Daily schedule, provider timing and result types.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};

use crate::types::{PrayerName, ScheduleOrigin};

/// Base prayer times for one day as local wall-clock times (`HH:mm`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderTimings {
    pub fajr: NaiveTime,
    pub sunrise: NaiveTime,
    pub dhuhr: NaiveTime,
    pub asr: NaiveTime,
    pub maghrib: NaiveTime,
    pub isha: NaiveTime,
}

impl ProviderTimings {
    pub fn get(&self, prayer: PrayerName) -> NaiveTime {
        match prayer {
            PrayerName::Fajr => self.fajr,
            PrayerName::Sunrise => self.sunrise,
            PrayerName::Dhuhr => self.dhuhr,
            PrayerName::Asr => self.asr,
            PrayerName::Maghrib => self.maghrib,
            PrayerName::Isha => self.isha,
        }
    }

    pub fn set(&mut self, prayer: PrayerName, time: NaiveTime) {
        match prayer {
            PrayerName::Fajr => self.fajr = time,
            PrayerName::Sunrise => self.sunrise = time,
            PrayerName::Dhuhr => self.dhuhr = time,
            PrayerName::Asr => self.asr = time,
            PrayerName::Maghrib => self.maghrib = time,
            PrayerName::Isha => self.isha = time,
        }
    }
}

/// Outcome of a prayer-time provider request; the error is a localization resource key.
pub type ProviderResult = Result<ProviderTimings, String>;

/// Today's prayer times in local wall-clock time, with user adjustments applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DailySchedule {
    pub date: NaiveDate,
    pub timezone: String,
    pub times: BTreeMap<PrayerName, NaiveDateTime>,
    pub origin: ScheduleOrigin,
    pub from_cache: bool,
    pub retrieved_utc: DateTime<Utc>,
}

impl DailySchedule {
    pub fn new(
        date: NaiveDate,
        timezone: impl Into<String>,
        times: BTreeMap<PrayerName, NaiveDateTime>,
        origin: ScheduleOrigin,
        from_cache: bool,
        retrieved_utc: DateTime<Utc>,
    ) -> Self {
        Self {
            date,
            timezone: timezone.into(),
            times,
            origin,
            from_cache,
            retrieved_utc,
        }
    }

    pub fn get(&self, prayer: PrayerName) -> Option<NaiveDateTime> {
        self.times.get(&prayer).copied()
    }
}

/// Result of loading today's or tomorrow's schedule; the error is a localization resource key.
pub type ScheduleResult = Result<DailySchedule, String>;
