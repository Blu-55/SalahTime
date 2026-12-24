//! Per-prayer reminder matrix and durable, at-most-once alert delivery.
//!
//! Every planned alert has a deterministic id tied to the schedule fingerprint, prayer, stage and
//! offset. A small JSON ledger records each id once it has been delivered or skipped, so a restart
//! or wake from sleep can never replay old alerts or storm the user with catch-up notifications.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use prayer_engine::PrayerName;
use serde::{Deserialize, Serialize};

use crate::storage::{LoadState, load_json_with_recovery, save_json_atomic};
use crate::trust::ScheduleModel;
use settings::AppSettings;

pub const MAX_BEFORE_MINUTES: u16 = 180;
pub const MAX_AFTER_MINUTES: u16 = 120;
pub const MAX_OFFSETS_PER_STAGE: usize = 4;
pub const DEFAULT_GRACE_SECONDS: i64 = 90;
pub const MAX_FIRES_PER_PASS: usize = 1;
pub const LEDGER_SCHEMA_VERSION: u32 = 1;
pub const MAX_LEDGER_ENTRIES: usize = 2000;
pub const LEDGER_RETENTION_DAYS: i64 = 30;

/// Per-prayer alert configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrayerAlertConfig {
    /// Notify at the prayer time itself.
    pub at_time: bool,
    /// Reminder offsets in minutes before the prayer time (1..=180).
    #[serde(default)]
    pub before_minutes: Vec<u16>,
    /// Reminder offsets in minutes after the prayer time (1..=120).
    #[serde(default)]
    pub after_minutes: Vec<u16>,
}

impl Default for PrayerAlertConfig {
    fn default() -> Self {
        Self {
            at_time: true,
            before_minutes: Vec::new(),
            after_minutes: Vec::new(),
        }
    }
}

impl PrayerAlertConfig {
    fn normalize(&mut self) {
        self.before_minutes.retain(|&m| m > 0);
        self.after_minutes.retain(|&m| m > 0);
        self.before_minutes.sort_unstable();
        self.before_minutes.dedup();
        self.after_minutes.sort_unstable();
        self.after_minutes.dedup();
    }

    fn validate(&self, prayer: PrayerName) -> Vec<String> {
        let mut errors = Vec::new();
        let name = prayer.as_str();
        if self.before_minutes.len() > MAX_OFFSETS_PER_STAGE {
            errors.push(format!(
                "{name}: at most {MAX_OFFSETS_PER_STAGE} before-prayer reminders are allowed"
            ));
        }
        if self.after_minutes.len() > MAX_OFFSETS_PER_STAGE {
            errors.push(format!(
                "{name}: at most {MAX_OFFSETS_PER_STAGE} after-prayer reminders are allowed"
            ));
        }
        for &m in &self.before_minutes {
            if m == 0 || m > MAX_BEFORE_MINUTES {
                errors.push(format!(
                    "{name}: before-prayer reminder {m} min is outside 1..={MAX_BEFORE_MINUTES}"
                ));
            }
        }
        for &m in &self.after_minutes {
            if m == 0 || m > MAX_AFTER_MINUTES {
                errors.push(format!(
                    "{name}: after-prayer reminder {m} min is outside 1..={MAX_AFTER_MINUTES}"
                ));
            }
        }
        for pair in self.before_minutes.windows(2) {
            if pair[0] == pair[1] {
                errors.push(format!(
                    "{name}: duplicate before-prayer reminder {} min",
                    pair[0]
                ));
            }
        }
        for pair in self.after_minutes.windows(2) {
            if pair[0] == pair[1] {
                errors.push(format!(
                    "{name}: duplicate after-prayer reminder {} min",
                    pair[0]
                ));
            }
        }
        errors
    }
}

/// Complete per-prayer notification matrix. Sunrise never has alerts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderMatrix {
    pub notifications_enabled: bool,
    pub sound_enabled: bool,
    pub prayers: BTreeMap<PrayerName, PrayerAlertConfig>,
}

impl Default for ReminderMatrix {
    fn default() -> Self {
        Self {
            notifications_enabled: true,
            sound_enabled: true,
            prayers: PrayerName::OBLIGATORY
                .into_iter()
                .map(|p| (p, PrayerAlertConfig::default()))
                .collect(),
        }
    }
}

impl ReminderMatrix {
    /// Builds a matrix with one before offset and/or one after offset for every obligatory prayer.
    pub fn uniform(before_minutes: Option<u16>, after_minutes: Option<u16>) -> Self {
        let mut matrix = Self::default();
        for prayer in PrayerName::OBLIGATORY {
            let config = matrix.prayers.entry(prayer).or_default();
            config.before_minutes = before_minutes.into_iter().collect();
            config.after_minutes = after_minutes.into_iter().collect();
        }
        matrix
    }

    /// Translates the shipped single-offset settings into the per-prayer matrix.
    pub fn from_settings(settings: &AppSettings) -> Result<Self, String> {
        let mut matrix = Self {
            notifications_enabled: settings.NotificationsEnabled,
            sound_enabled: settings.SoundEnabled,
            prayers: BTreeMap::new(),
        };
        let before = settings
            .PreNotificationEnabled
            .then_some(settings.ReminderMinutes)
            .filter(|m| *m > 0)
            .and_then(|m| u16::try_from(m).ok());
        let after = settings
            .AfterNotificationEnabled
            .then_some(settings.AfterNotificationMinutes)
            .filter(|m| *m > 0)
            .and_then(|m| u16::try_from(m).ok());
        for prayer in PrayerName::OBLIGATORY {
            matrix.prayers.insert(
                prayer,
                PrayerAlertConfig {
                    at_time: settings.AlertPrayers.get(prayer),
                    before_minutes: before.into_iter().collect(),
                    after_minutes: after.into_iter().collect(),
                },
            );
        }
        let errors = matrix.validate();
        if errors.is_empty() {
            Ok(matrix)
        } else {
            Err(errors.join("; "))
        }
    }

    pub fn config(&self, prayer: PrayerName) -> Option<&PrayerAlertConfig> {
        self.prayers.get(&prayer)
    }

    pub fn set_config(
        &mut self,
        prayer: PrayerName,
        mut config: PrayerAlertConfig,
    ) -> Result<(), String> {
        if prayer == PrayerName::Sunrise {
            return Err("Sunrise has no reminders".into());
        }
        config.normalize();
        let errors = config.validate(prayer);
        if errors.is_empty() {
            self.prayers.insert(prayer, config);
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    /// All configuration errors; empty when the matrix can be used.
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();
        for &prayer in &PrayerName::ALL {
            if prayer == PrayerName::Sunrise && self.prayers.contains_key(&prayer) {
                errors.push("Sunrise must not have reminder configuration".into());
            }
        }
        for prayer in PrayerName::OBLIGATORY {
            match self.prayers.get(&prayer) {
                Some(config) => errors.extend(config.validate(prayer)),
                None => errors.push(format!(
                    "{}: reminder configuration is missing",
                    prayer.as_str()
                )),
            }
        }
        errors
    }

    pub fn is_valid(&self) -> bool {
        self.validate().is_empty()
    }
}

/// Stage of an alert relative to its prayer time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertStage {
    Before,
    AtTime,
    After,
}

impl AlertStage {
    pub const fn as_str(self) -> &'static str {
        match self {
            AlertStage::Before => "before",
            AlertStage::AtTime => "at_time",
            AlertStage::After => "after",
        }
    }
}

/// A concrete alert with a stable id and both UTC instants.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedAlert {
    pub id: String,
    pub prayer: PrayerName,
    pub stage: AlertStage,
    pub offset_minutes: u16,
    pub schedule_fingerprint: String,
    pub prayer_utc: DateTime<Utc>,
    pub due_utc: DateTime<Utc>,
    pub title: String,
    pub body: String,
}

/// Deterministic id for one alert of one schedule.
pub fn alert_id(
    schedule_fingerprint: &str,
    prayer: PrayerName,
    stage: AlertStage,
    offset_minutes: u16,
) -> String {
    format!(
        "{schedule_fingerprint}:{}:{}:{offset_minutes}",
        prayer.as_str().to_ascii_lowercase(),
        stage.as_str()
    )
}

/// Plans every alert for one schedule, sorted by due time then id. Sunrise and prayers missing
/// from the schedule (for example a partial import) produce no alerts. Returns an error string
/// when the matrix is invalid.
pub fn plan_alerts(
    model: &ScheduleModel,
    matrix: &ReminderMatrix,
) -> Result<Vec<PlannedAlert>, String> {
    let errors = matrix.validate();
    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    if !matrix.notifications_enabled {
        return Ok(Vec::new());
    }
    let mut alerts = Vec::new();
    let fingerprint = &model.receipt.schedule_fingerprint;
    for prayer in PrayerName::OBLIGATORY {
        let Some(time) = model.get(prayer) else {
            continue;
        };
        let Some(config) = matrix.prayers.get(&prayer) else {
            continue;
        };
        let display = prayer.as_str();
        let time_text = time.effective_local.format("%H:%M").to_string();
        if config.at_time {
            alerts.push(PlannedAlert {
                id: alert_id(fingerprint, prayer, AlertStage::AtTime, 0),
                prayer,
                stage: AlertStage::AtTime,
                offset_minutes: 0,
                schedule_fingerprint: fingerprint.clone(),
                prayer_utc: time.effective_utc,
                due_utc: time.effective_utc,
                title: format!("{display} {time_text}"),
                body: format!("It is time for {display}."),
            });
        }
        for &offset in &config.before_minutes {
            let due = time.effective_utc - Duration::minutes(i64::from(offset));
            alerts.push(PlannedAlert {
                id: alert_id(fingerprint, prayer, AlertStage::Before, offset),
                prayer,
                stage: AlertStage::Before,
                offset_minutes: offset,
                schedule_fingerprint: fingerprint.clone(),
                prayer_utc: time.effective_utc,
                due_utc: due,
                title: format!("{display} in {offset} min"),
                body: format!("{display} is at {time_text} ({offset} minutes from now)."),
            });
        }
        for &offset in &config.after_minutes {
            let due = time.effective_utc + Duration::minutes(i64::from(offset));
            alerts.push(PlannedAlert {
                id: alert_id(fingerprint, prayer, AlertStage::After, offset),
                prayer,
                stage: AlertStage::After,
                offset_minutes: offset,
                schedule_fingerprint: fingerprint.clone(),
                prayer_utc: time.effective_utc,
                due_utc: due,
                title: format!("{display} +{offset} min"),
                body: format!("{offset} minutes have passed since {display} ({time_text})."),
            });
        }
    }
    alerts.sort_by(|a, b| (a.due_utc, &a.id).cmp(&(b.due_utc, &b.id)));
    alerts.dedup_by(|a, b| a.id == b.id);
    Ok(alerts)
}

/// Final outcome recorded in the ledger for an alert id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertOutcome {
    Delivered,
    SkippedTooLate,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerEntry {
    pub id: String,
    pub prayer: PrayerName,
    pub stage: AlertStage,
    pub due_utc: DateTime<Utc>,
    pub outcome: AlertOutcome,
    pub recorded_at_utc: DateTime<Utc>,
}

/// Persistent record of handled alerts, bounded in size.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertLedger {
    pub schema_version: u32,
    #[serde(default)]
    pub entries: BTreeMap<String, LedgerEntry>,
}

impl Default for AlertLedger {
    fn default() -> Self {
        Self {
            schema_version: LEDGER_SCHEMA_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

impl AlertLedger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    pub fn outcome(&self, id: &str) -> Option<AlertOutcome> {
        self.entries.get(id).map(|e| e.outcome)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn record(&mut self, alert: &PlannedAlert, outcome: AlertOutcome, now: DateTime<Utc>) {
        self.entries.insert(
            alert.id.clone(),
            LedgerEntry {
                id: alert.id.clone(),
                prayer: alert.prayer,
                stage: alert.stage,
                due_utc: alert.due_utc,
                outcome,
                recorded_at_utc: now,
            },
        );
        self.prune(now);
    }

    /// Removes entries recorded before the retention window and enforces the size bound by
    /// dropping the oldest recorded entries first.
    pub fn prune(&mut self, now: DateTime<Utc>) {
        let cutoff = now - Duration::days(LEDGER_RETENTION_DAYS);
        self.entries
            .retain(|_, entry| entry.recorded_at_utc >= cutoff);
        if self.entries.len() > MAX_LEDGER_ENTRIES {
            let mut ordered: Vec<(DateTime<Utc>, String)> = self
                .entries
                .iter()
                .map(|(id, e)| (e.recorded_at_utc, id.clone()))
                .collect();
            ordered.sort();
            let remove = self.entries.len() - MAX_LEDGER_ENTRIES;
            for (_, id) in ordered.into_iter().take(remove) {
                self.entries.remove(&id);
            }
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        save_json_atomic(path, self)
    }

    pub fn load(path: &Path) -> LoadState<Self> {
        match load_json_with_recovery::<Self>(path) {
            LoadState::Loaded(mut ledger) if ledger.schema_version == LEDGER_SCHEMA_VERSION => {
                ledger.prune(Utc::now());
                LoadState::Loaded(ledger)
            }
            LoadState::Recovered(mut ledger) if ledger.schema_version == LEDGER_SCHEMA_VERSION => {
                ledger.prune(Utc::now());
                LoadState::Recovered(ledger)
            }
            LoadState::Loaded(_) | LoadState::Recovered(_) => {
                LoadState::Invalid("unsupported alert ledger schema version".into())
            }
            other => other,
        }
    }
}

/// Decision for one planned alert during a scheduler pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FireDecision {
    /// The alert is due within the grace window and has been claimed in the ledger. Show it.
    Fire {
        alert: PlannedAlert,
        late_seconds: i64,
    },
    /// The alert is overdue beyond the grace window; it is recorded as skipped and never shown.
    SkipTooLate {
        alert: PlannedAlert,
        late_seconds: i64,
    },
    /// The id was already handled in an earlier pass or before a restart.
    AlreadyHandled {
        alert: PlannedAlert,
        outcome: AlertOutcome,
    },
    /// Due within grace, but held back because this pass already fired its single alert.
    Deferred {
        alert: PlannedAlert,
        late_seconds: i64,
    },
    /// Not due yet.
    NotDueYet {
        alert: PlannedAlert,
        seconds_until: i64,
    },
}

/// Processes planned alerts at `now` with at-most-once semantics and no catch-up storms:
/// - already handled ids are never repeated;
/// - overdue alerts beyond `grace_seconds` are recorded as `SkippedTooLate`;
/// - at most [`MAX_FIRES_PER_PASS`] alert fires per pass; further eligible alerts are `Deferred`
///   and remain unclaimed for the next pass.
///
/// Fired and skipped alerts are claimed in `ledger` immediately so a crash right after showing
/// an alert suppresses the duplicate rather than replaying it.
pub fn process_due(
    plan: &[PlannedAlert],
    now: DateTime<Utc>,
    grace_seconds: i64,
    ledger: &mut AlertLedger,
) -> Vec<FireDecision> {
    let grace = grace_seconds.max(0);
    let mut decisions = Vec::with_capacity(plan.len());
    let mut fired = 0usize;
    let mut ordered: Vec<&PlannedAlert> = plan.iter().collect();
    ordered.sort_by(|a, b| (a.due_utc, &a.id).cmp(&(b.due_utc, &b.id)));
    for alert in ordered {
        if let Some(outcome) = ledger.outcome(&alert.id) {
            decisions.push(FireDecision::AlreadyHandled {
                alert: alert.clone(),
                outcome,
            });
            continue;
        }
        if alert.due_utc > now {
            decisions.push(FireDecision::NotDueYet {
                alert: alert.clone(),
                seconds_until: (alert.due_utc - now).num_seconds(),
            });
            continue;
        }
        let late_seconds = (now - alert.due_utc).num_seconds().max(0);
        if late_seconds > grace {
            ledger.record(alert, AlertOutcome::SkippedTooLate, now);
            decisions.push(FireDecision::SkipTooLate {
                alert: alert.clone(),
                late_seconds,
            });
            continue;
        }
        if fired >= MAX_FIRES_PER_PASS {
            decisions.push(FireDecision::Deferred {
                alert: alert.clone(),
                late_seconds,
            });
            continue;
        }
        ledger.record(alert, AlertOutcome::Delivered, now);
        fired += 1;
        decisions.push(FireDecision::Fire {
            alert: alert.clone(),
            late_seconds,
        });
    }
    ledger.prune(now);
    decisions
}

/// True when the decision asks the caller to display an alert.
pub fn should_display(decision: &FireDecision) -> Option<&PlannedAlert> {
    match decision {
        FireDecision::Fire { alert, .. } => Some(alert),
        _ => None,
    }
}

/// Convenience that counts how many alerts in `plan` fall due strictly inside `[from, to]`.
pub fn count_due_between(plan: &[PlannedAlert], from: DateTime<Utc>, to: DateTime<Utc>) -> usize {
    plan.iter()
        .filter(|a| a.due_utc > from && a.due_utc <= to)
        .count()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use chrono::{NaiveDate, TimeZone};
    use prayer_engine::CalculationMethod;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    use crate::seasonal::SeasonalRuleSet;
    use crate::storage::cache_key;
    use crate::trust::Freshness;

    static NEXT_DIR: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "slahtime-reminders-test-{}-{}",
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

    fn settings() -> AppSettings {
        let mut s = AppSettings::default();
        s.City = "London".into();
        s.Country = "United Kingdom".into();
        s.Latitude = Some(51.5074);
        s.Longitude = Some(-0.1278);
        s.Timezone = "Europe/London".into();
        s.Method = CalculationMethod::MuslimWorldLeague;
        s
    }

    fn model() -> ScheduleModel {
        let s = settings();
        let rules = SeasonalRuleSet::default();
        let _ = cache_key(&s, &rules);
        crate::seasonal::schedule_for_date(
            &s,
            NaiveDate::from_ymd_opt(2026, 12, 19).unwrap(),
            Utc.with_ymd_and_hms(2026, 12, 19, 0, 0, 0).unwrap(),
            Freshness::CalculatedOnDevice,
            &rules,
        )
        .unwrap()
    }

    fn at(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn matrix_validation_rejects_duplicates_limits_and_sunrise() {
        let mut matrix = ReminderMatrix::uniform(Some(15), Some(10));
        assert!(matrix.is_valid(), "{:?}", matrix.validate());
        assert!(
            matrix
                .set_config(PrayerName::Sunrise, PrayerAlertConfig::default())
                .is_err()
        );

        let bad = PrayerAlertConfig {
            at_time: true,
            before_minutes: vec![0, 10, 10, 181, 30, 40],
            after_minutes: vec![5, 5, 121, 130],
        };
        // `set_config` normalizes (removing zeroes/duplicates) and then validates ranges/limits.
        let errors = matrix
            .set_config(PrayerName::Fajr, bad.clone())
            .unwrap_err();
        assert!(errors.contains("outside 1..=180"), "{errors}");
        assert!(errors.contains("outside 1..=120"), "{errors}");

        // Raw (un-normalized) configuration is rejected by `validate` for duplicates and count.
        let mut raw = ReminderMatrix::default();
        raw.prayers.insert(PrayerName::Fajr, bad.clone());
        let errors = raw.validate().join("; ");
        assert!(errors.contains("duplicate before-prayer"), "{errors}");
        assert!(errors.contains("duplicate after-prayer"), "{errors}");
        assert!(errors.contains("at most 4"), "{errors}");
        assert!(errors.contains("outside 1..=180"), "{errors}");
        assert!(errors.contains("outside 1..=120"), "{errors}");
        assert!(plan_alerts(&model(), &raw).is_err());

        matrix.prayers.remove(&PrayerName::Dhuhr);
        assert!(matrix.validate().iter().any(|e| e.contains("Dhuhr")));
        matrix
            .prayers
            .insert(PrayerName::Dhuhr, PrayerAlertConfig::default());
        matrix
            .prayers
            .insert(PrayerName::Sunrise, PrayerAlertConfig::default());
        assert!(matrix.validate().iter().any(|e| e.contains("Sunrise")));

        // Normalization sorts and removes zeroes before validation.
        let mut ok = ReminderMatrix::default();
        ok.set_config(
            PrayerName::Fajr,
            PrayerAlertConfig {
                at_time: false,
                before_minutes: vec![30, 0, 10, 30],
                after_minutes: vec![15],
            },
        )
        .unwrap();
        let cfg = ok.config(PrayerName::Fajr).unwrap();
        assert_eq!(cfg.before_minutes, vec![10, 30]);
        assert_eq!(cfg.after_minutes, vec![15]);
    }

    #[test]
    fn settings_translate_into_the_matrix() {
        let mut s = settings();
        s.NotificationsEnabled = true;
        s.PreNotificationEnabled = true;
        s.ReminderMinutes = 20;
        s.AlertPrayers = settings::app_settings::PrayerToggles::all(true);
        s.AfterNotificationEnabled = true;
        s.AfterNotificationMinutes = 5;
        let matrix = ReminderMatrix::from_settings(&s).unwrap();
        assert!(matrix.notifications_enabled);
        for prayer in PrayerName::OBLIGATORY {
            let cfg = matrix.config(prayer).unwrap();
            assert!(cfg.at_time);
            assert_eq!(cfg.before_minutes, vec![20]);
            assert_eq!(cfg.after_minutes, vec![5]);
        }
        s.PreNotificationEnabled = false;
        s.ReminderMinutes = 999;
        let matrix = ReminderMatrix::from_settings(&s).unwrap();
        assert!(
            matrix
                .config(PrayerName::Fajr)
                .unwrap()
                .before_minutes
                .is_empty()
        );
        s.PreNotificationEnabled = true;
        s.ReminderMinutes = -5;
        let matrix = ReminderMatrix::from_settings(&s).unwrap();
        assert!(
            matrix
                .config(PrayerName::Fajr)
                .unwrap()
                .before_minutes
                .is_empty()
        );
    }

    #[test]
    fn planning_is_deterministic_sorted_and_skips_missing_prayers() {
        let model = model();
        let matrix = ReminderMatrix::uniform(Some(15), Some(10));
        let plan = plan_alerts(&model, &matrix).unwrap();
        // 5 prayers * (at time + before + after)
        assert_eq!(plan.len(), 15);
        assert!(plan.windows(2).all(|w| w[0].due_utc <= w[1].due_utc));
        assert!(plan.iter().all(|a| a.prayer != PrayerName::Sunrise));

        let fajr = model.get(PrayerName::Fajr).unwrap();
        let before = plan
            .iter()
            .find(|a| a.prayer == PrayerName::Fajr && a.stage == AlertStage::Before)
            .unwrap();
        assert_eq!(before.due_utc, fajr.effective_utc - Duration::minutes(15));
        assert_eq!(before.prayer_utc, fajr.effective_utc);
        assert_eq!(
            before.id,
            alert_id(
                &model.receipt.schedule_fingerprint,
                PrayerName::Fajr,
                AlertStage::Before,
                15
            )
        );
        assert!(before.title.contains("Fajr in 15 min"));
        let after = plan
            .iter()
            .find(|a| a.prayer == PrayerName::Isha && a.stage == AlertStage::After)
            .unwrap();
        assert_eq!(
            after.due_utc,
            model.get(PrayerName::Isha).unwrap().effective_utc + Duration::minutes(10)
        );

        // Same input gives identical ids, and different offsets give different ids.
        let again = plan_alerts(&model, &matrix).unwrap();
        assert_eq!(plan, again);
        let mut ids: Vec<_> = plan.iter().map(|a| a.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 15);

        // Disabling notifications produces no alerts at all.
        let mut off = matrix.clone();
        off.notifications_enabled = false;
        assert!(plan_alerts(&model, &off).unwrap().is_empty());

        // A partial schedule only plans for the prayers it has.
        let mut partial = model.clone();
        partial.times.remove(&PrayerName::Dhuhr);
        let partial_plan = plan_alerts(&partial, &matrix).unwrap();
        assert_eq!(partial_plan.len(), 12);
        assert!(partial_plan.iter().all(|a| a.prayer != PrayerName::Dhuhr));
    }

    #[test]
    fn due_alert_fires_once_and_is_never_repeated() {
        let model = model();
        let matrix = ReminderMatrix::uniform(Some(10), None);
        let plan = plan_alerts(&model, &matrix).unwrap();
        let target = plan
            .iter()
            .find(|a| a.prayer == PrayerName::Fajr && a.stage == AlertStage::Before)
            .unwrap()
            .clone();
        let mut ledger = AlertLedger::new();
        // Before the due time: nothing fires.
        let early = process_due(
            &plan,
            target.due_utc - Duration::seconds(1),
            DEFAULT_GRACE_SECONDS,
            &mut ledger,
        );
        assert!(!early.iter().any(|d| matches!(d, FireDecision::Fire { .. })));
        assert!(
            process_due(
                &plan,
                target.due_utc - Duration::seconds(1),
                DEFAULT_GRACE_SECONDS,
                &mut ledger
            )
            .iter()
            .any(|d| matches!(d, FireDecision::NotDueYet { alert, .. } if alert.id == target.id))
        );

        // Exactly due: fires with zero lateness and is claimed.
        let due = process_due(&plan, target.due_utc, DEFAULT_GRACE_SECONDS, &mut ledger);
        let fired: Vec<_> = due.iter().filter_map(should_display).collect();
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].id, target.id);
        assert!(!target.id.is_empty());
        assert_eq!(ledger.outcome(&target.id), Some(AlertOutcome::Delivered));

        // A second pass at the same instant, and a new process after saving/loading, never refire.
        let repeat = process_due(
            &plan,
            target.due_utc + Duration::seconds(5),
            DEFAULT_GRACE_SECONDS,
            &mut ledger,
        );
        assert!(
            !repeat
                .iter()
                .any(|d| matches!(d, FireDecision::Fire { .. }))
        );
        assert!(repeat.iter().any(|d| matches!(d, FireDecision::AlreadyHandled { alert, outcome: AlertOutcome::Delivered } if alert.id == target.id)));

        let dir = TempDir::new();
        let path = dir.0.join("alerts.json");
        ledger.save(&path).unwrap();
        let mut loaded = match AlertLedger::load(&path) {
            LoadState::Loaded(ledger) => ledger,
            other => panic!("expected loaded ledger, got {other:?}"),
        };
        let after_restart = process_due(
            &plan,
            target.due_utc + Duration::seconds(10),
            DEFAULT_GRACE_SECONDS,
            &mut loaded,
        );
        assert!(
            !after_restart
                .iter()
                .any(|d| matches!(d, FireDecision::Fire { .. }))
        );
        assert!(loaded.contains(&target.id));
    }

    #[test]
    fn overdue_alerts_are_skipped_not_replayed_after_sleep_or_restart() {
        let model = model();
        let matrix = ReminderMatrix::uniform(Some(15), Some(10));
        let plan = plan_alerts(&model, &matrix).unwrap();
        let late = plan.len() - 1;
        // Wake up 3 hours after the last alert became due: everything is far beyond the 90 s grace.
        let wake = plan[late].due_utc + Duration::hours(3);
        let mut ledger = AlertLedger::new();
        let decisions = process_due(&plan, wake, DEFAULT_GRACE_SECONDS, &mut ledger);
        assert!(
            !decisions
                .iter()
                .any(|d| matches!(d, FireDecision::Fire { .. }))
        );
        assert_eq!(
            decisions
                .iter()
                .filter(|d| matches!(d, FireDecision::SkipTooLate { .. }))
                .count(),
            plan.len()
        );
        assert_eq!(ledger.len(), plan.len());
        assert!(
            plan.iter()
                .all(|a| ledger.outcome(&a.id) == Some(AlertOutcome::SkippedTooLate))
        );

        // Any further pass or restart replays nothing.
        let again = process_due(
            &plan,
            wake + Duration::seconds(1),
            DEFAULT_GRACE_SECONDS,
            &mut ledger,
        );
        assert!(
            again
                .iter()
                .all(|d| matches!(d, FireDecision::AlreadyHandled { .. }))
        );
    }

    #[test]
    fn no_storm_when_several_alerts_are_within_grace_in_one_pass() {
        let model = model();
        let matrix = ReminderMatrix {
            notifications_enabled: true,
            sound_enabled: true,
            prayers: PrayerName::OBLIGATORY
                .into_iter()
                .map(|p| {
                    (
                        p,
                        PrayerAlertConfig {
                            at_time: true,
                            before_minutes: vec![10, 5],
                            after_minutes: vec![],
                        },
                    )
                })
                .collect(),
        };
        let plan = plan_alerts(&model, &matrix).unwrap();
        // Choose "now" 2 seconds after the 10-minute-before alert; the 5-minute-before alert for
        // the same prayer is not due yet, but the lead alert fires alone.
        let first = &plan[0];
        let now = first.due_utc + Duration::seconds(2);
        let mut ledger = AlertLedger::new();
        let first_pass = process_due(&plan, now, DEFAULT_GRACE_SECONDS, &mut ledger);
        let fired: Vec<_> = first_pass.iter().filter_map(should_display).collect();
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].id, first.id);

        // Construct a burst: two alerts due at almost the same instant both within grace.
        let mut burst_plan = plan.clone();
        let mut a = first.clone();
        a.id = "burst-a".into();
        a.due_utc = now;
        let mut b = first.clone();
        b.id = "burst-b".into();
        b.due_utc = now - Duration::seconds(1);
        burst_plan.clear();
        burst_plan.push(a);
        burst_plan.push(b);
        let mut ledger = AlertLedger::new();
        let pass = process_due(&burst_plan, now, DEFAULT_GRACE_SECONDS, &mut ledger);
        let fires = pass
            .iter()
            .filter(|d| matches!(d, FireDecision::Fire { .. }))
            .count();
        let deferred = pass
            .iter()
            .filter(|d| matches!(d, FireDecision::Deferred { .. }))
            .count();
        assert_eq!(fires, 1);
        assert_eq!(deferred, 1);
        // The deferred alert is not lost: the next pass delivers it once.
        let next = process_due(
            &burst_plan,
            now + Duration::seconds(1),
            DEFAULT_GRACE_SECONDS,
            &mut ledger,
        );
        let next_fired: Vec<_> = next.iter().filter_map(should_display).collect();
        assert_eq!(next_fired.len(), 1);
        assert_ne!(
            next_fired[0].id,
            pass.iter().find_map(should_display).unwrap().id
        );
    }

    #[test]
    fn grace_boundary_and_negative_grace_are_handled() {
        let model = model();
        let matrix = ReminderMatrix::uniform(None, None);
        let plan = plan_alerts(&model, &matrix).unwrap();
        let target = &plan[0];
        let mut ledger = AlertLedger::new();
        // Exactly at the grace boundary still fires.
        let decisions = process_due(
            std::slice::from_ref(target),
            target.due_utc + Duration::seconds(DEFAULT_GRACE_SECONDS),
            DEFAULT_GRACE_SECONDS,
            &mut ledger,
        );
        assert!(matches!(
            decisions.as_slice(),
            [FireDecision::Fire {
                late_seconds: 90,
                ..
            }]
        ));
        // One second beyond the boundary is skipped.
        let mut ledger = AlertLedger::new();
        let decisions = process_due(
            std::slice::from_ref(target),
            target.due_utc + Duration::seconds(DEFAULT_GRACE_SECONDS + 1),
            DEFAULT_GRACE_SECONDS,
            &mut ledger,
        );
        assert!(matches!(
            decisions.as_slice(),
            [FireDecision::SkipTooLate { .. }]
        ));
        // A negative grace is clamped to zero.
        let mut ledger = AlertLedger::new();
        let late = process_due(
            std::slice::from_ref(target),
            target.due_utc + Duration::seconds(1),
            -5,
            &mut ledger,
        );
        assert!(matches!(
            late.as_slice(),
            [FireDecision::SkipTooLate { .. }]
        ));
        let mut fresh_ledger = AlertLedger::new();
        let on_time = process_due(
            std::slice::from_ref(target),
            target.due_utc,
            -5,
            &mut fresh_ledger,
        );
        assert!(matches!(
            on_time.as_slice(),
            [FireDecision::Fire {
                late_seconds: 0,
                ..
            }]
        ));
    }

    #[test]
    fn ledger_is_bounded_pruned_and_recoverable() {
        let mut ledger = AlertLedger::new();
        let now = at("2026-12-19T12:00:00Z");
        for i in 0..(MAX_LEDGER_ENTRIES + 50) {
            let alert = PlannedAlert {
                id: format!("id-{i}"),
                prayer: PrayerName::Fajr,
                stage: AlertStage::AtTime,
                offset_minutes: 0,
                schedule_fingerprint: "fp".into(),
                prayer_utc: now,
                due_utc: now,
                title: String::new(),
                body: String::new(),
            };
            ledger.record(
                &alert,
                AlertOutcome::Delivered,
                now + Duration::seconds(i as i64),
            );
        }
        assert_eq!(ledger.len(), MAX_LEDGER_ENTRIES);
        // Oldest entries were dropped, newest retained.
        assert!(!ledger.contains("id-0"));
        assert!(ledger.contains(&format!("id-{}", MAX_LEDGER_ENTRIES + 49)));

        let later = now + Duration::days(LEDGER_RETENTION_DAYS + 1);
        ledger.prune(later);
        assert!(ledger.is_empty());

        // Backup recovery for the ledger file.
        let dir = TempDir::new();
        let path = dir.0.join("ledger.json");
        let mut older = AlertLedger::new();
        let alert = PlannedAlert {
            id: "persisted".into(),
            prayer: PrayerName::Fajr,
            stage: AlertStage::AtTime,
            offset_minutes: 0,
            schedule_fingerprint: "fp".into(),
            prayer_utc: Utc::now(),
            due_utc: Utc::now(),
            title: String::new(),
            body: String::new(),
        };
        older.record(&alert, AlertOutcome::Delivered, Utc::now());
        older.save(&path).unwrap();
        let mut newer = older.clone();
        newer.entries.clear();
        newer.save(&path).unwrap(); // backup = older
        fs::write(&path, b"corrupt").unwrap();
        match AlertLedger::load(&path) {
            LoadState::Recovered(loaded) => assert!(loaded.contains("persisted")),
            other => panic!("expected recovered ledger, got {other:?}"),
        }
    }

    #[test]
    fn count_due_between_is_exclusive_at_start_inclusive_at_end() {
        let model = model();
        let plan = plan_alerts(&model, &ReminderMatrix::default()).unwrap();
        let first = plan.first().unwrap();
        assert_eq!(
            count_due_between(&plan, first.due_utc - Duration::seconds(1), first.due_utc),
            1
        );
        assert_eq!(
            count_due_between(&plan, first.due_utc, first.due_utc + Duration::seconds(1)),
            0
        );
    }
}
