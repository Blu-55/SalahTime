//! Personal data: saved locations, travel mode windows, mosques, custom events, prayer journal
//! and qada tracking, Ramadan helpers and educational notes.
//!
//! Everything is local JSON with atomic writes and `.bak` recovery. Locations carry their own
//! IANA time zone and coordinates; switching location for travel never mutates the base settings
//! file silently, it produces a settings copy for schedule calculation.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::Path;

use chrono::{DateTime, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Utc};
use prayer_engine::{PrayerName, find_timezone};
use serde::{Deserialize, Serialize};
use settings::AppSettings;

use crate::hijri::{self, HijriDate};
use crate::storage::{LoadState, load_json_with_recovery, save_json_atomic};
use crate::trust::ScheduleModel;

pub const PERSONAL_SCHEMA_VERSION: u32 = 1;
pub const MAX_SAVED_LOCATIONS: usize = 50;
pub const MAX_TRAVEL_WINDOWS: usize = 32;
pub const MAX_MOSQUES: usize = 100;
pub const MAX_CUSTOM_EVENTS: usize = 200;
pub const MAX_JOURNAL_DAYS: usize = 4000;

fn validate_id(id: &str, what: &str) -> Result<(), String> {
    if id.trim().is_empty() || id.len() > 64 {
        return Err(format!("{what} id must be 1..=64 characters"));
    }
    if id.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!(
            "{what} id must not contain whitespace or control characters"
        ));
    }
    Ok(())
}

fn validate_coordinates(latitude: f64, longitude: f64, what: &str) -> Result<(), String> {
    if !latitude.is_finite() || !longitude.is_finite() {
        return Err(format!("{what} coordinates must be finite numbers"));
    }
    if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
        return Err(format!("{what} coordinates are out of range"));
    }
    Ok(())
}

fn validate_timezone(timezone: &str, what: &str) -> Result<(), String> {
    if find_timezone(timezone).is_none() {
        return Err(format!(
            "{what} time zone {timezone:?} is not a valid IANA time zone"
        ));
    }
    Ok(())
}

fn local_in_timezone(
    timezone: &str,
    local: NaiveDateTime,
    what: &str,
) -> Result<DateTime<Utc>, String> {
    let tz = find_timezone(timezone)
        .ok_or_else(|| format!("{what} time zone {timezone:?} is not a valid IANA time zone"))?;
    match tz.from_local_datetime(&local) {
        LocalResult::Single(dt) => Ok(dt.with_timezone(&Utc)),
        LocalResult::Ambiguous(earlier, _) => Ok(earlier.with_timezone(&Utc)),
        LocalResult::None => Err(format!(
            "{what} local time {} does not exist in {timezone} (DST gap)",
            local.format("%Y-%m-%d %H:%M")
        )),
    }
}

fn haversine_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    const EARTH_RADIUS_KM: f64 = 6371.0088;
    let phi1 = lat1.to_radians();
    let phi2 = lat2.to_radians();
    let d_phi = (lat2 - lat1).to_radians();
    let d_lambda = (lon2 - lon1).to_radians();
    let a = (d_phi / 2.0).sin().powi(2) + phi1.cos() * phi2.cos() * (d_lambda / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_KM * a.sqrt().asin()
}

/// A place the user can switch to without re-searching.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedLocation {
    pub id: String,
    pub label: String,
    pub city: String,
    pub country: String,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: String,
}

impl SavedLocation {
    /// Builds a saved location from the current app settings. `id` must be unique in the store.
    pub fn from_settings(settings: &AppSettings, id: impl Into<String>) -> Result<Self, String> {
        let id = id.into();
        let Some(latitude) = settings.Latitude else {
            return Err("settings do not contain a latitude".into());
        };
        let Some(longitude) = settings.Longitude else {
            return Err("settings do not contain a longitude".into());
        };
        let label = if !settings.City.trim().is_empty() {
            settings.City.trim().to_string()
        } else {
            format!("{latitude:.4}, {longitude:.4}")
        };
        let location = Self {
            id,
            label,
            city: settings.City.trim().to_string(),
            country: settings.Country.trim().to_string(),
            latitude,
            longitude,
            timezone: settings.Timezone.trim().to_string(),
        };
        location.validate()?;
        Ok(location)
    }

    pub fn validate(&self) -> Result<(), String> {
        validate_id(&self.id, "location")?;
        if self.label.trim().is_empty() || self.label.chars().count() > 120 {
            return Err("location label must be 1..=120 characters".into());
        }
        validate_coordinates(self.latitude, self.longitude, "location")?;
        validate_timezone(&self.timezone, "location")
    }

    /// Human-readable name: `label` followed by city/country when they add information.
    pub fn display_name(&self) -> String {
        let mut parts = vec![self.label.trim().to_string()];
        for part in [self.city.trim(), self.country.trim()] {
            if !part.is_empty() && !parts.iter().any(|p| p.eq_ignore_ascii_case(part)) {
                parts.push(part.to_string());
            }
        }
        parts.join(", ")
    }

    pub fn distance_km(&self, latitude: f64, longitude: f64) -> f64 {
        haversine_km(self.latitude, self.longitude, latitude, longitude)
    }

    /// Returns a copy of `base` with the location fields replaced, leaving every other setting
    /// (method, reminders, theme) untouched.
    pub fn apply_to(&self, base: &AppSettings) -> AppSettings {
        let mut settings = base.clone();
        settings.City = if self.city.trim().is_empty() {
            self.label.trim().to_string()
        } else {
            self.city.trim().to_string()
        };
        settings.Country = self.country.trim().to_string();
        settings.Latitude = Some(self.latitude);
        settings.Longitude = Some(self.longitude);
        settings.Timezone = self.timezone.clone();
        settings
    }
}

/// A travel window during which one saved location replaces the base location. Windows are
/// half-open `[starts_utc, ends_utc)` and must not overlap.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TravelWindow {
    pub id: String,
    pub label: String,
    pub location_id: String,
    pub starts_utc: DateTime<Utc>,
    pub ends_utc: DateTime<Utc>,
}

impl TravelWindow {
    pub fn validate(&self) -> Result<(), String> {
        validate_id(&self.id, "travel window")?;
        if self.label.trim().is_empty() || self.label.chars().count() > 120 {
            return Err("travel window label must be 1..=120 characters".into());
        }
        validate_id(&self.location_id, "travel window location")?;
        if self.ends_utc <= self.starts_utc {
            return Err("travel window must end after it starts".into());
        }
        Ok(())
    }

    /// Half-open containment: starts at `starts_utc`, no longer active at `ends_utc`.
    pub fn active_at(&self, at: DateTime<Utc>) -> bool {
        self.starts_utc <= at && at < self.ends_utc
    }

    pub fn overlaps(&self, other: &TravelWindow) -> bool {
        self.starts_utc < other.ends_utc && other.starts_utc < self.ends_utc
    }

    /// Builds a window from wall-clock start/end dates in the destination location's time zone.
    /// DST overlaps use the earlier instant; gaps are rejected rather than guessed.
    pub fn from_local_dates(
        id: impl Into<String>,
        label: impl Into<String>,
        location: &SavedLocation,
        starts_on: NaiveDate,
        ends_before: NaiveDate,
    ) -> Result<Self, String> {
        if ends_before <= starts_on {
            return Err("travel window must end after it starts".into());
        }
        let start_local = starts_on
            .and_hms_opt(0, 0, 0)
            .ok_or_else(|| "invalid start date".to_string())?;
        let end_local = ends_before
            .and_hms_opt(0, 0, 0)
            .ok_or_else(|| "invalid end date".to_string())?;
        let window = Self {
            id: id.into(),
            label: label.into(),
            location_id: location.id.clone(),
            starts_utc: local_in_timezone(&location.timezone, start_local, "travel window start")?,
            ends_utc: local_in_timezone(&location.timezone, end_local, "travel window end")?,
        };
        window.validate()?;
        Ok(window)
    }
}

/// A mosque or prayer room saved by the user, optionally linked to an imported timetable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mosque {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub country: String,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: String,
    #[serde(default)]
    pub notes: String,
    /// Identifier of an imported official timetable, when one has been added for this mosque.
    #[serde(default)]
    pub timetable_import_id: Option<String>,
}

impl Mosque {
    pub fn validate(&self) -> Result<(), String> {
        validate_id(&self.id, "mosque")?;
        if self.name.trim().is_empty() || self.name.chars().count() > 120 {
            return Err("mosque name must be 1..=120 characters".into());
        }
        if self.notes.chars().count() > 2000 {
            return Err("mosque notes must be at most 2000 characters".into());
        }
        validate_coordinates(self.latitude, self.longitude, "mosque")?;
        validate_timezone(&self.timezone, "mosque")
    }

    pub fn distance_km(&self, latitude: f64, longitude: f64) -> f64 {
        haversine_km(self.latitude, self.longitude, latitude, longitude)
    }
}

/// A user-created event shown in countdowns. Final, historical facts only; nothing is invented.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomEvent {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub notes: String,
    pub at_utc: DateTime<Utc>,
    pub created_at_utc: DateTime<Utc>,
}

impl CustomEvent {
    pub fn validate(&self) -> Result<(), String> {
        validate_id(&self.id, "event")?;
        if self.title.trim().is_empty() || self.title.chars().count() > 120 {
            return Err("event title must be 1..=120 characters".into());
        }
        if self.notes.chars().count() > 2000 {
            return Err("event notes must be at most 2000 characters".into());
        }
        Ok(())
    }

    /// Builds an event from a local wall-clock date/time in the selected time zone.
    pub fn from_local(
        id: impl Into<String>,
        title: impl Into<String>,
        notes: impl Into<String>,
        timezone: &str,
        local: NaiveDateTime,
        created_at_utc: DateTime<Utc>,
    ) -> Result<Self, String> {
        let event = Self {
            id: id.into(),
            title: title.into(),
            notes: notes.into(),
            at_utc: local_in_timezone(timezone, local, "event")?,
            created_at_utc,
        };
        event.validate()?;
        Ok(event)
    }
}

/// How a logged prayer was performed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrayerStatus {
    OnTime,
    Late,
    /// Missed and not yet made up; counted in the qada balance.
    Missed,
    /// Missed earlier and now made up (qada completed); no longer owed.
    Qada,
    Excused,
}

impl PrayerStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            PrayerStatus::OnTime => "on_time",
            PrayerStatus::Late => "late",
            PrayerStatus::Missed => "missed",
            PrayerStatus::Qada => "qada",
            PrayerStatus::Excused => "excused",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            PrayerStatus::OnTime => "On time",
            PrayerStatus::Late => "Late",
            PrayerStatus::Missed => "Missed (qada owed)",
            PrayerStatus::Qada => "Qada completed",
            PrayerStatus::Excused => "Excused",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrayerJournal {
    /// Civil date -> prayer -> status. Sunrise is never recorded.
    #[serde(default)]
    pub entries: BTreeMap<NaiveDate, BTreeMap<PrayerName, PrayerStatus>>,
}

impl PrayerJournal {
    fn validate_prayer(prayer: PrayerName) -> Result<(), String> {
        if prayer == PrayerName::Sunrise {
            return Err("Sunrise is not a prayer and is not recorded in the journal".into());
        }
        Ok(())
    }

    pub fn record(
        &mut self,
        date: NaiveDate,
        prayer: PrayerName,
        status: PrayerStatus,
    ) -> Result<(), String> {
        Self::validate_prayer(prayer)?;
        if !self.entries.contains_key(&date) && self.entries.len() >= MAX_JOURNAL_DAYS {
            return Err(format!(
                "journal is limited to {MAX_JOURNAL_DAYS} recorded days; clear old days first"
            ));
        }
        self.entries.entry(date).or_default().insert(prayer, status);
        Ok(())
    }

    /// Marks a missed prayer as made up. Fails when it was not recorded as `Missed`.
    pub fn complete_qada(&mut self, date: NaiveDate, prayer: PrayerName) -> Result<(), String> {
        Self::validate_prayer(prayer)?;
        let Some(day) = self.entries.get_mut(&date) else {
            return Err(format!("no journal entry exists for {date}"));
        };
        match day.get(&prayer) {
            Some(PrayerStatus::Missed) => {
                day.insert(prayer, PrayerStatus::Qada);
                Ok(())
            }
            Some(other) => Err(format!(
                "{} on {date} is {}, not missed",
                prayer.as_str(),
                other.as_str()
            )),
            None => Err(format!("{} on {date} is not recorded", prayer.as_str())),
        }
    }

    /// Number of missed prayers still owed, per obligatory prayer.
    pub fn qada_due(&self) -> BTreeMap<PrayerName, usize> {
        let mut due = BTreeMap::new();
        for day in self.entries.values() {
            for (&prayer, &status) in day {
                if status == PrayerStatus::Missed {
                    *due.entry(prayer).or_insert(0) += 1;
                }
            }
        }
        due
    }

    pub fn qada_due_for(&self, prayer: PrayerName) -> usize {
        self.entries
            .values()
            .filter(|day| day.get(&prayer) == Some(&PrayerStatus::Missed))
            .count()
    }

    pub fn total_qada_due(&self) -> usize {
        self.qada_due().values().sum()
    }

    /// Counts of each status across the journal.
    pub fn status_counts(&self) -> BTreeMap<&'static str, usize> {
        let mut counts = BTreeMap::new();
        for day in self.entries.values() {
            for status in day.values() {
                *counts.entry(status.as_str()).or_insert(0) += 1;
            }
        }
        counts
    }

    pub fn day(&self, date: NaiveDate) -> Option<&BTreeMap<PrayerName, PrayerStatus>> {
        self.entries.get(&date)
    }
}

/// Ramadan date range computed from the tabular Hijri calendar. The UI must label it as an
/// estimate and defer to local moon sighting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RamadanRange {
    pub hijri_year: i32,
    pub first_day: NaiveDate,
    pub last_day: NaiveDate,
    pub estimated: bool,
}

impl RamadanRange {
    pub fn contains(&self, date: NaiveDate) -> bool {
        self.first_day <= date && date <= self.last_day
    }

    pub fn length_days(&self) -> u32 {
        (self.last_day - self.first_day).num_days() as u32 + 1
    }

    pub fn day_of(&self, date: NaiveDate) -> Option<u8> {
        if self.contains(date) {
            Some(((date - self.first_day).num_days() as u8) + 1)
        } else {
            None
        }
    }
}

/// Ramadan range for a Hijri year using the tabular calendar (month 9).
pub fn ramadan_range_for_hijri_year(hijri_year: i32) -> Option<RamadanRange> {
    let first_day = hijri::to_gregorian(HijriDate {
        year: hijri_year,
        month: 9,
        day: 1,
    })?;
    let length = i64::from(hijri::days_in_month(hijri_year, 9));
    let last_day = hijri::jdn_to_gregorian(hijri::gregorian_to_jdn(first_day) + length - 1)?;
    Some(RamadanRange {
        hijri_year,
        first_day,
        last_day,
        estimated: true,
    })
}

/// The Ramadan range containing `date`, if any.
pub fn ramadan_range_containing(date: NaiveDate) -> Option<RamadanRange> {
    let hijri = hijri::to_hijri(date);
    let range = ramadan_range_for_hijri_year(hijri.year)?;
    range.contains(date).then_some(range)
}

/// The next Ramadan range: the current one if `from` falls inside Ramadan, otherwise the start of
/// the next Ramadan.
pub fn next_ramadan(from: NaiveDate) -> Option<RamadanRange> {
    let hijri = hijri::to_hijri(from);
    let candidates = [
        hijri.year,
        hijri.year.checked_add(1)?,
        hijri.year.checked_add(2)?,
    ];
    for year in candidates {
        let range = ramadan_range_for_hijri_year(year)?;
        if range.last_day >= from {
            return Some(range);
        }
    }
    None
}

/// Fasting boundaries for one civil day, taken only from the supplied schedule when present.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RamadanDayPlan {
    pub date: NaiveDate,
    pub ramadan_day: u8,
    pub hijri_year: i32,
    pub fajr_utc: DateTime<Utc>,
    pub maghrib_utc: DateTime<Utc>,
    pub fajr_local: NaiveDateTime,
    pub maghrib_local: NaiveDateTime,
    pub estimated: bool,
}

impl RamadanDayPlan {
    pub fn fasting_duration_minutes(&self) -> i64 {
        (self.maghrib_utc - self.fajr_utc).num_minutes()
    }
}

/// Builds a Ramadan fasting plan for `date` from a schedule. Returns `None` outside Ramadan or
/// when Fajr/Maghrib are unavailable, so no times are fabricated.
pub fn ramadan_day_plan(model: &ScheduleModel, date: NaiveDate) -> Option<RamadanDayPlan> {
    let range = ramadan_range_containing(date)?;
    let ramadan_day = range.day_of(date)?;
    let fajr = model.get(PrayerName::Fajr)?;
    let maghrib = model.get(PrayerName::Maghrib)?;
    Some(RamadanDayPlan {
        date,
        ramadan_day,
        hijri_year: range.hijri_year,
        fajr_utc: fajr.effective_utc,
        maghrib_utc: maghrib.effective_utc,
        fajr_local: fajr.effective_local,
        maghrib_local: maghrib.effective_local,
        estimated: true,
    })
}

/// Short educational notes shown in the app. Text is explanatory, not a fatwa or a substitute
/// for local scholars or mosque guidance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct EducationTopic {
    pub id: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub body: &'static str,
}

pub const EDUCATION_TOPICS: &[EducationTopic] = &[
    EducationTopic {
        id: "how_times_are_calculated",
        title: "How prayer times are calculated",
        summary: "Prayer times follow the sun's position, not a fixed clock time.",
        body: "Fajr and Isha use twilight angles or a fixed interval after Maghrib depending on the method. Dhuhr is just after solar noon, Asr depends on the shadow ratio (Standard or Hanafi), and Maghrib begins at sunset. Because the sun changes position every day, times shift gradually through the year. Every schedule in SalahTime shows which method and source produced it.",
    },
    EducationTopic {
        id: "choosing_a_method",
        title: "Choosing a calculation method",
        summary: "Use the method followed by your local mosque or community.",
        body: "Different organisations use slightly different Fajr and Isha angles or intervals. That can change Fajr and Isha by several minutes while Dhuhr, Asr and Maghrib usually stay close. If your mosque publishes a timetable, importing it (or comparing it) is more accurate for your congregation than picking a method by name alone.",
    },
    EducationTopic {
        id: "high_latitude",
        title: "High latitudes and polar days",
        summary: "Near the poles twilight can last all night or not occur at all.",
        body: "At high latitudes Fajr or Isha may have no astronomical solution in summer. A high-latitude rule (Middle of the Night, One-Seventh, or Angle-Based) estimates those prayers from the night length. Where even the sun does not rise or set, SalahTime reports the calculation as unavailable rather than inventing times. Follow your local mosque in those cases.",
    },
    EducationTopic {
        id: "dst_and_travel",
        title: "Travel, time zones and daylight saving",
        summary: "Times are stored as UTC instants with a local civil date and IANA zone.",
        body: "When travel mode switches to another saved location, SalahTime recalculates using that location's coordinates and time zone. Daylight-saving changes are handled explicitly: local times that do not exist are left unavailable, and repeated local times use the earlier instant. Keeping instants in UTC prevents reminders from drifting across a clock change.",
    },
    EducationTopic {
        id: "adhan_and_iqamah",
        title: "Adhan and Iqamah are different",
        summary: "The call to prayer and the start of the congregation are not the same time.",
        body: "Adhan is when the prayer time begins. Iqamah is when the congregation stands, usually a few minutes later and set by the mosque. SalahTime's calculated or imported times are prayer entry times; it never silently adds a guessed Iqamah delay. If your mosque's Iqamah timetable differs, keep it as a separate note or allowed adjustment.",
    },
    EducationTopic {
        id: "offline_privacy",
        title: "Offline use and privacy",
        summary: "Calculation happens on this device; network use is optional and audited.",
        body: "All prayer-time calculation runs locally, so the app works without an internet connection. Strict Offline Mode blocks every outbound request before it is attempted. Online mode only allows HTTPS requests to allowlisted provider hosts. Location coordinates, paths and other private values are redacted from diagnostics you share.",
    },
];

pub fn education_topic(id: &str) -> Option<&'static EducationTopic> {
    EDUCATION_TOPICS.iter().find(|topic| topic.id == id)
}

/// All personal data stored for the user.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PersonalData {
    pub schema_version: u32,
    #[serde(default)]
    pub saved_locations: Vec<SavedLocation>,
    #[serde(default)]
    pub travel_windows: Vec<TravelWindow>,
    #[serde(default)]
    pub mosques: Vec<Mosque>,
    #[serde(default)]
    pub custom_events: Vec<CustomEvent>,
    #[serde(default)]
    pub journal: PrayerJournal,
}

impl Default for PersonalData {
    fn default() -> Self {
        Self {
            schema_version: PERSONAL_SCHEMA_VERSION,
            saved_locations: Vec::new(),
            travel_windows: Vec::new(),
            mosques: Vec::new(),
            custom_events: Vec::new(),
            journal: PrayerJournal::default(),
        }
    }
}

impl PersonalData {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != PERSONAL_SCHEMA_VERSION {
            return Err(format!(
                "unsupported personal data schema version {}",
                self.schema_version
            ));
        }
        if self.saved_locations.len() > MAX_SAVED_LOCATIONS {
            return Err(format!(
                "at most {MAX_SAVED_LOCATIONS} saved locations are supported"
            ));
        }
        if self.travel_windows.len() > MAX_TRAVEL_WINDOWS {
            return Err(format!(
                "at most {MAX_TRAVEL_WINDOWS} travel windows are supported"
            ));
        }
        if self.mosques.len() > MAX_MOSQUES {
            return Err(format!("at most {MAX_MOSQUES} mosques are supported"));
        }
        if self.custom_events.len() > MAX_CUSTOM_EVENTS {
            return Err(format!(
                "at most {MAX_CUSTOM_EVENTS} custom events are supported"
            ));
        }
        if self.journal.entries.len() > MAX_JOURNAL_DAYS {
            return Err(format!(
                "journal is limited to {MAX_JOURNAL_DAYS} recorded days"
            ));
        }

        let mut ids = std::collections::BTreeSet::new();
        for location in &self.saved_locations {
            location.validate()?;
            if !ids.insert(location.id.as_str()) {
                return Err(format!("duplicate saved location id {:?}", location.id));
            }
        }
        let locations: BTreeMap<&str, &SavedLocation> = self
            .saved_locations
            .iter()
            .map(|location| (location.id.as_str(), location))
            .collect();

        let mut window_ids = std::collections::BTreeSet::new();
        for (index, window) in self.travel_windows.iter().enumerate() {
            window.validate()?;
            if !window_ids.insert(window.id.as_str()) {
                return Err(format!("duplicate travel window id {:?}", window.id));
            }
            if !locations.contains_key(window.location_id.as_str()) {
                return Err(format!(
                    "travel window {:?} refers to unknown location {:?}",
                    window.id, window.location_id
                ));
            }
            for earlier in &self.travel_windows[..index] {
                if window.overlaps(earlier) {
                    return Err(format!(
                        "travel windows {:?} and {:?} overlap",
                        earlier.id, window.id
                    ));
                }
            }
        }

        let mut mosque_ids = std::collections::BTreeSet::new();
        for mosque in &self.mosques {
            mosque.validate()?;
            if !mosque_ids.insert(mosque.id.as_str()) {
                return Err(format!("duplicate mosque id {:?}", mosque.id));
            }
        }

        let mut event_ids = std::collections::BTreeSet::new();
        for event in &self.custom_events {
            event.validate()?;
            if !event_ids.insert(event.id.as_str()) {
                return Err(format!("duplicate custom event id {:?}", event.id));
            }
        }

        for (date, day) in &self.journal.entries {
            for (&prayer, status) in day {
                if prayer == PrayerName::Sunrise {
                    return Err(format!("journal entry on {date} records Sunrise"));
                }
                if day.get(&prayer) != Some(status) {
                    return Err(format!("inconsistent journal entry on {date}"));
                }
            }
        }
        Ok(())
    }

    pub fn location(&self, id: &str) -> Option<&SavedLocation> {
        self.saved_locations
            .iter()
            .find(|location| location.id == id)
    }

    pub fn location_mut(&mut self, id: &str) -> Option<&mut SavedLocation> {
        self.saved_locations
            .iter_mut()
            .find(|location| location.id == id)
    }

    pub fn add_location(&mut self, location: SavedLocation) -> Result<(), String> {
        location.validate()?;
        if self.saved_locations.len() >= MAX_SAVED_LOCATIONS {
            return Err(format!(
                "at most {MAX_SAVED_LOCATIONS} saved locations are supported"
            ));
        }
        if self
            .saved_locations
            .iter()
            .any(|existing| existing.id == location.id)
        {
            return Err(format!(
                "a saved location with id {:?} already exists",
                location.id
            ));
        }
        self.saved_locations.push(location);
        Ok(())
    }

    /// Removes a saved location unless a travel window still refers to it.
    pub fn remove_location(&mut self, id: &str) -> Result<SavedLocation, String> {
        if let Some(window) = self
            .travel_windows
            .iter()
            .find(|window| window.location_id == id)
        {
            return Err(format!(
                "location {id:?} is used by travel window {:?}; remove that window first",
                window.id
            ));
        }
        let index = self
            .saved_locations
            .iter()
            .position(|location| location.id == id)
            .ok_or_else(|| format!("no saved location with id {id:?}"))?;
        Ok(self.saved_locations.remove(index))
    }

    pub fn add_travel_window(&mut self, window: TravelWindow) -> Result<(), String> {
        window.validate()?;
        if self.travel_windows.len() >= MAX_TRAVEL_WINDOWS {
            return Err(format!(
                "at most {MAX_TRAVEL_WINDOWS} travel windows are supported"
            ));
        }
        if self.location(&window.location_id).is_none() {
            return Err(format!(
                "travel window refers to unknown location {:?}",
                window.location_id
            ));
        }
        if let Some(existing) = self
            .travel_windows
            .iter()
            .find(|existing| existing.id == window.id)
        {
            return Err(format!(
                "a travel window with id {:?} already exists",
                existing.id
            ));
        }
        if let Some(existing) = self
            .travel_windows
            .iter()
            .find(|existing| existing.overlaps(&window))
        {
            return Err(format!(
                "travel window overlaps existing window {:?} ({} to {})",
                existing.id,
                existing.starts_utc.to_rfc3339(),
                existing.ends_utc.to_rfc3339()
            ));
        }
        self.travel_windows.push(window);
        self.travel_windows
            .sort_by(|a, b| (a.starts_utc, &a.id).cmp(&(b.starts_utc, &b.id)));
        Ok(())
    }

    pub fn remove_travel_window(&mut self, id: &str) -> Result<TravelWindow, String> {
        let index = self
            .travel_windows
            .iter()
            .position(|window| window.id == id)
            .ok_or_else(|| format!("no travel window with id {id:?}"))?;
        Ok(self.travel_windows.remove(index))
    }

    /// The travel window active at `now`, if any. Because overlaps are rejected, at most one can
    /// match.
    pub fn active_travel_window(&self, now: DateTime<Utc>) -> Option<&TravelWindow> {
        self.travel_windows
            .iter()
            .find(|window| window.active_at(now))
    }

    /// The saved location active at `now` through travel mode.
    pub fn active_travel_location(&self, now: DateTime<Utc>) -> Option<&SavedLocation> {
        let window = self.active_travel_window(now)?;
        self.location(&window.location_id)
    }

    /// Applies travel mode to a copy of `base` when a window is active. Returns `Ok(None)` when
    /// no window is active, so the caller keeps using the base settings.
    pub fn apply_active_travel(
        &self,
        base: &AppSettings,
        now: DateTime<Utc>,
    ) -> Result<Option<AppSettings>, String> {
        let Some(window) = self.active_travel_window(now) else {
            return Ok(None);
        };
        let location = self.location(&window.location_id).ok_or_else(|| {
            format!(
                "active travel window {:?} refers to unknown location {:?}",
                window.id, window.location_id
            )
        })?;
        Ok(Some(location.apply_to(base)))
    }

    pub fn add_mosque(&mut self, mosque: Mosque) -> Result<(), String> {
        mosque.validate()?;
        if self.mosques.len() >= MAX_MOSQUES {
            return Err(format!("at most {MAX_MOSQUES} mosques are supported"));
        }
        if self.mosques.iter().any(|existing| existing.id == mosque.id) {
            return Err(format!("a mosque with id {:?} already exists", mosque.id));
        }
        self.mosques.push(mosque);
        Ok(())
    }

    pub fn remove_mosque(&mut self, id: &str) -> Result<Mosque, String> {
        let index = self
            .mosques
            .iter()
            .position(|mosque| mosque.id == id)
            .ok_or_else(|| format!("no mosque with id {id:?}"))?;
        Ok(self.mosques.remove(index))
    }

    /// Mosques sorted by distance from a coordinate, then name and id. Coordinates that are not
    /// finite produce an empty list instead of a misleading order.
    pub fn nearest_mosques(
        &self,
        latitude: f64,
        longitude: f64,
        limit: usize,
    ) -> Vec<(f64, &Mosque)> {
        if !latitude.is_finite() || !longitude.is_finite() || limit == 0 {
            return Vec::new();
        }
        let mut ranked: Vec<(f64, &Mosque)> = self
            .mosques
            .iter()
            .map(|mosque| (mosque.distance_km(latitude, longitude), mosque))
            .collect();
        ranked.sort_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.1.name.cmp(&b.1.name))
                .then_with(|| a.1.id.cmp(&b.1.id))
        });
        ranked.truncate(limit);
        ranked
    }

    pub fn add_event(&mut self, event: CustomEvent) -> Result<(), String> {
        event.validate()?;
        if self.custom_events.len() >= MAX_CUSTOM_EVENTS {
            return Err(format!(
                "at most {MAX_CUSTOM_EVENTS} custom events are supported"
            ));
        }
        if self
            .custom_events
            .iter()
            .any(|existing| existing.id == event.id)
        {
            return Err(format!("an event with id {:?} already exists", event.id));
        }
        self.custom_events.push(event);
        Ok(())
    }

    pub fn remove_event(&mut self, id: &str) -> Result<CustomEvent, String> {
        let index = self
            .custom_events
            .iter()
            .position(|event| event.id == id)
            .ok_or_else(|| format!("no custom event with id {id:?}"))?;
        Ok(self.custom_events.remove(index))
    }

    /// Future or current events sorted by time, then title and id.
    pub fn upcoming_events(&self, now: DateTime<Utc>, limit: usize) -> Vec<&CustomEvent> {
        let mut upcoming: Vec<&CustomEvent> = self
            .custom_events
            .iter()
            .filter(|event| event.at_utc >= now)
            .collect();
        upcoming.sort_by(|a, b| (a.at_utc, a.id.as_str()).cmp(&(b.at_utc, b.id.as_str())));
        upcoming.truncate(limit);
        upcoming
    }

    pub fn next_event(&self, now: DateTime<Utc>) -> Option<&CustomEvent> {
        self.upcoming_events(now, 1).into_iter().next()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        save_json_atomic(path, self)
    }

    /// Loads personal data. A corrupt primary is repaired from `.bak` when possible; a primary
    /// that parses but fails validation is rejected as `Invalid` instead of being silently used.
    pub fn load(path: &Path) -> LoadState<Self> {
        match load_json_with_recovery::<Self>(path) {
            LoadState::Loaded(data) => match data.validate() {
                Ok(()) => LoadState::Loaded(data),
                Err(message) => LoadState::Invalid(message),
            },
            LoadState::Recovered(data) => match data.validate() {
                Ok(()) => LoadState::Recovered(data),
                Err(message) => LoadState::Invalid(message),
            },
            other => other,
        }
    }
}

impl fmt::Display for EducationTopic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.title, self.summary)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use chrono::TimeZone;
    use prayer_engine::CalculationMethod;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering as AtomicOrdering};

    use crate::seasonal::SeasonalRuleSet;

    static NEXT_DIR: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "slahtime-personal-test-{}-{}",
                std::process::id(),
                NEXT_DIR.fetch_add(1, AtomicOrdering::SeqCst)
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

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .unwrap()
            .with_timezone(&Utc)
    }

    fn london_settings() -> AppSettings {
        let mut s = AppSettings::default();
        s.City = "London".into();
        s.Country = "United Kingdom".into();
        s.Latitude = Some(51.5074);
        s.Longitude = Some(-0.1278);
        s.Timezone = "Europe/London".into();
        s.Method = CalculationMethod::MuslimWorldLeague;
        s
    }

    fn london() -> SavedLocation {
        SavedLocation::from_settings(&london_settings(), "london").unwrap()
    }

    fn makkah() -> SavedLocation {
        SavedLocation {
            id: "makkah".into(),
            label: "Makkah".into(),
            city: "Makkah".into(),
            country: "Saudi Arabia".into(),
            latitude: 21.4225,
            longitude: 39.8262,
            timezone: "Asia/Riyadh".into(),
        }
    }

    #[test]
    fn saved_locations_validate_and_apply_without_touching_other_settings() {
        let base = london_settings();
        let loc = london();
        assert_eq!(loc.label, "London");
        assert_eq!(loc.display_name(), "London, United Kingdom");
        assert!(loc.distance_km(51.5074, -0.1278).abs() < 1e-6);
        assert!((loc.distance_km(48.8566, 2.3522) - 343.0).abs() < 5.0);

        let makkah = makkah();
        let applied = makkah.apply_to(&base);
        assert_eq!(applied.City, "Makkah");
        assert_eq!(applied.Country, "Saudi Arabia");
        assert_eq!(applied.Timezone, "Asia/Riyadh");
        assert_eq!(applied.Method, base.Method);
        assert_eq!(applied.Adjustments, base.Adjustments);
        assert_eq!(base.City, "London"); // base is not mutated

        let mut bad = makkah.clone();
        bad.latitude = 95.0;
        assert!(bad.validate().is_err());
        bad.latitude = f64::NAN;
        assert!(bad.validate().is_err());
        bad = makkah.clone();
        bad.timezone = "Bad/Zone".into();
        assert!(bad.validate().is_err());
        bad = makkah.clone();
        bad.label = "  ".into();
        assert!(bad.validate().is_err());
        bad = makkah.clone();
        bad.id = "has space".into();
        assert!(bad.validate().is_err());

        let mut incomplete = london_settings();
        incomplete.Latitude = None;
        assert!(SavedLocation::from_settings(&incomplete, "x").is_err());
    }

    #[test]
    fn location_collection_enforces_caps_and_references() {
        let mut data = PersonalData::default();
        data.add_location(london()).unwrap();
        data.add_location(makkah()).unwrap();
        assert!(data.add_location(makkah()).is_err());
        for i in 0..(MAX_SAVED_LOCATIONS - 2) {
            let mut extra = london();
            extra.id = format!("loc-{i}");
            data.add_location(extra).unwrap();
        }
        assert!(data.add_location(london()).is_err());

        let window = TravelWindow {
            id: "trip".into(),
            label: "Umrah".into(),
            location_id: "makkah".into(),
            starts_utc: utc("2026-12-20T00:00:00Z"),
            ends_utc: utc("2026-12-25T00:00:00Z"),
        };
        let mut refer = PersonalData::default();
        refer.add_location(makkah()).unwrap();
        refer.add_travel_window(window).unwrap();
        assert!(refer.remove_location("makkah").is_err());
        assert!(refer.remove_location("missing").is_err());
        assert!(refer.remove_travel_window("trip").is_ok());
        assert!(refer.remove_location("makkah").is_ok());
        assert!(refer.remove_mosque("none").is_err());
        assert!(refer.remove_event("none").is_err());
    }

    #[test]
    fn travel_windows_are_half_open_non_overlapping_and_dst_safe() {
        assert!(
            TravelWindow::from_local_dates(
                "bad",
                "Bad",
                &london(),
                NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(),
                NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
            )
            .is_err()
        );
        // A local midnight that falls in a DST gap is rejected.
        let mut gap_zone = london();
        gap_zone.id = "gap".into();
        gap_zone.timezone = "America/Sao_Paulo".into();
        // Brazil no longer observes DST; use a zone with a midnight transition (Cuba).
        gap_zone.timezone = "America/Havana".into();
        assert!(
            TravelWindow::from_local_dates(
                "gap",
                "Gap",
                &gap_zone,
                NaiveDate::from_ymd_opt(2026, 3, 8).unwrap(),
                NaiveDate::from_ymd_opt(2026, 3, 10).unwrap(),
            )
            .is_err()
        );

        let mut data = PersonalData::default();
        data.add_location(london()).unwrap();
        data.add_location(makkah()).unwrap();
        let first = TravelWindow::from_local_dates(
            "trip-1",
            "Makkah",
            &makkah(),
            NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
            NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(),
        )
        .unwrap();
        assert_eq!(first.starts_utc, utc("2026-12-19T21:00:00Z")); // UTC+3
        assert_eq!(first.ends_utc, utc("2026-12-24T21:00:00Z"));
        data.add_travel_window(first.clone()).unwrap();
        assert!(data.add_travel_window(first.clone()).is_err());

        let overlap = TravelWindow {
            id: "trip-2".into(),
            label: "Overlap".into(),
            location_id: "london".into(),
            starts_utc: utc("2026-12-24T20:00:00Z"),
            ends_utc: utc("2026-12-26T00:00:00Z"),
        };
        assert!(data.add_travel_window(overlap).is_err());
        let adjacent = TravelWindow {
            id: "trip-3".into(),
            label: "Adjacent".into(),
            location_id: "london".into(),
            starts_utc: utc("2026-12-24T21:00:00Z"),
            ends_utc: utc("2026-12-26T00:00:00Z"),
        };
        data.add_travel_window(adjacent).unwrap();
        assert_eq!(data.travel_windows.len(), 2);
        assert!(
            data.add_travel_window(TravelWindow {
                id: "unknown".into(),
                label: "Unknown".into(),
                location_id: "nowhere".into(),
                starts_utc: utc("2027-01-01T00:00:00Z"),
                ends_utc: utc("2027-01-02T00:00:00Z"),
            })
            .is_err()
        );
        assert!(
            data.add_travel_window(TravelWindow {
                id: "empty".into(),
                label: "Empty".into(),
                location_id: "london".into(),
                starts_utc: utc("2027-01-01T00:00:00Z"),
                ends_utc: utc("2027-01-01T00:00:00Z"),
            })
            .is_err()
        );

        let just_before = utc("2026-12-19T20:59:59Z");
        assert!(data.active_travel_window(just_before).is_none());
        assert!(
            data.apply_active_travel(&london_settings(), just_before)
                .unwrap()
                .is_none()
        );
        let start = utc("2026-12-19T21:00:00Z");
        let window = data.active_travel_window(start).unwrap();
        assert_eq!(window.id, "trip-1");
        assert_eq!(data.active_travel_location(start).unwrap().id, "makkah");
        let effective = data
            .apply_active_travel(&london_settings(), start)
            .unwrap()
            .unwrap();
        assert_eq!(effective.City, "Makkah");
        assert_eq!(effective.Timezone, "Asia/Riyadh");
        // End is exclusive: the adjacent window takes over.
        let end = utc("2026-12-24T21:00:00Z");
        assert_eq!(data.active_travel_window(end).unwrap().id, "trip-3");
        let after = utc("2026-12-26T00:00:00Z");
        assert!(data.active_travel_window(after).is_none());
    }

    #[test]
    fn mosques_sort_by_distance_and_events_by_time() {
        let mut data = PersonalData::default();
        data.add_mosque(Mosque {
            id: "m1".into(),
            name: "Central Mosque".into(),
            city: "London".into(),
            country: "United Kingdom".into(),
            latitude: 51.52,
            longitude: -0.16,
            timezone: "Europe/London".into(),
            notes: String::new(),
            timetable_import_id: Some("imp-1".into()),
        })
        .unwrap();
        data.add_mosque(Mosque {
            id: "m2".into(),
            name: "Paris Mosque".into(),
            city: "Paris".into(),
            country: "France".into(),
            latitude: 48.84,
            longitude: 2.35,
            timezone: "Europe/Paris".into(),
            notes: String::new(),
            timetable_import_id: None,
        })
        .unwrap();
        assert!(data.add_mosque(data.mosques[0].clone()).is_err());
        let mut bad = data.mosques[0].clone();
        bad.id = "bad".into();
        bad.name = " ".into();
        assert!(data.add_mosque(bad).is_err());

        let nearest = data.nearest_mosques(51.5074, -0.1278, 10);
        assert_eq!(nearest.len(), 2);
        assert_eq!(nearest[0].1.id, "m1");
        assert!(nearest[0].0 < nearest[1].0);
        assert_eq!(data.nearest_mosques(51.5, -0.1, 1).len(), 1);
        assert!(data.nearest_mosques(51.5, -0.1, 0).is_empty());
        assert!(data.nearest_mosques(f64::NAN, 0.0, 5).is_empty());

        let now = utc("2026-12-19T12:00:00Z");
        let timezone = "Europe/London";
        let make = |id: &str, title: &str, local: NaiveDateTime| {
            CustomEvent::from_local(id, title, "", timezone, local, now).unwrap()
        };
        let later = make(
            "e2",
            "Later",
            NaiveDate::from_ymd_opt(2026, 12, 20)
                .unwrap()
                .and_hms_opt(9, 0, 0)
                .unwrap(),
        );
        let past = make(
            "e0",
            "Past",
            NaiveDate::from_ymd_opt(2026, 12, 18)
                .unwrap()
                .and_hms_opt(9, 0, 0)
                .unwrap(),
        );
        let same = make(
            "e1",
            "Same",
            NaiveDate::from_ymd_opt(2026, 12, 20)
                .unwrap()
                .and_hms_opt(9, 0, 0)
                .unwrap(),
        );
        data.add_event(later).unwrap();
        data.add_event(past).unwrap();
        data.add_event(same).unwrap();
        assert!(data.add_event(data.custom_events[0].clone()).is_err());
        let upcoming: Vec<&str> = data
            .upcoming_events(now, 10)
            .into_iter()
            .map(|e| e.id.as_str())
            .collect();
        assert_eq!(upcoming, vec!["e1", "e2"]);
        assert_eq!(data.next_event(now).unwrap().id, "e1");
        assert!(
            data.upcoming_events(utc("2027-01-01T00:00:00Z"), 10)
                .is_empty()
        );
        assert!(data.next_event(utc("2027-01-01T00:00:00Z")).is_none());

        // DST gap local time is rejected rather than silently moved.
        let gap = NaiveDate::from_ymd_opt(2026, 3, 29)
            .unwrap()
            .and_hms_opt(1, 30, 0)
            .unwrap();
        assert!(CustomEvent::from_local("gap", "Gap", "", "Europe/London", gap, now).is_err());
    }

    #[test]
    fn journal_tracks_qada_balance_and_rejects_sunrise_and_overflow() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let mut journal = PrayerJournal::default();
        journal
            .record(date, PrayerName::Fajr, PrayerStatus::OnTime)
            .unwrap();
        journal
            .record(date, PrayerName::Dhuhr, PrayerStatus::OnTime)
            .unwrap();
        journal
            .record(date, PrayerName::Asr, PrayerStatus::Missed)
            .unwrap();
        journal
            .record(date, PrayerName::Maghrib, PrayerStatus::Missed)
            .unwrap();
        journal
            .record(date, PrayerName::Isha, PrayerStatus::Excused)
            .unwrap();
        assert!(
            journal
                .record(date, PrayerName::Sunrise, PrayerStatus::OnTime)
                .is_err()
        );

        let due = journal.qada_due();
        assert_eq!(due.get(&PrayerName::Asr), Some(&1));
        assert_eq!(due.get(&PrayerName::Maghrib), Some(&1));
        assert_eq!(journal.qada_due_for(PrayerName::Fajr), 0);
        assert_eq!(journal.total_qada_due(), 2);
        let counts = journal.status_counts();
        assert_eq!(counts.get("missed"), Some(&2));
        assert_eq!(counts.get("on_time"), Some(&2));
        assert_eq!(counts.get("excused"), Some(&1));

        // Completing qada only works for a recorded missed prayer.
        journal.complete_qada(date, PrayerName::Asr).unwrap();
        assert_eq!(journal.qada_due_for(PrayerName::Asr), 0);
        assert_eq!(journal.total_qada_due(), 1);
        assert!(journal.complete_qada(date, PrayerName::Asr).is_err());
        assert!(journal.complete_qada(date, PrayerName::Sunrise).is_err());
        assert!(journal.complete_qada(date, PrayerName::Isha).is_err());
        assert!(
            journal
                .complete_qada(
                    NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
                    PrayerName::Fajr
                )
                .is_err()
        );

        let mut capped = PrayerJournal::default();
        let mut day = NaiveDate::from_ymd_opt(2000, 1, 1).unwrap();
        for _ in 0..MAX_JOURNAL_DAYS {
            capped
                .record(day, PrayerName::Fajr, PrayerStatus::OnTime)
                .unwrap();
            day = day.succ_opt().unwrap();
        }
        assert!(
            capped
                .record(day, PrayerName::Fajr, PrayerStatus::OnTime)
                .is_err()
        );
        // Existing days can still be edited at the cap.
        capped
            .record(
                NaiveDate::from_ymd_opt(2000, 1, 1).unwrap(),
                PrayerName::Fajr,
                PrayerStatus::Missed,
            )
            .unwrap();
    }

    #[test]
    fn ramadan_helpers_match_tabular_hijri_ranges() {
        // 1 Ramadan 1447 falls on 2026-02-18 in the tabular calendar used by the app.
        let range = ramadan_range_for_hijri_year(1447).unwrap();
        assert_eq!(
            range.first_day,
            NaiveDate::from_ymd_opt(2026, 2, 18).unwrap()
        );
        assert_eq!(
            range.last_day,
            NaiveDate::from_ymd_opt(2026, 3, 19).unwrap()
        );
        assert!(range.estimated);
        assert_eq!(range.length_days(), 30);
        assert!(range.contains(range.first_day));
        assert!(range.contains(range.last_day));
        assert!(!range.contains(NaiveDate::from_ymd_opt(2026, 3, 20).unwrap()));
        assert_eq!(range.day_of(range.first_day), Some(1));
        assert_eq!(range.day_of(range.last_day), Some(30));
        assert_eq!(range.day_of(range.last_day.succ_opt().unwrap()), None);

        let inside = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
        assert_eq!(ramadan_range_containing(inside), Some(range));
        assert_eq!(
            ramadan_range_containing(NaiveDate::from_ymd_opt(2026, 6, 1).unwrap()),
            None
        );
        // Next Ramadan from mid-year is 1448.
        let next = next_ramadan(NaiveDate::from_ymd_opt(2026, 6, 1).unwrap()).unwrap();
        assert_eq!(next.hijri_year, 1448);
        assert!(next.first_day > inside);
        assert_eq!(next_ramadan(inside), Some(range));

        // A schedule supplies Fajr and Maghrib only when available.
        let mut settings = london_settings();
        settings.Latitude = Some(21.4225);
        settings.Longitude = Some(39.8262);
        settings.Timezone = "Asia/Riyadh".into();
        let model = crate::seasonal::schedule_for_date(
            &settings,
            inside,
            utc("2026-03-01T00:00:00Z"),
            crate::trust::Freshness::CalculatedOnDevice,
            &SeasonalRuleSet::default(),
        )
        .unwrap();
        let plan = ramadan_day_plan(&model, inside).unwrap();
        assert_eq!(plan.ramadan_day, range.day_of(inside).unwrap());
        assert!(plan.estimated);
        assert!(plan.fasting_duration_minutes() > 60 * 10);
        assert!(plan.fajr_utc < plan.maghrib_utc);
        assert_eq!(
            plan.fajr_local,
            model.get(PrayerName::Fajr).unwrap().effective_local
        );

        let outside = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let model_out = crate::seasonal::schedule_for_date(
            &settings,
            outside,
            utc("2026-06-01T00:00:00Z"),
            crate::trust::Freshness::CalculatedOnDevice,
            &SeasonalRuleSet::default(),
        )
        .unwrap();
        assert!(ramadan_day_plan(&model_out, outside).is_none());

        let mut partial = model.clone();
        partial.times.remove(&PrayerName::Fajr);
        assert!(ramadan_day_plan(&partial, inside).is_none());
    }

    #[test]
    fn personal_data_roundtrips_validates_and_recovers_backup() {
        let mut data = PersonalData::default();
        data.add_location(london()).unwrap();
        data.add_location(makkah()).unwrap();
        data.add_travel_window(
            TravelWindow::from_local_dates(
                "trip",
                "Makkah",
                &makkah(),
                NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
                NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        data.journal
            .record(
                NaiveDate::from_ymd_opt(2026, 12, 19).unwrap(),
                PrayerName::Fajr,
                PrayerStatus::Missed,
            )
            .unwrap();
        data.validate().unwrap();

        let dir = TempDir::new();
        let path = dir.0.join("personal.json");
        data.save(&path).unwrap();
        match PersonalData::load(&path) {
            LoadState::Loaded(loaded) => assert_eq!(loaded, data),
            other => panic!("expected loaded personal data, got {other:?}"),
        }

        // Valid primary that fails validation is not accepted silently.
        let mut invalid = data.clone();
        invalid.travel_windows[0].location_id = "unknown".into();
        invalid.save(&path).unwrap();
        assert!(matches!(PersonalData::load(&path), LoadState::Invalid(_)));

        // When the primary is unreadable, the backup made by the previous save is recovered.
        let mut primary_ok = data.clone();
        primary_ok.schema_version = PERSONAL_SCHEMA_VERSION;
        let second_dir = TempDir::new();
        let p2 = second_dir.0.join("personal.json");
        data.save(&p2).unwrap(); // creates .bak if one existed; first write has no .bak
        // Save once more to create the .bak and then corrupt the primary.
        let mut updated = data.clone();
        updated.custom_events.push(CustomEvent {
            id: "event-1".into(),
            title: "Event".into(),
            notes: String::new(),
            at_utc: utc("2026-12-20T00:00:00Z"),
            created_at_utc: utc("2026-12-19T00:00:00Z"),
        });
        updated.save(&p2).unwrap();
        fs::write(&p2, b"{not json").unwrap();
        match PersonalData::load(&p2) {
            LoadState::Recovered(recovered) => {
                assert_eq!(recovered.saved_locations.len(), 2);
                assert_eq!(recovered.custom_events.len(), 0);
            }
            other => panic!("expected recovered personal data, got {other:?}"),
        }
        assert!(matches!(
            PersonalData::load(&second_dir.0.join("missing.json")),
            LoadState::Missing
        ));

        // Wrong schema is rejected.
        let mut wrong = data.clone();
        wrong.schema_version = 99;
        assert!(wrong.validate().is_err());
        assert!(wrong.save(&second_dir.0.join("wrong.json")).is_ok());
        assert!(matches!(
            PersonalData::load(&second_dir.0.join("wrong.json")),
            LoadState::Invalid(_)
        ));
    }

    #[test]
    fn validation_rejects_overlaps_duplicates_and_bad_entries() {
        let mut data = PersonalData::default();
        data.add_location(london()).unwrap();
        data.add_location(makkah()).unwrap();
        let first = TravelWindow::from_local_dates(
            "a",
            "A",
            &makkah(),
            NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
            NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(),
        )
        .unwrap();
        data.add_travel_window(first.clone()).unwrap();
        let mut manual = data.clone();
        let mut overlapping = first.clone();
        overlapping.id = "b".into();
        overlapping.starts_utc += chrono::Duration::hours(1);
        manual.travel_windows.push(overlapping);
        assert!(manual.validate().unwrap_err().contains("overlap"));

        let mut duplicate = data.clone();
        duplicate.saved_locations.push(london());
        assert!(
            duplicate
                .validate()
                .unwrap_err()
                .contains("duplicate saved location")
        );

        let mut bad_journal = data.clone();
        bad_journal
            .journal
            .entries
            .entry(NaiveDate::from_ymd_opt(2026, 12, 19).unwrap())
            .or_default()
            .insert(PrayerName::Sunrise, PrayerStatus::OnTime);
        assert!(bad_journal.validate().unwrap_err().contains("Sunrise"));

        let mut too_many = data.clone();
        for i in 0..=MAX_MOSQUES {
            too_many.mosques.push(Mosque {
                id: format!("m{i}"),
                name: "Mosque".into(),
                city: String::new(),
                country: String::new(),
                latitude: 0.0,
                longitude: 0.0,
                timezone: "UTC".into(),
                notes: String::new(),
                timetable_import_id: None,
            });
        }
        assert!(too_many.validate().unwrap_err().contains("at most"));
    }

    #[test]
    fn education_topics_are_complete_and_addressable() {
        assert!(EDUCATION_TOPICS.len() >= 6);
        let mut ids = std::collections::BTreeSet::new();
        for topic in EDUCATION_TOPICS {
            assert!(ids.insert(topic.id), "duplicate topic {}", topic.id);
            assert!(!topic.title.is_empty() && !topic.summary.is_empty() && !topic.body.is_empty());
            assert_eq!(education_topic(topic.id).unwrap().title, topic.title);
            assert!(topic.to_string().contains(topic.title));
        }
        assert!(education_topic("missing").is_none());
    }

    #[test]
    fn ambiguous_travel_local_time_uses_earlier_instant() {
        // 01:30 on 2026-10-25 in London occurs twice; midnight start is unique but 01:30 is not.
        let mut loc = london();
        loc.id = "overlap".into();
        let resolved = local_in_timezone(
            &loc.timezone,
            NaiveDate::from_ymd_opt(2026, 10, 25)
                .unwrap()
                .and_hms_opt(1, 30, 0)
                .unwrap(),
            "test",
        )
        .unwrap();
        assert_eq!(resolved, utc("2026-10-25T00:30:00Z"));
        assert!(
            local_in_timezone(
                "Bad/Zone",
                NaiveDate::from_ymd_opt(2026, 1, 1)
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap(),
                "test"
            )
            .is_err()
        );
        let _ = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
    }
}
