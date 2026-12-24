//! Domain enumerations shared by the calculation, settings and scheduling layers.
//!
//! Variant names match the C# enums verbatim so `settings.json` stays byte-compatible with the
//! original application when serialized by `serde`.

use serde::{Deserialize, Serialize};

/// UI language. Stored in settings as `"en"` or `"ar"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    En,
    Ar,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ar => "ar",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "en" => Some(Lang::En),
            "ar" => Some(Lang::Ar),
            _ => None,
        }
    }

    pub fn is_rtl(self) -> bool {
        matches!(self, Lang::Ar)
    }
}

/// Prayer names. Sunrise is shown in the schedule but is not an obligatory prayer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PrayerName {
    Fajr,
    Sunrise,
    Dhuhr,
    Asr,
    Maghrib,
    Isha,
}

impl PrayerName {
    pub const ALL: [PrayerName; 6] = [
        PrayerName::Fajr,
        PrayerName::Sunrise,
        PrayerName::Dhuhr,
        PrayerName::Asr,
        PrayerName::Maghrib,
        PrayerName::Isha,
    ];

    /// The five obligatory prayers, in display/scheduling order. Sunrise is excluded.
    pub const OBLIGATORY: [PrayerName; 5] = [
        PrayerName::Fajr,
        PrayerName::Dhuhr,
        PrayerName::Asr,
        PrayerName::Maghrib,
        PrayerName::Isha,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            PrayerName::Fajr => "Fajr",
            PrayerName::Sunrise => "Sunrise",
            PrayerName::Dhuhr => "Dhuhr",
            PrayerName::Asr => "Asr",
            PrayerName::Maghrib => "Maghrib",
            PrayerName::Isha => "Isha",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == text)
    }

    pub const fn index(self) -> usize {
        match self {
            PrayerName::Fajr => 0,
            PrayerName::Sunrise => 1,
            PrayerName::Dhuhr => 2,
            PrayerName::Asr => 3,
            PrayerName::Maghrib => 4,
            PrayerName::Isha => 5,
        }
    }

    pub fn localization_key(self) -> String {
        format!("Prayer_{}", self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CalculationMethod {
    #[default]
    MuslimWorldLeague,
    Egyptian,
    Karachi,
    UmmAlQura,
    Isna,
    Gulf,
    Kuwait,
    Qatar,
    Singapore,
    Turkey,
    France,
    Dubai,
    Jakim,
    Tunisia,
    Algeria,
    Indonesia,
    Morocco,
    Jordan,
    Portugal,
}

impl CalculationMethod {
    pub const ALL: [CalculationMethod; 19] = [
        CalculationMethod::MuslimWorldLeague,
        CalculationMethod::Egyptian,
        CalculationMethod::Karachi,
        CalculationMethod::UmmAlQura,
        CalculationMethod::Isna,
        CalculationMethod::Gulf,
        CalculationMethod::Kuwait,
        CalculationMethod::Qatar,
        CalculationMethod::Singapore,
        CalculationMethod::Turkey,
        CalculationMethod::France,
        CalculationMethod::Dubai,
        CalculationMethod::Jakim,
        CalculationMethod::Tunisia,
        CalculationMethod::Algeria,
        CalculationMethod::Indonesia,
        CalculationMethod::Morocco,
        CalculationMethod::Jordan,
        CalculationMethod::Portugal,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            CalculationMethod::MuslimWorldLeague => "MuslimWorldLeague",
            CalculationMethod::Egyptian => "Egyptian",
            CalculationMethod::Karachi => "Karachi",
            CalculationMethod::UmmAlQura => "UmmAlQura",
            CalculationMethod::Isna => "Isna",
            CalculationMethod::Gulf => "Gulf",
            CalculationMethod::Kuwait => "Kuwait",
            CalculationMethod::Qatar => "Qatar",
            CalculationMethod::Singapore => "Singapore",
            CalculationMethod::Turkey => "Turkey",
            CalculationMethod::France => "France",
            CalculationMethod::Dubai => "Dubai",
            CalculationMethod::Jakim => "Jakim",
            CalculationMethod::Tunisia => "Tunisia",
            CalculationMethod::Algeria => "Algeria",
            CalculationMethod::Indonesia => "Indonesia",
            CalculationMethod::Morocco => "Morocco",
            CalculationMethod::Jordan => "Jordan",
            CalculationMethod::Portugal => "Portugal",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.as_str() == text)
    }

    /// Integer discriminant order, matching the C# enum order.
    pub const fn index(self) -> usize {
        match self {
            CalculationMethod::MuslimWorldLeague => 0,
            CalculationMethod::Egyptian => 1,
            CalculationMethod::Karachi => 2,
            CalculationMethod::UmmAlQura => 3,
            CalculationMethod::Isna => 4,
            CalculationMethod::Gulf => 5,
            CalculationMethod::Kuwait => 6,
            CalculationMethod::Qatar => 7,
            CalculationMethod::Singapore => 8,
            CalculationMethod::Turkey => 9,
            CalculationMethod::France => 10,
            CalculationMethod::Dubai => 11,
            CalculationMethod::Jakim => 12,
            CalculationMethod::Tunisia => 13,
            CalculationMethod::Algeria => 14,
            CalculationMethod::Indonesia => 15,
            CalculationMethod::Morocco => 16,
            CalculationMethod::Jordan => 17,
            CalculationMethod::Portugal => 18,
        }
    }

    pub fn localization_key(self) -> String {
        format!("Method_{}", self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AsrSchool {
    #[default]
    Standard,
    Hanafi,
}

impl AsrSchool {
    pub const ALL: [AsrSchool; 2] = [AsrSchool::Standard, AsrSchool::Hanafi];

    pub const fn as_str(self) -> &'static str {
        match self {
            AsrSchool::Standard => "Standard",
            AsrSchool::Hanafi => "Hanafi",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum HighLatitudeRule {
    #[default]
    None,
    MiddleOfNight,
    OneSeventh,
    AngleBased,
}

impl HighLatitudeRule {
    pub const ALL: [HighLatitudeRule; 4] = [
        HighLatitudeRule::None,
        HighLatitudeRule::MiddleOfNight,
        HighLatitudeRule::OneSeventh,
        HighLatitudeRule::AngleBased,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            HighLatitudeRule::None => "None",
            HighLatitudeRule::MiddleOfNight => "MiddleOfNight",
            HighLatitudeRule::OneSeventh => "OneSeventh",
            HighLatitudeRule::AngleBased => "AngleBased",
        }
    }

    /// AlAdhan `latitudeAdjustmentMethod` value (the C# enum cast).
    pub const fn aladhan_id(self) -> u8 {
        match self {
            HighLatitudeRule::None => 0,
            HighLatitudeRule::MiddleOfNight => 1,
            HighLatitudeRule::OneSeventh => 2,
            HighLatitudeRule::AngleBased => 3,
        }
    }

    pub fn localization_key(self) -> String {
        format!("HighLat_{}", self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TimeFormatPreference {
    #[default]
    System,
    TwelveHour,
    TwentyFourHour,
}

impl TimeFormatPreference {
    pub const ALL: [TimeFormatPreference; 3] = [
        TimeFormatPreference::System,
        TimeFormatPreference::TwelveHour,
        TimeFormatPreference::TwentyFourHour,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            TimeFormatPreference::System => "System",
            TimeFormatPreference::TwelveHour => "TwelveHour",
            TimeFormatPreference::TwentyFourHour => "TwentyFourHour",
        }
    }

    pub fn localization_key(self) -> String {
        format!("TimeFormat_{}", self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum NextPrayerDisplay {
    #[default]
    Countdown,
    PrayerTime,
}

impl NextPrayerDisplay {
    pub const ALL: [NextPrayerDisplay; 2] =
        [NextPrayerDisplay::Countdown, NextPrayerDisplay::PrayerTime];

    pub const fn as_str(self) -> &'static str {
        match self {
            NextPrayerDisplay::Countdown => "Countdown",
            NextPrayerDisplay::PrayerTime => "PrayerTime",
        }
    }

    pub fn localization_key(self) -> String {
        format!("Display_{}", self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SoundChoice {
    #[default]
    BuiltInChime,
    /// Legacy: the removed built-in adhan. Kept so old `settings.json` files load; normalized to the chime.
    BuiltInAdhan,
    Custom,
}

impl SoundChoice {
    pub const ALL: [SoundChoice; 3] = [
        SoundChoice::BuiltInChime,
        SoundChoice::BuiltInAdhan,
        SoundChoice::Custom,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            SoundChoice::BuiltInChime => "BuiltInChime",
            SoundChoice::BuiltInAdhan => "BuiltInAdhan",
            SoundChoice::Custom => "Custom",
        }
    }
}

/// Look of the taskbar widget and its popup.
///
/// Only the Windows 11 look is drawn now. `Islamic` is kept so an older `settings.json` that
/// selected it still loads; normalization turns it into `Windows11`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TaskbarWidgetStyle {
    /// Legacy value (the removed green-and-gold design).
    Islamic,
    /// Flat Windows 11 look that follows the system light/dark mode and accent colour.
    #[default]
    Windows11,
}

impl TaskbarWidgetStyle {
    pub const fn as_str(self) -> &'static str {
        match self {
            TaskbarWidgetStyle::Islamic => "Islamic",
            TaskbarWidgetStyle::Windows11 => "Windows11",
        }
    }
}

/// Which side of the taskbar the widget sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TaskbarSide {
    /// In the first free gap from the left edge of the taskbar.
    Left,
    /// In the free gap closest to the middle of the taskbar (the default).
    #[default]
    Center,
    /// Immediately left of the notification area (system tray), i.e. the right side.
    Right,
}

impl TaskbarSide {
    pub const ALL: [TaskbarSide; 3] = [TaskbarSide::Left, TaskbarSide::Center, TaskbarSide::Right];

    pub const fn as_str(self) -> &'static str {
        match self {
            TaskbarSide::Left => "Left",
            TaskbarSide::Center => "Center",
            TaskbarSide::Right => "Right",
        }
    }

    pub fn localization_key(self) -> String {
        format!("TaskbarSide_{}", self.as_str())
    }
}

/// Preferred slot for the taskbar-hosted prayer widget. Legacy values are kept for migration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TaskbarStripPlacement {
    BeforeTrayIcons,
    AboveTaskbar,
    Custom,
    Automatic,
    #[default]
    LeftEdge,
    Center,
}

impl TaskbarStripPlacement {
    pub const fn as_str(self) -> &'static str {
        match self {
            TaskbarStripPlacement::BeforeTrayIcons => "BeforeTrayIcons",
            TaskbarStripPlacement::AboveTaskbar => "AboveTaskbar",
            TaskbarStripPlacement::Custom => "Custom",
            TaskbarStripPlacement::Automatic => "Automatic",
            TaskbarStripPlacement::LeftEdge => "LeftEdge",
            TaskbarStripPlacement::Center => "Center",
        }
    }
}

/// How digits are drawn in prayer times, countdowns and calendar dates. Persisted in settings
/// by variant name; any actual conversion happens at display time only, never in stored times.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum NumeralStyle {
    #[default]
    Western,
    EasternArabic,
}

impl NumeralStyle {
    pub const ALL: [NumeralStyle; 2] = [NumeralStyle::Western, NumeralStyle::EasternArabic];

    pub const fn as_str(self) -> &'static str {
        match self {
            NumeralStyle::Western => "Western",
            NumeralStyle::EasternArabic => "EasternArabic",
        }
    }

    pub fn localization_key(self) -> String {
        format!("NumeralStyle_{}", self.as_str())
    }
}

/// First day of the week in calendar views.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum WeekStartsOn {
    #[default]
    Monday,
    Sunday,
    Saturday,
}

impl WeekStartsOn {
    pub const ALL: [WeekStartsOn; 3] = [
        WeekStartsOn::Monday,
        WeekStartsOn::Sunday,
        WeekStartsOn::Saturday,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            WeekStartsOn::Monday => "Monday",
            WeekStartsOn::Sunday => "Sunday",
            WeekStartsOn::Saturday => "Saturday",
        }
    }

    pub fn localization_key(self) -> String {
        format!("WeekStart_{}", self.as_str())
    }

    /// Position of the first weekday counted from Monday (Monday = 0).
    pub const fn first_weekday(self) -> usize {
        match self {
            WeekStartsOn::Monday => 0,
            WeekStartsOn::Sunday => 6,
            WeekStartsOn::Saturday => 5,
        }
    }
}

/// Which parts of the next prayer the taskbar widget shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TaskbarTemplate {
    /// Prayer glyph, prayer name and countdown/time (the default Windows 11 layout).
    #[default]
    Full,
    /// Prayer glyph and countdown/time only, for narrow taskbar space.
    Compact,
    /// Prayer name and countdown/time without the glyph.
    TextOnly,
}

impl TaskbarTemplate {
    pub const ALL: [TaskbarTemplate; 3] = [
        TaskbarTemplate::Full,
        TaskbarTemplate::Compact,
        TaskbarTemplate::TextOnly,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            TaskbarTemplate::Full => "Full",
            TaskbarTemplate::Compact => "Compact",
            TaskbarTemplate::TextOnly => "TextOnly",
        }
    }

    pub fn localization_key(self) -> String {
        format!("TaskbarTemplate_{}", self.as_str())
    }
}

/// What a primary (left) click on the taskbar widget does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TaskbarClickAction {
    /// Open or close the prayer flyout above the widget.
    #[default]
    Popup,
    /// Open the main schedule window.
    Schedule,
    /// Refresh prayer times now.
    Refresh,
}

impl TaskbarClickAction {
    pub const ALL: [TaskbarClickAction; 3] = [
        TaskbarClickAction::Popup,
        TaskbarClickAction::Schedule,
        TaskbarClickAction::Refresh,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            TaskbarClickAction::Popup => "Popup",
            TaskbarClickAction::Schedule => "Schedule",
            TaskbarClickAction::Refresh => "Refresh",
        }
    }

    pub fn localization_key(self) -> String {
        format!("TaskbarClick_{}", self.as_str())
    }
}

/// Where base prayer times came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScheduleOrigin {
    OnlineProvider,
    OfflineCalculation,
}

impl ScheduleOrigin {
    pub const fn as_str(self) -> &'static str {
        match self {
            ScheduleOrigin::OnlineProvider => "OnlineProvider",
            ScheduleOrigin::OfflineCalculation => "OfflineCalculation",
        }
    }
}

/// A resolved or manually entered location.
#[derive(Clone, Debug, PartialEq)]
pub struct LocationSelection {
    pub country: String,
    pub city: String,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: String,
}
