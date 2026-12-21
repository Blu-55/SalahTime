//! Mirrors the original `LocalizationTests` against the embedded Fluent catalogs.

use localization::{Localizer, catalog_keys};
use prayer_engine::{CalculationMethod, HighLatitudeRule, Lang, PrayerName};

#[test]
fn english_and_arabic_have_the_same_keys() {
    let english = catalog_keys(Lang::En);
    let arabic = catalog_keys(Lang::Ar);
    assert!(
        english.len() > 100,
        "expected a full catalog, found {}",
        english.len()
    );
    let missing_in_arabic: Vec<_> = english.difference(&arabic).cloned().collect();
    let missing_in_english: Vec<_> = arabic.difference(&english).cloned().collect();
    assert!(
        missing_in_arabic.is_empty(),
        "missing in Arabic: {missing_in_arabic:?}"
    );
    assert!(
        missing_in_english.is_empty(),
        "missing in English: {missing_in_english:?}"
    );
}

#[test]
fn no_message_is_empty() {
    for lang in [Lang::En, Lang::Ar] {
        let localizer = Localizer::new(lang);
        for key in catalog_keys(lang) {
            let value = localizer.text(&key);
            assert!(!value.trim().is_empty(), "{lang:?}: key '{key}' is empty");
        }
    }
}

#[test]
fn arabic_values_are_actually_arabic_for_user_facing_text() {
    let english = Localizer::new(Lang::En);
    let arabic = Localizer::new(Lang::Ar);
    for key in [
        "NextPrayer",
        "Prayer_Fajr",
        "Prayer_Dhuhr",
        "SettingsTitle",
        "OnboardingTitle",
        "NotificationBody",
        "TrayExit",
        "ErrNoInternet",
    ] {
        let en = english.text(key);
        let ar = arabic.text(key);
        assert_ne!(en, ar, "key '{key}' did not change");
        assert!(
            ar.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)),
            "key '{key}' has no Arabic characters: {ar}"
        );
    }
}

#[test]
fn all_prayer_names_methods_and_error_keys_are_localized() {
    let english = Localizer::new(Lang::En);
    let arabic = Localizer::new(Lang::Ar);
    let mut required: Vec<String> = Vec::new();
    for prayer in PrayerName::ALL {
        required.push(format!("Prayer_{}", prayer.as_str()));
    }
    for method in CalculationMethod::ALL {
        required.push(format!("Method_{}", method.as_str()));
    }
    for rule in HighLatitudeRule::ALL {
        required.push(format!("HighLat_{}", rule.as_str()));
    }
    for key in [
        "ErrNoInternet",
        "ErrApiTimeout",
        "ErrApiInvalidResponse",
        "ErrMissingCoordinates",
        "ErrInvalidTimezone",
        "ErrCalculationFailed",
        "ErrUnknown",
        "Source_OnlineProvider",
        "Source_OfflineCalculation",
        "Source_DailyCache",
        "SourceFromCache",
        "LocationNotFound",
        "LocationRequired",
        "ManualLocationInvalid",
        "CustomSoundNotFound",
        "SoundPlaybackFailed",
        "InvalidAudioFile",
        "StartupEntryFailed",
        "SettingsCorrupted",
        "InvalidAdjustment",
    ] {
        required.push(key.to_string());
    }
    for key in &required {
        assert!(english.has_key(key), "missing key {key}");
        assert!(arabic.has_key(key), "missing Arabic key {key}");
    }
}

#[test]
fn format_inserts_arguments_with_culture() {
    let english = Localizer::new(Lang::En);
    let arabic = Localizer::new(Lang::Ar);
    assert_eq!(
        english.format("NotificationBody", &["Dhuhr"]),
        "It is time for Dhuhr prayer."
    );
    assert_eq!(
        arabic.format("NotificationBody", &["الظهر"]),
        "حان وقت صلاة الظهر."
    );
    assert_eq!(
        arabic.format("NotificationBody", &["الظهر"]),
        "حان وقت صلاة الظهر."
    );
}

#[test]
fn missing_keys_fall_back_to_the_key_and_language_switches_live() {
    let mut localizer = Localizer::new(Lang::En);
    assert_eq!(localizer.text("NoSuchKey"), "NoSuchKey");
    assert!(!localizer.is_rtl());
    let generation = localizer.generation();
    assert!(localizer.set_language(Lang::Ar));
    assert!(localizer.is_rtl());
    assert_eq!(localizer.language(), Lang::Ar);
    assert_eq!(localizer.generation(), generation + 1);
    assert!(!localizer.set_language(Lang::Ar));
    assert_eq!(localizer.generation(), generation + 1);
    assert_ne!(localizer.text("SettingsTitle"), "Settings");
}
