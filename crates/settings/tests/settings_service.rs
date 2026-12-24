//! Mirrors the original `SettingsServiceTests` and adds cache/JSON-compatibility checks.

#![allow(non_snake_case)]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use prayer_engine::{
    AsrSchool, CalculationMethod, HighLatitudeRule, NextPrayerDisplay, SoundChoice, TaskbarSide,
    TaskbarStripPlacement, TaskbarWidgetStyle, TimeFormatPreference,
};
use serde_json::Value;
use settings::theme::ThemeCatalog;
use settings::{
    AppSettings, DailyTimesCache, DailyTimesCacheError, PrayerAdjustments, SettingsService,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir()
            .join("SalahTimeRustTests")
            .join(format!("{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn london_settings() -> AppSettings {
    AppSettings {
        Language: "en".into(),
        Country: "United Kingdom".into(),
        City: "London".into(),
        Latitude: Some(51.5074),
        Longitude: Some(-0.1278),
        Timezone: "Europe/London".into(),
        Method: CalculationMethod::MuslimWorldLeague,
        AsrSchool: AsrSchool::Standard,
        HighLatitudeRule: HighLatitudeRule::None,
        IsConfigured: true,
        ..AppSettings::default()
    }
}

fn normalize(mut settings: AppSettings) -> AppSettings {
    SettingsService::normalize(&mut settings);
    settings
}

#[test]
fn normalize_repairs_unknown_theme_and_accent() {
    let settings = AppSettings {
        Theme: "Nope".into(),
        AccentColor: "Purple".into(),
        ..AppSettings::default()
    };
    let normalized = normalize(settings);
    assert_eq!(normalized.Theme, ThemeCatalog::DEFAULT_THEME);
    assert_eq!(normalized.AccentColor, ThemeCatalog::DEFAULT_ACCENT);
}

#[test]
fn appearance_settings_survive_save_and_load() {
    let dir = TempDir::new();
    let path = dir.join("settings.json");
    let service = SettingsService::new(&path);
    let settings = AppSettings {
        Theme: "MidnightBlueGold".into(),
        AccentColor: "Gold".into(),
        RoundedCorners: false,
        ShowCards: false,
        ..AppSettings::default()
    };
    service.save(&settings).expect("save");

    let mut loader = SettingsService::new(&path);
    let loaded = loader.load(false);
    assert_eq!(loaded.Theme, "MidnightBlueGold");
    assert_eq!(loaded.AccentColor, "Gold");
    assert!(!loaded.RoundedCorners);
    assert!(!loaded.ShowCards);
}

#[test]
fn defaults_use_dark_green_gold_with_rounded_corners() {
    let settings = AppSettings::default();
    assert_eq!(settings.Theme, "DarkGreenGold");
    assert_eq!(settings.AccentColor, "Emerald");
    assert!(settings.RoundedCorners);
    assert!(settings.ShowCards);
    assert_eq!(settings.clone().Theme, "DarkGreenGold");
}

#[test]
fn load_missing_file_returns_defaults() {
    let dir = TempDir::new();
    let mut service = SettingsService::new(dir.join("settings.json"));
    let settings = service.load(false);

    assert!(!settings.IsConfigured);
    assert_eq!(settings.Method, CalculationMethod::MuslimWorldLeague);
    assert_eq!(settings.AsrSchool, AsrSchool::Standard);
    assert_eq!(settings.HighLatitudeRule, HighLatitudeRule::None);
    assert_eq!(settings.SoundChoice, SoundChoice::BuiltInChime);
    assert_eq!(settings.NextPrayerDisplay, NextPrayerDisplay::Countdown);
    assert_eq!(
        settings.TaskbarStripPlacement,
        TaskbarStripPlacement::LeftEdge
    );
    assert_eq!(settings.ReminderMinutes, 0);
    assert_eq!(
        settings.SchemaVersion,
        AppSettings::current_schema_version()
    );
    assert!(!service.last_load_corrupted());
    assert_eq!(settings.Language, "en");
}

#[test]
fn load_missing_file_uses_arabic_for_arabic_ui_culture() {
    let dir = TempDir::new();
    let mut service = SettingsService::new(dir.join("settings.json"));
    assert_eq!(service.load(true).Language, "ar");
    // A missing file is not corruption.
    assert!(!service.last_load_corrupted());
}

#[test]
fn save_and_load_round_trips_all_settings() {
    let dir = TempDir::new();
    let path = dir.join("settings.json");
    let service = SettingsService::new(&path);
    let mut settings = london_settings();
    settings.Language = "ar".into();
    settings.Method = CalculationMethod::UmmAlQura;
    settings.AsrSchool = AsrSchool::Hanafi;
    settings.HighLatitudeRule = HighLatitudeRule::AngleBased;
    settings.Adjustments.Fajr = -4;
    settings.Adjustments.Isha = 7;
    settings.StartWithWindows = false;
    settings.StartMinimized = false;
    settings.ShowInTaskbar = true;
    settings.TimeFormat = TimeFormatPreference::TwentyFourHour;
    settings.NextPrayerDisplay = NextPrayerDisplay::PrayerTime;
    settings.NotificationsEnabled = false;
    settings.SoundEnabled = false;
    settings.SoundChoice = SoundChoice::Custom;
    settings.CustomSoundFile = Some("adhan-copy.wav".into());
    settings.Volume = 0.35;
    settings.ReminderMinutes = 10;

    service.save(&settings).expect("save");
    let mut loader = SettingsService::new(&path);
    let loaded = loader.load(false);

    assert!(loaded.IsConfigured);
    assert_eq!(loaded.Language, "ar");
    assert_eq!(loaded.Country, "United Kingdom");
    assert_eq!(loaded.City, "London");
    assert_eq!(loaded.Latitude, Some(51.5074));
    assert_eq!(loaded.Longitude, Some(-0.1278));
    assert_eq!(loaded.Timezone, "Europe/London");
    assert_eq!(loaded.Method, CalculationMethod::UmmAlQura);
    assert_eq!(loaded.AsrSchool, AsrSchool::Hanafi);
    assert_eq!(loaded.HighLatitudeRule, HighLatitudeRule::AngleBased);
    assert_eq!(loaded.Adjustments.Fajr, -4);
    assert_eq!(loaded.Adjustments.Isha, 7);
    assert!(!loaded.StartWithWindows);
    assert!(!loaded.StartMinimized);
    assert!(loaded.ShowInTaskbar);
    assert_eq!(loaded.TimeFormat, TimeFormatPreference::TwentyFourHour);
    assert_eq!(loaded.NextPrayerDisplay, NextPrayerDisplay::PrayerTime);
    assert!(!loaded.NotificationsEnabled);
    assert!(!loaded.SoundEnabled);
    assert_eq!(loaded.SoundChoice, SoundChoice::Custom);
    assert_eq!(loaded.CustomSoundFile.as_deref(), Some("adhan-copy.wav"));
    assert_eq!(loaded.Volume, 0.35);
    assert_eq!(loaded.ReminderMinutes, 10);
}

#[test]
fn save_is_atomic_and_leaves_no_temp_file() {
    let dir = TempDir::new();
    let path = dir.join("settings.json");
    let service = SettingsService::new(&path);
    service.save(&london_settings()).expect("save");
    service.save(&london_settings()).expect("save");

    let files: Vec<_> = fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(files, vec!["settings.json".to_string()]);
    let text = fs::read_to_string(&path).unwrap();
    let root: Value = serde_json::from_str(&text).unwrap();
    assert!(root.get("SchemaVersion").is_some());
    assert!(root.get("Adjustments").is_some());
}

#[test]
fn corrupt_json_is_backed_up_and_defaults_are_restored() {
    let dir = TempDir::new();
    let path = dir.join("settings.json");
    fs::write(&path, "{ not valid json !!!").unwrap();
    let mut service = SettingsService::new(&path);

    let settings = service.load(false);

    assert!(service.last_load_corrupted());
    assert!(!settings.IsConfigured);
    assert!(!path.exists());
    let backup = service
        .last_corrupt_backup_path()
        .expect("backup path")
        .to_path_buf();
    assert!(backup.exists());
    let name = backup.file_name().unwrap().to_string_lossy().to_string();
    assert!(name.starts_with("settings.json.corrupt-"), "got {name}");
}

#[test]
fn corrupt_json_keeps_custom_audio_folder() {
    let dir = TempDir::new();
    let audio_directory = dir.join("audio");
    fs::create_dir_all(&audio_directory).unwrap();
    let audio_file = audio_directory.join("mine.wav");
    fs::write(&audio_file, [1u8, 2, 3]).unwrap();
    fs::write(dir.join("settings.json"), "garbage").unwrap();

    let mut service = SettingsService::new(dir.join("settings.json"));
    let _ = service.load(false);

    assert!(audio_file.exists());
}

#[test]
fn empty_or_null_json_is_handled() {
    let dir = TempDir::new();
    let path = dir.join("settings.json");
    fs::write(&path, "null").unwrap();
    let mut service = SettingsService::new(&path);
    let settings = service.load(false);
    assert!(service.last_load_corrupted());
    assert!(!settings.IsConfigured);

    // Empty file is also treated as corrupt, not as a crash.
    fs::write(&path, "").unwrap();
    let mut service = SettingsService::new(&path);
    let settings = service.load(false);
    assert!(service.last_load_corrupted());
    assert!(!settings.IsConfigured);
}

#[test]
fn normalize_clamps_invalid_values() {
    let settings = AppSettings {
        SchemaVersion: 0,
        Language: "fr".into(),
        Volume: 5.0,
        ReminderMinutes: 7,
        Latitude: Some(200.0),
        Longitude: Some(10.0),
        CustomSoundFile: Some(r"C:\some\folder\sound.mp3".into()),
        SoundChoice: SoundChoice::Custom,
        Adjustments: PrayerAdjustments {
            Fajr: 99,
            Dhuhr: -99,
            Asr: 5,
            ..PrayerAdjustments::default()
        },
        Method: CalculationMethod::MuslimWorldLeague,
        TimeFormat: TimeFormatPreference::System,
        ..AppSettings::default()
    };

    let normalized = normalize(settings);

    assert_eq!(
        normalized.SchemaVersion,
        AppSettings::current_schema_version()
    );
    assert_eq!(normalized.Language, "en");
    assert_eq!(normalized.Volume, 1.0);
    assert_eq!(normalized.ReminderMinutes, 0);
    assert_eq!(normalized.Latitude, None);
    assert_eq!(normalized.Longitude, None);
    assert_eq!(normalized.CustomSoundFile.as_deref(), Some("sound.mp3"));
    assert_eq!(normalized.Adjustments.Fajr, 30);
    assert_eq!(normalized.Adjustments.Dhuhr, -30);
    assert_eq!(normalized.Adjustments.Asr, 5);
}

#[test]
fn normalize_custom_choice_without_file_falls_back_to_built_in() {
    let mut settings = london_settings();
    settings.SoundChoice = SoundChoice::Custom;
    settings.CustomSoundFile = Some("  ".into());
    settings.Volume = f64::NAN;

    let normalized = normalize(settings);

    assert_eq!(normalized.SoundChoice, SoundChoice::BuiltInChime);
    assert_eq!(normalized.CustomSoundFile, None);
    assert_eq!(normalized.Volume, 0.8);
}

#[test]
fn normalize_legacy_taskbar_placements_move_to_left_edge() {
    for legacy in [
        TaskbarStripPlacement::AboveTaskbar,
        TaskbarStripPlacement::Custom,
    ] {
        let mut settings = london_settings();
        settings.TaskbarStripPlacement = legacy;
        settings.TaskbarStripLeft = Some(123.0);
        settings.TaskbarStripTop = Some(456.0);

        let normalized = normalize(settings);

        assert_eq!(
            normalized.TaskbarStripPlacement,
            TaskbarStripPlacement::LeftEdge
        );
        assert_eq!(normalized.TaskbarStripLeft, None);
        assert_eq!(normalized.TaskbarStripTop, None);
    }
}

#[test]
fn migrate_previous_default_taskbar_position_moves_to_left_edge() {
    let mut previous = london_settings();
    previous.SchemaVersion = 1;
    previous.TaskbarStripPlacement = TaskbarStripPlacement::BeforeTrayIcons;

    let migrated = settings::service::Migrate(previous);

    assert_eq!(migrated.SchemaVersion, 8);
    assert_eq!(
        migrated.TaskbarStripPlacement,
        TaskbarStripPlacement::LeftEdge
    );
}

/// Schema version 3 centres the taskbar widget: installs that were docked left or right move to
/// the middle of the taskbar exactly once.
#[test]
fn migrate_version_3_moves_the_widget_to_the_middle_of_the_taskbar() {
    let mut previous = london_settings();
    previous.SchemaVersion = 2;
    previous.TaskbarSide = TaskbarSide::Right;

    let migrated = settings::service::Migrate(previous);

    assert_eq!(migrated.SchemaVersion, 8);
    assert_eq!(migrated.TaskbarSide, TaskbarSide::Center);

    // An explicit Center choice from a newer file is preserved.
    let mut current = london_settings();
    current.SchemaVersion = 4;
    current.TaskbarSide = TaskbarSide::Center;
    let migrated = settings::service::Migrate(current);
    assert_eq!(migrated.TaskbarSide, TaskbarSide::Center);
}

/// Schema version 4 adds Strict Offline Mode; older files migrate it to off and the choice of a
/// current file is preserved. The field also round-trips through JSON.
#[test]
fn migrate_version_4_adds_strict_offline_mode_defaulting_off() {
    let mut previous = london_settings();
    previous.SchemaVersion = 3;
    previous.StrictOfflineMode = true;
    let migrated = settings::service::Migrate(previous);
    assert_eq!(migrated.SchemaVersion, 8);
    assert!(!migrated.StrictOfflineMode);

    let mut current = london_settings();
    current.StrictOfflineMode = true;
    let migrated = settings::service::Migrate(current.clone());
    assert!(migrated.StrictOfflineMode);
    let json = serde_json::to_string(&current).unwrap();
    assert!(json.contains("\"StrictOfflineMode\":true"));
    let parsed = AppSettings::from_json_value(&serde_json::from_str(&json).unwrap()).unwrap();
    assert!(parsed.StrictOfflineMode);
    assert!(!AppSettings::default().StrictOfflineMode);
}

/// Schema version 5 adds numeral style, high contrast and taskbar widget template/click action.
/// Older files migrate to the shipped defaults; a current file keeps the user's choices.
#[test]
fn migrate_version_5_adds_display_and_widget_preferences_defaulting_to_shipped_behaviour() {
    use prayer_engine::{NumeralStyle, TaskbarClickAction, TaskbarTemplate};

    let mut previous = london_settings();
    previous.SchemaVersion = 4;
    previous.NumeralStyle = NumeralStyle::EasternArabic;
    previous.HighContrast = true;
    previous.TaskbarTemplate = TaskbarTemplate::Compact;
    previous.TaskbarClickAction = TaskbarClickAction::Schedule;
    let migrated = settings::service::Migrate(previous);
    assert_eq!(migrated.SchemaVersion, 8);
    assert_eq!(migrated.NumeralStyle, NumeralStyle::Western);
    assert!(!migrated.HighContrast);
    assert_eq!(migrated.TaskbarTemplate, TaskbarTemplate::Full);
    assert_eq!(migrated.TaskbarClickAction, TaskbarClickAction::Popup);

    let mut current = london_settings();
    current.NumeralStyle = NumeralStyle::EasternArabic;
    current.HighContrast = true;
    current.TaskbarTemplate = TaskbarTemplate::TextOnly;
    current.TaskbarClickAction = TaskbarClickAction::Refresh;
    let migrated = settings::service::Migrate(current.clone());
    assert_eq!(migrated.SchemaVersion, 8);
    assert_eq!(migrated.NumeralStyle, current.NumeralStyle);
    assert_eq!(migrated.HighContrast, current.HighContrast);
    assert_eq!(migrated.TaskbarTemplate, current.TaskbarTemplate);
    assert_eq!(migrated.TaskbarClickAction, current.TaskbarClickAction);
    assert_eq!(migrated.StrictOfflineMode, current.StrictOfflineMode);

    // Values round-trip through JSON by name and survive a full normalize/save/load cycle.
    let json = serde_json::to_string(&current).unwrap();
    assert!(json.contains("\"NumeralStyle\":\"EasternArabic\""));
    assert!(json.contains("\"TaskbarTemplate\":\"TextOnly\""));
    assert!(json.contains("\"TaskbarClickAction\":\"Refresh\""));
    let parsed = AppSettings::from_json_value(&serde_json::from_str(&json).unwrap()).unwrap();
    assert_eq!(parsed.NumeralStyle, NumeralStyle::EasternArabic);
    assert!(parsed.HighContrast);
    assert_eq!(parsed.TaskbarTemplate, TaskbarTemplate::TextOnly);
    assert_eq!(parsed.TaskbarClickAction, TaskbarClickAction::Refresh);
    let normalized = normalize(parsed);
    assert_eq!(normalized.NumeralStyle, NumeralStyle::EasternArabic);
    assert!(normalized.HighContrast);
    assert_eq!(normalized.TaskbarTemplate, TaskbarTemplate::TextOnly);
    assert_eq!(normalized.TaskbarClickAction, TaskbarClickAction::Refresh);
}

/// Schema version 6 adds the calendar week-start preference; Monday matches the shipped
/// Monday-first calendar, so existing installs see no change.
#[test]
fn migrate_version_6_adds_week_start_defaulting_to_monday() {
    use prayer_engine::WeekStartsOn;

    let mut previous = london_settings();
    previous.SchemaVersion = 5;
    previous.WeekStartsOn = WeekStartsOn::Sunday;
    let migrated = settings::service::Migrate(previous);
    assert_eq!(migrated.SchemaVersion, 8);
    assert_eq!(migrated.WeekStartsOn, WeekStartsOn::Monday);

    let mut current = london_settings();
    current.WeekStartsOn = WeekStartsOn::Saturday;
    let migrated = settings::service::Migrate(current.clone());
    assert_eq!(migrated.WeekStartsOn, WeekStartsOn::Saturday);
    let json = serde_json::to_string(&current).unwrap();
    assert!(json.contains("\"WeekStartsOn\":\"Saturday\""));
    let parsed = AppSettings::from_json_value(&serde_json::from_str(&json).unwrap()).unwrap();
    assert_eq!(parsed.WeekStartsOn, WeekStartsOn::Saturday);
}

/// Schema version 8 splits the prayer-time alert into per-prayer switches and adds the
/// pre/after reminder sounds.
#[test]
fn migrate_version_8_adds_per_prayer_alerts_and_sounds() {
    let mut previous = london_settings();
    previous.SchemaVersion = 7;
    previous.PrayerTimeNotificationEnabled = false;
    let migrated = settings::service::Migrate(previous);
    assert_eq!(migrated.SchemaVersion, 8);
    assert!(
        !migrated.AlertPrayers.any(),
        "master off disables every prayer"
    );
    assert!(migrated.SoundPrayers.any());
    assert!(!migrated.PrePrayerSound);
    assert!(!migrated.AfterPrayerSound);

    // A master switch left on keeps every prayer alert (the shipped behaviour).
    let mut previous = london_settings();
    previous.SchemaVersion = 7;
    let migrated = settings::service::Migrate(previous);
    assert!(migrated.AlertPrayers.any());

    // The per-prayer switches round-trip through JSON.
    let mut current = london_settings();
    current
        .AlertPrayers
        .set(prayer_engine::PrayerName::Fajr, false);
    current.PrePrayerSound = true;
    let json = serde_json::to_string(&current).unwrap();
    assert!(json.contains("\"AlertPrayers\""));
    let parsed = AppSettings::from_json_value(&serde_json::from_str(&json).unwrap()).unwrap();
    assert_eq!(parsed.AlertPrayers, current.AlertPrayers);
    assert_eq!(parsed.SoundPrayers, current.SoundPrayers);
    assert!(parsed.PrePrayerSound);
}

/// Schema version 7 adds the card ("boxes") toggle; existing installs keep the boxes on and a
/// current file keeps the user's choice.
#[test]
fn migrate_version_7_adds_show_cards_defaulting_on() {
    let mut previous = london_settings();
    previous.SchemaVersion = 6;
    previous.ShowCards = false;
    let migrated = settings::service::Migrate(previous);
    assert_eq!(migrated.SchemaVersion, 8);
    assert!(migrated.ShowCards);

    let mut current = london_settings();
    current.ShowCards = false;
    let migrated = settings::service::Migrate(current.clone());
    assert!(!migrated.ShowCards);
    let json = serde_json::to_string(&current).unwrap();
    assert!(json.contains("\"ShowCards\":false"));
    let parsed = AppSettings::from_json_value(&serde_json::from_str(&json).unwrap()).unwrap();
    assert!(!parsed.ShowCards);
    // Missing from an older file: defaults to on.
    let legacy = AppSettings::from_json_value(&serde_json::json!({"SchemaVersion": 7})).unwrap();
    assert!(legacy.ShowCards);
}

/// Deviation D-07: the original `Normalize` resets any placement to `LeftEdge` unconditionally, so
/// the stale upstream test `Normalize_CurrentTaskbarPlacementIsPreserved` does not hold. This test
/// documents the behaviour we actually preserve.
#[test]
fn normalize_always_resets_taskbar_placement_to_left_edge() {
    let mut settings = london_settings();
    settings.TaskbarStripPlacement = TaskbarStripPlacement::BeforeTrayIcons;

    let normalized = normalize(settings);

    assert_eq!(
        normalized.TaskbarStripPlacement,
        TaskbarStripPlacement::LeftEdge
    );
}

#[test]
fn schedule_identity_ignores_adjustments_but_detects_calculation_changes() {
    let a = london_settings();
    let mut b = london_settings();
    b.Adjustments.Fajr = 10;
    b.ReminderMinutes = 15;
    b.Volume = 0.1;
    b.Language = "ar".into();
    assert!(SettingsService::schedule_identity_equals(&a, &b));

    let c = AppSettings {
        Method: CalculationMethod::Karachi,
        ..london_settings()
    };
    assert!(!SettingsService::schedule_identity_equals(&a, &c));

    let d = AppSettings {
        Latitude: Some(51.6),
        ..london_settings()
    };
    assert!(!SettingsService::schedule_identity_equals(&a, &d));

    let e = AppSettings {
        Timezone: "Europe/Paris".into(),
        ..london_settings()
    };
    assert!(!SettingsService::schedule_identity_equals(&a, &e));

    let f = AppSettings {
        HighLatitudeRule: HighLatitudeRule::OneSeventh,
        ..london_settings()
    };
    assert!(!SettingsService::schedule_identity_equals(&a, &f));

    let g = AppSettings {
        AsrSchool: AsrSchool::Hanafi,
        ..london_settings()
    };
    assert!(!SettingsService::schedule_identity_equals(&a, &g));

    let h = AppSettings {
        Longitude: Some(2.3522),
        ..london_settings()
    };
    assert!(!SettingsService::schedule_identity_equals(&a, &h));
}

#[test]
fn migrate_upgrades_old_schema_version() {
    let old = AppSettings {
        SchemaVersion: 0,
        ..AppSettings::default()
    };
    let migrated = settings::service::Migrate(old);
    assert_eq!(
        migrated.SchemaVersion,
        AppSettings::current_schema_version()
    );
}

#[test]
fn normalize_migrates_removed_built_in_adhan_to_chime() {
    let settings = AppSettings {
        SoundChoice: SoundChoice::BuiltInAdhan,
        ..AppSettings::default()
    };
    assert_eq!(normalize(settings).SoundChoice, SoundChoice::BuiltInChime);
}

#[test]
fn load_old_settings_file_that_selected_the_adhan_still_loads_with_the_chime() {
    let dir = TempDir::new();
    let path = dir.join("settings.json");
    fs::write(
        &path,
        r#"{ "IsConfigured": false, "SoundChoice": "BuiltInAdhan", "City": "Amman" }"#,
    )
    .unwrap();
    let mut service = SettingsService::new(&path);
    let loaded = service.load(false);
    assert!(!service.last_load_corrupted());
    assert_eq!(loaded.SoundChoice, SoundChoice::BuiltInChime);
    assert_eq!(loaded.City, "Amman");
}

#[test]
fn taskbar_style_is_always_windows11_even_for_an_old_file_that_chose_islamic() {
    assert_eq!(
        AppSettings::default().TaskbarStyle,
        TaskbarWidgetStyle::Windows11
    );

    let dir = TempDir::new();
    let path = dir.join("settings.json");
    fs::write(
        &path,
        r#"{ "IsConfigured": false, "TaskbarStyle": "Islamic", "City": "Amman" }"#,
    )
    .unwrap();
    let mut service = SettingsService::new(&path);
    let loaded = service.load(false);
    assert!(!service.last_load_corrupted());
    assert_eq!(loaded.TaskbarStyle, TaskbarWidgetStyle::Windows11);
    assert_eq!(loaded.City, "Amman");
}

#[test]
fn taskbar_side_defaults_to_center_and_survives_save_load_and_clone() {
    assert_eq!(AppSettings::default().TaskbarSide, TaskbarSide::Center);

    let dir = TempDir::new();
    let path = dir.join("settings.json");
    let service = SettingsService::new(&path);
    let settings = AppSettings {
        TaskbarSide: TaskbarSide::Left,
        ..AppSettings::default()
    };
    assert_eq!(settings.clone().TaskbarSide, TaskbarSide::Left);
    service.save(&settings).expect("save");

    let text = fs::read_to_string(&path).unwrap();
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["TaskbarSide"].as_str(), Some("Left"));

    let mut loader = SettingsService::new(&path);
    assert_eq!(loader.load(false).TaskbarSide, TaskbarSide::Left);
}

#[test]
fn taskbar_side_accepts_numbers_and_a_file_without_it_keeps_the_center_side() {
    let dir = TempDir::new();
    let path = dir.join("settings.json");
    fs::write(&path, r#"{ "TaskbarSide": 0 }"#).unwrap();
    let mut service = SettingsService::new(&path);
    assert_eq!(service.load(false).TaskbarSide, TaskbarSide::Left);

    fs::write(&path, r#"{ "City": "Amman" }"#).unwrap();
    let mut service = SettingsService::new(&path);
    assert_eq!(service.load(false).TaskbarSide, TaskbarSide::Center);
}

#[test]
fn jsonc_comments_bom_and_trailing_commas_are_accepted() {
    let dir = TempDir::new();
    let path = dir.join("settings.json");
    let json = "\u{feff}{\n  // a comment\n  \"City\": \"London\", /* block */\n  \"Method\": \"Isna\",\n  \"Adjustments\": { \"Fajr\": 3, },\n}\n";
    fs::write(&path, json).unwrap();
    let mut service = SettingsService::new(&path);
    let loaded = service.load(false);
    assert!(!service.last_load_corrupted());
    assert_eq!(loaded.City, "London");
    assert_eq!(loaded.Method, CalculationMethod::Isna);
    assert_eq!(loaded.Adjustments.Fajr, 3);
}

#[test]
fn case_insensitive_properties_and_numeric_enums_are_accepted() {
    let dir = TempDir::new();
    let path = dir.join("settings.json");
    let json = r#"{ "city": "Amman", "method": 3, "asrSchool": 1, "latitude": 31.95, "longitude": 35.93, "timezone": "Asia/Amman", "IsConfigured": true }"#;
    fs::write(&path, json).unwrap();
    let mut service = SettingsService::new(&path);
    let loaded = service.load(false);
    assert_eq!(loaded.City, "Amman");
    assert_eq!(loaded.Method, CalculationMethod::UmmAlQura);
    assert_eq!(loaded.AsrSchool, AsrSchool::Hanafi);
    assert!(loaded.IsConfigured);
}

#[test]
fn unknown_enum_name_on_disk_is_treated_as_corrupt() {
    let dir = TempDir::new();
    let path = dir.join("settings.json");
    fs::write(&path, r#"{ "Method": "NotAMethod" }"#).unwrap();
    let mut service = SettingsService::new(&path);
    let loaded = service.load(false);
    assert!(service.last_load_corrupted());
    assert_eq!(loaded.Method, CalculationMethod::MuslimWorldLeague);
}

#[test]
fn cache_round_trips_and_rejects_damaged_files() {
    let cache = DailyTimesCache {
        Date: "2026-12-19".into(),
        Timezone: "Europe/London".into(),
        Fajr: "05:58".into(),
        ..DailyTimesCache::default()
    };
    let json = cache.to_json_string().expect("serialize");
    assert!(json.contains("\"SchemaVersion\": 1"));
    let parsed = DailyTimesCache::from_json_str(&json).expect("parse");
    assert_eq!(parsed.Date, "2026-12-19");
    assert!(parsed.enums_defined);

    assert!(matches!(
        DailyTimesCache::from_json_str("{ nope"),
        Err(DailyTimesCacheError(_))
    ));
    assert!(DailyTimesCache::from_json_str("[]").is_err());
    // Out-of-range numeric enum values don't fail deserialization but mark the cache unusable.
    let lenient =
        DailyTimesCache::from_json_str(r#"{ "Method": 999, "Origin": 77 }"#).expect("lenient");
    assert!(!lenient.enums_defined);
}
