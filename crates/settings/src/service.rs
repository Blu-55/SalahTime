//! Loads, validates, migrates, and atomically saves `settings.json`.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::Local;
use prayer_engine::{
    SoundChoice, TaskbarClickAction, TaskbarSide, TaskbarStripPlacement, TaskbarTemplate,
    TaskbarWidgetStyle, WeekStartsOn,
};

use crate::app_settings::{AppSettings, CURRENT_SCHEMA_VERSION, PrayerAdjustments};
use crate::theme::ThemeCatalog;

/// Loads, validates, migrates, and atomically saves `settings.json`.
#[derive(Debug)]
pub struct SettingsService {
    settings_path: PathBuf,
    last_load_corrupted: bool,
    last_corrupt_backup_path: Option<PathBuf>,
}

impl SettingsService {
    pub fn new(settings_path: impl Into<PathBuf>) -> Self {
        Self {
            settings_path: settings_path.into(),
            last_load_corrupted: false,
            last_corrupt_backup_path: None,
        }
    }

    pub fn settings_path(&self) -> &Path {
        &self.settings_path
    }

    /// True when the last `load` call found a damaged file and restored defaults.
    pub fn last_load_corrupted(&self) -> bool {
        self.last_load_corrupted
    }

    pub fn last_corrupt_backup_path(&self) -> Option<&Path> {
        self.last_corrupt_backup_path.as_deref()
    }

    /// Defaults for a fresh installation. Language is Arabic only when the UI culture is Arabic.
    pub fn create_defaults(ui_is_arabic: bool) -> AppSettings {
        AppSettings {
            Language: if ui_is_arabic {
                "ar".into()
            } else {
                "en".into()
            },
            ..AppSettings::default()
        }
    }

    /// Loads settings, migrating and normalizing them. A damaged file is renamed and defaults are
    /// returned. `warn` receives diagnostic messages (equivalent to the original `Log.Warn`).
    pub fn load_with_warn(
        &mut self,
        ui_is_arabic: bool,
        warn: &mut dyn FnMut(&str),
    ) -> AppSettings {
        self.last_load_corrupted = false;
        self.last_corrupt_backup_path = None;

        if !self.settings_path.exists() {
            return Self::create_defaults(ui_is_arabic);
        }

        let text = match fs::read_to_string(&self.settings_path) {
            Ok(text) => text,
            Err(_) => {
                warn("Settings file could not be read: IoError");
                return self.recover_corrupt(ui_is_arabic, warn);
            }
        };

        let parsed = clean_jsonc(&text)
            .ok()
            .and_then(|cleaned| serde_json::from_str::<serde_json::Value>(&cleaned).ok());
        let Some(value) = parsed else {
            warn("Settings file could not be read: JsonException");
            return self.recover_corrupt(ui_is_arabic, warn);
        };

        // `null` root: the original deserializer returns null and the caller recovers.
        if value.is_null() {
            return self.recover_corrupt(ui_is_arabic, warn);
        }

        match AppSettings::from_json_value(&value) {
            Ok(settings) => {
                let mut normalized = Migrate(settings);
                Self::normalize(&mut normalized);
                normalized
            }
            Err(_) => {
                warn("Settings file could not be read: JsonException");
                self.recover_corrupt(ui_is_arabic, warn)
            }
        }
    }

    /// Convenience wrapper when no log sink is needed.
    pub fn load(&mut self, ui_is_arabic: bool) -> AppSettings {
        let mut ignore = |_: &str| {};
        self.load_with_warn(ui_is_arabic, &mut ignore)
    }

    /// Normalizes and saves the settings atomically (`settings.json.tmp` → overwrite).
    pub fn save(&self, settings: &AppSettings) -> std::io::Result<AppSettings> {
        let mut normalized = settings.clone();
        Self::normalize(&mut normalized);
        if let Some(directory) = self.settings_path.parent()
            && !directory.as_os_str().is_empty()
        {
            fs::create_dir_all(directory)?;
        }

        let mut temp = self.settings_path.clone().into_os_string();
        temp.push(".tmp");
        let temp_path = PathBuf::from(temp);
        let json = serde_json::to_string_pretty(&normalized)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(&temp_path, json)?;
        fs::rename(&temp_path, &self.settings_path)?;
        Ok(normalized)
    }

    fn recover_corrupt(&mut self, ui_is_arabic: bool, warn: &mut dyn FnMut(&str)) -> AppSettings {
        self.last_load_corrupted = true;
        if self.settings_path.exists() {
            let backup = format!(
                "{}.corrupt-{}",
                self.settings_path.display(),
                Local::now().format("%Y%m%d-%H%M%S")
            );
            let backup_path = PathBuf::from(backup);
            match fs::rename(&self.settings_path, &backup_path) {
                Ok(()) => self.last_corrupt_backup_path = Some(backup_path),
                Err(_) => warn("Damaged settings file could not be renamed."),
            }
        }
        // Keep the custom audio folder intact; only defaults for settings are restored.
        Self::create_defaults(ui_is_arabic)
    }

    /// Repairs invalid values so the rest of the application can trust the settings object.
    pub fn normalize(settings: &mut AppSettings) {
        settings.SchemaVersion = CURRENT_SCHEMA_VERSION;
        settings.Language = if settings.Language == "ar" {
            "ar".into()
        } else {
            "en".into()
        };
        settings.Country = settings.Country.trim().to_string();
        settings.City = settings.City.trim().to_string();
        settings.Timezone = settings.Timezone.trim().to_string();

        if !settings.has_valid_coordinates() {
            settings.Latitude = None;
            settings.Longitude = None;
        }

        for prayer in PrayerAdjustments::ADJUSTABLE_PRAYERS {
            let value = settings.Adjustments.get(prayer).clamp(-30, 30);
            settings.Adjustments.set(prayer, value);
        }

        if !settings.Volume.is_finite() {
            settings.Volume = 0.8;
        }
        // `Math.Round(value, 2)` uses banker's rounding (round half to even).
        settings.Volume = (settings.Volume.clamp(0.0, 1.0) * 100.0).round_ties_even() / 100.0;

        settings.ReminderMinutes = match settings.ReminderMinutes {
            2 | 5 | 10 | 15 | 30 => settings.ReminderMinutes,
            _ => 0,
        };
        settings.AfterNotificationMinutes = match settings.AfterNotificationMinutes {
            5 | 10 | 15 | 20 | 30 => settings.AfterNotificationMinutes,
            _ => 10,
        };

        // The built-in adhan was removed; older settings that selected it use the chime instead.
        if settings.SoundChoice == SoundChoice::BuiltInAdhan {
            settings.SoundChoice = SoundChoice::BuiltInChime;
        }

        // The widget's position is no longer configurable - it always docks at the taskbar's left
        // edge. Force this unconditionally so any older settings.json is migrated the same way.
        settings.TaskbarStripPlacement = TaskbarStripPlacement::LeftEdge;
        settings.TaskbarStripLeft = None;
        settings.TaskbarStripTop = None;

        // Only the Windows 11 widget style exists now; an older file that picked the removed
        // Islamic design is moved to it. (Which side of the taskbar is `TaskbarSide`.)
        settings.TaskbarStyle = TaskbarWidgetStyle::Windows11;

        settings.Theme = ThemeCatalog::normalize_theme(Some(&settings.Theme));
        settings.AccentColor = ThemeCatalog::normalize_accent(Some(&settings.AccentColor));

        // Keep only a plain file name for the custom sound; it lives in the app audio folder.
        let trimmed = settings
            .CustomSoundFile
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_string();
        settings.CustomSoundFile = if trimmed.is_empty() {
            None
        } else {
            file_name_only(&trimmed)
        };

        if settings.SoundChoice == SoundChoice::Custom
            && settings
                .CustomSoundFile
                .as_deref()
                .is_none_or(str::is_empty)
        {
            settings.SoundChoice = SoundChoice::BuiltInChime;
        }
    }

    /// True when two settings produce the same daily schedule: location, timezone, and calculation
    /// options. Adjustments are not included because they apply at scheduling time without a new
    /// request.
    pub fn schedule_identity_equals(a: &AppSettings, b: &AppSettings) -> bool {
        let coords_match = match (a.Latitude, b.Latitude, a.Longitude, b.Longitude) {
            (Some(alat), Some(blat), Some(alon), Some(blon)) => {
                (alat - blat).abs() < 0.0005 && (alon - blon).abs() < 0.0005
            }
            _ => false,
        };
        a.Timezone.eq_ignore_ascii_case(&b.Timezone)
            && coords_match
            && a.Method == b.Method
            && a.AsrSchool == b.AsrSchool
            && a.HighLatitudeRule == b.HighLatitudeRule
    }
}

/// Schema migrations. Version 1 is the first schema; version 2 moved the default taskbar position.
#[allow(non_snake_case)]
pub fn Migrate(mut settings: AppSettings) -> AppSettings {
    if settings.SchemaVersion < 1 {
        settings.SchemaVersion = 1;
    }
    if settings.SchemaVersion < 2 {
        // The old default sat beside the tray icons. The updated taskbar design starts at the
        // left edge, so migrate the previous default along with the old floating positions.
        if settings.TaskbarStripPlacement == TaskbarStripPlacement::BeforeTrayIcons {
            settings.TaskbarStripPlacement = TaskbarStripPlacement::LeftEdge;
        }
        settings.SchemaVersion = 2;
    }
    if settings.SchemaVersion < 3 {
        // Version 3 centres the taskbar widget: the middle of the taskbar is the new default
        // position, so existing installs move there once (it can still be changed in Settings).
        settings.TaskbarSide = TaskbarSide::Center;
        settings.SchemaVersion = 3;
    }
    if settings.SchemaVersion < 4 {
        // Version 4 adds Strict Offline Mode. Older files default to off (online providers
        // remain usable) so no existing behaviour changes until the user opts in.
        settings.StrictOfflineMode = false;
        settings.SchemaVersion = 4;
    }
    if settings.SchemaVersion < 5 {
        // Version 5 adds display and taskbar widget preferences. Existing installs keep the
        // shipped Western digits, standard contrast, full widget layout and popup click action.
        settings.NumeralStyle = prayer_engine::NumeralStyle::Western;
        settings.HighContrast = false;
        settings.TaskbarTemplate = TaskbarTemplate::Full;
        settings.TaskbarClickAction = TaskbarClickAction::Popup;
        settings.SchemaVersion = 5;
    }
    if settings.SchemaVersion < 6 {
        // Version 6 adds the calendar week-start preference. Monday matches the shipped
        // Monday-first calendar, so existing installs see no change.
        settings.WeekStartsOn = WeekStartsOn::Monday;
        settings.SchemaVersion = 6;
    }
    if settings.SchemaVersion < 7 {
        // Version 7 adds the card ("boxes") toggle. Existing installs keep the card boxes on.
        settings.ShowCards = true;
        settings.SchemaVersion = 7;
    }
    if settings.SchemaVersion < 8 {
        // Version 8 splits the prayer-time alert into per-prayer switches and adds sound
        // switches for the pre/after reminders. The old master switch seeds every prayer so
        // nothing changes until the user edits the row.
        if !settings.PrayerTimeNotificationEnabled {
            settings.AlertPrayers = crate::app_settings::PrayerToggles::all(false);
        }
        settings.SoundPrayers = crate::app_settings::PrayerToggles::all(true);
        settings.PrePrayerSound = false;
        settings.AfterPrayerSound = false;
        settings.SchemaVersion = 8;
    }
    settings
}

/// Mirrors `Path.GetFileName` on Windows for the trimmed custom sound path: returns `None` when the
/// path ends with a directory separator or has no file name component.
pub fn file_name_only(path: &str) -> Option<String> {
    if path.ends_with('\\') || path.ends_with('/') {
        return None;
    }
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    match name {
        "" | "." | ".." => None,
        other => Some(other.to_string()),
    }
}

/// Strips `//` line comments, `/* */` block comments and trailing commas outside JSON strings and
/// removes a UTF-8 BOM, matching `ReadCommentHandling = Skip` + `AllowTrailingCommas = true`.
#[allow(clippy::result_unit_err)]
pub fn clean_jsonc(input: &str) -> Result<String, ()> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut no_comments = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;

    while let Some(c) = chars.next() {
        if in_string {
            no_comments.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }

        if c == '"' {
            in_string = true;
            no_comments.push(c);
            continue;
        }

        if c == '/' {
            match chars.peek() {
                Some('/') => {
                    chars.next();
                    for n in chars.by_ref() {
                        if n == '\n' {
                            no_comments.push('\n');
                            break;
                        }
                    }
                }
                Some('*') => {
                    chars.next();
                    let mut prev = '\0';
                    let mut closed = false;
                    for n in chars.by_ref() {
                        if prev == '*' && n == '/' {
                            closed = true;
                            break;
                        }
                        prev = n;
                    }
                    if !closed {
                        return Err(());
                    }
                }
                _ => no_comments.push(c),
            }
            continue;
        }

        no_comments.push(c);
    }

    // Remove trailing commas: a comma followed only by whitespace and then `}` or `]`.
    let bytes: Vec<char> = no_comments.chars().collect();
    let mut out = String::with_capacity(no_comments.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;
    while i < bytes.len() {
        let c = bytes[i];
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == ',' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_whitespace() {
                j += 1;
            }
            if j < bytes.len() && (bytes[j] == '}' || bytes[j] == ']') {
                i += 1; // drop the comma
                continue;
            }
        }
        out.push(c);
        i += 1;
    }

    Ok(out)
}
