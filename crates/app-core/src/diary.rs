//! Private prayer diary: which obligatory prayers were prayed on each civil day.
//!
//! Everything stays on this device (a single `diary.json` under the data root, written through
//! [`crate::storage`] with its atomic write and backup recovery). The diary is never logged, never
//! included in diagnostics or ordinary exports, and never changes prayer calculations or
//! notification settings. A day is only ever "recorded" or "blank" - a blank day is never
//! labelled as missed, and the app never infers "on time" from when a box was ticked.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use prayer_engine::PrayerName;
use serde::{Deserialize, Serialize};

use crate::storage::{self, LoadState};

/// File name under the application data root.
pub const DIARY_FILE_NAME: &str = "diary.json";
pub const DIARY_SCHEMA_VERSION: i32 = 1;

fn date_key(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

fn parse_key(key: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(key, "%Y-%m-%d").ok()
}

/// One civil day's record: the five obligatory prayers plus provenance of the last edit.
#[allow(non_snake_case)]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiaryDay {
    #[serde(default)]
    pub Fajr: bool,
    #[serde(default)]
    pub Dhuhr: bool,
    #[serde(default)]
    pub Asr: bool,
    #[serde(default)]
    pub Maghrib: bool,
    #[serde(default)]
    pub Isha: bool,
    /// When the day was last edited (UTC).
    #[serde(default)]
    pub UpdatedAtUtc: Option<DateTime<Utc>>,
    /// Time zone active when the day was first recorded; entries never move between dates.
    #[serde(default)]
    pub Timezone: String,
}

impl DiaryDay {
    pub fn get(&self, prayer: PrayerName) -> bool {
        match prayer {
            PrayerName::Fajr => self.Fajr,
            PrayerName::Dhuhr => self.Dhuhr,
            PrayerName::Asr => self.Asr,
            PrayerName::Maghrib => self.Maghrib,
            PrayerName::Isha => self.Isha,
            PrayerName::Sunrise => false,
        }
    }

    pub fn set(&mut self, prayer: PrayerName, prayed: bool) {
        match prayer {
            PrayerName::Fajr => self.Fajr = prayed,
            PrayerName::Dhuhr => self.Dhuhr = prayed,
            PrayerName::Asr => self.Asr = prayed,
            PrayerName::Maghrib => self.Maghrib = prayed,
            PrayerName::Isha => self.Isha = prayed,
            PrayerName::Sunrise => {}
        }
    }

    /// Number of obligatory prayers recorded as prayed (0..=5).
    pub fn count(&self) -> usize {
        PrayerName::OBLIGATORY
            .into_iter()
            .filter(|prayer| self.get(*prayer))
            .count()
    }

    pub fn is_complete(&self) -> bool {
        self.count() == PrayerName::OBLIGATORY.len()
    }

    /// The obligatory prayers recorded as prayed, in scheduling order.
    pub fn prayed(&self) -> Vec<PrayerName> {
        PrayerName::OBLIGATORY
            .into_iter()
            .filter(|prayer| self.get(*prayer))
            .collect()
    }
}

/// The persisted diary document.
#[allow(non_snake_case)]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Diary {
    pub SchemaVersion: i32,
    /// First civil day the diary covered. Earlier days are ignored by the streaks (they were
    /// never "not prayed", they simply predate the diary).
    pub StartDate: NaiveDate,
    /// User preference: hide the streak counters.
    pub StreaksVisible: bool,
    /// Day records keyed by `YYYY-MM-DD`; a blank day is removed again.
    pub Entries: BTreeMap<String, DiaryDay>,
}

impl Diary {
    pub fn new(today: NaiveDate) -> Self {
        Self {
            SchemaVersion: DIARY_SCHEMA_VERSION,
            StartDate: today,
            StreaksVisible: true,
            Entries: BTreeMap::new(),
        }
    }

    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join(DIARY_FILE_NAME)
    }

    /// Loads the diary, falling back to a fresh one for a missing or damaged file (the damaged
    /// file is kept aside by the storage layer).
    pub fn load(path: &Path, today: NaiveDate) -> Self {
        match storage::load_json_with_recovery::<Diary>(path) {
            LoadState::Loaded(mut diary) | LoadState::Recovered(mut diary) => {
                diary.repair(today);
                diary
            }
            LoadState::Missing | LoadState::Invalid(_) => Self::new(today),
        }
    }

    /// Saves the diary atomically (with the previous file kept as `.bak`).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        storage::save_json_atomic(path, self)
    }

    /// Brings a loaded document into a consistent state: a start date in the future (clock
    /// moved back) is pulled to the earliest entry or today.
    fn repair(&mut self, today: NaiveDate) {
        self.SchemaVersion = DIARY_SCHEMA_VERSION;
        if self.StartDate > today {
            self.StartDate = today;
        }
        // Drop malformed keys so iteration stays chronological.
        self.Entries.retain(|key, _| parse_key(key).is_some());
    }

    pub fn day(&self, date: NaiveDate) -> Option<&DiaryDay> {
        self.Entries.get(&date_key(date))
    }

    pub fn count(&self, date: NaiveDate) -> usize {
        self.day(date).map(DiaryDay::count).unwrap_or(0)
    }

    pub fn prayed(&self, date: NaiveDate) -> Vec<PrayerName> {
        self.day(date).map(DiaryDay::prayed).unwrap_or_default()
    }

    pub fn is_complete(&self, date: NaiveDate) -> bool {
        self.day(date).is_some_and(DiaryDay::is_complete)
    }

    /// Sets one prayer of one day. Future days and Sunrise are rejected. `today` is the civil
    /// date of the active location; `timezone` is only stored the first time a day is recorded.
    pub fn set(
        &mut self,
        today: NaiveDate,
        date: NaiveDate,
        prayer: PrayerName,
        prayed: bool,
        timezone: &str,
    ) -> bool {
        if date > today || prayer == PrayerName::Sunrise {
            return false;
        }
        let day = self.Entries.entry(date_key(date)).or_default();
        if day.Timezone.is_empty() {
            day.Timezone = timezone.to_string();
        }
        day.set(prayer, prayed);
        day.UpdatedAtUtc = Some(Utc::now());
        if day.count() == 0 {
            // A blank day is "no entry", not "zero prayed": keep it gray in the grid.
            self.Entries.remove(&date_key(date));
        }
        true
    }

    /// (current, best) streaks in days. A day counts only when all five prayers are recorded.
    /// An incomplete today does not break the current streak while the day is still running.
    pub fn streaks(&self, today: NaiveDate) -> (u32, u32) {
        let mut current: u32 = 0;
        let mut cursor = if self.is_complete(today) {
            today
        } else {
            today - Duration::days(1)
        };
        while cursor >= self.StartDate && self.is_complete(cursor) {
            current += 1;
            cursor -= Duration::days(1);
        }

        let mut best: u32 = 0;
        let mut run: u32 = 0;
        let mut previous: Option<NaiveDate> = None;
        for (key, day) in &self.Entries {
            let Some(date) = parse_key(key) else {
                continue;
            };
            if date < self.StartDate || !day.is_complete() {
                run = 0;
                previous = None;
                continue;
            }
            run = if previous == Some(date - Duration::days(1)) {
                run + 1
            } else {
                1
            };
            best = best.max(run);
            previous = Some(date);
        }
        (current, best.max(current))
    }
}
