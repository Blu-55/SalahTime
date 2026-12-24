//! `AppSettings` and `PrayerAdjustments` with JSON compatibility for the original `settings.json`.
//!
//! Deserialization is deliberately lenient in the same places as the original
//! `System.Text.Json` configuration: property names are case-insensitive, missing properties keep
//! their defaults, `null` is accepted for nullable/string fields, and enums accept both their
//! string names and integer values. A wrong JSON type, an unknown enum string, or a non-object
//! root is an error (the caller then backs the file up as corrupt).

use prayer_engine::{
    AsrSchool, CalculationMethod, HighLatitudeRule, NextPrayerDisplay, NumeralStyle, SoundChoice,
    TaskbarClickAction, TaskbarSide, TaskbarStripPlacement, TaskbarTemplate, TaskbarWidgetStyle,
    TimeFormatPreference, WeekStartsOn,
};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::theme::ThemeCatalog;

pub const CURRENT_SCHEMA_VERSION: i32 = 8;

/// Per-prayer minute adjustments applied at scheduling time.
#[allow(non_snake_case)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Default)]
pub struct PrayerAdjustments {
    pub Fajr: i32,
    pub Dhuhr: i32,
    pub Asr: i32,
    pub Maghrib: i32,
    pub Isha: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrayerAdjustmentsError(pub String);

impl PrayerAdjustments {
    pub const ADJUSTABLE_PRAYERS: [prayer_engine::PrayerName; 5] =
        prayer_engine::PrayerName::OBLIGATORY;

    pub fn get(&self, prayer: prayer_engine::PrayerName) -> i32 {
        use prayer_engine::PrayerName;
        match prayer {
            PrayerName::Fajr => self.Fajr,
            PrayerName::Dhuhr => self.Dhuhr,
            PrayerName::Asr => self.Asr,
            PrayerName::Maghrib => self.Maghrib,
            PrayerName::Isha => self.Isha,
            PrayerName::Sunrise => 0,
        }
    }

    pub fn set(&mut self, prayer: prayer_engine::PrayerName, value: i32) {
        use prayer_engine::PrayerName;
        match prayer {
            PrayerName::Fajr => self.Fajr = value,
            PrayerName::Dhuhr => self.Dhuhr = value,
            PrayerName::Asr => self.Asr = value,
            PrayerName::Maghrib => self.Maghrib = value,
            PrayerName::Isha => self.Isha = value,
            PrayerName::Sunrise => {}
        }
    }

    pub fn parse(value: &Value) -> Result<Self, PrayerAdjustmentsError> {
        if value.is_null() {
            return Ok(Self::default());
        }
        let Value::Object(map) = value else {
            return Err(PrayerAdjustmentsError(
                "Adjustments must be an object or null".into(),
            ));
        };
        let mut result = Self::default();
        if let Some(v) = get_ci(map, "Fajr") {
            result.Fajr = parse_i32(v, "Fajr")?;
        }
        if let Some(v) = get_ci(map, "Dhuhr") {
            result.Dhuhr = parse_i32(v, "Dhuhr")?;
        }
        if let Some(v) = get_ci(map, "Asr") {
            result.Asr = parse_i32(v, "Asr")?;
        }
        if let Some(v) = get_ci(map, "Maghrib") {
            result.Maghrib = parse_i32(v, "Maghrib")?;
        }
        if let Some(v) = get_ci(map, "Isha") {
            result.Isha = parse_i32(v, "Isha")?;
        }
        Ok(result)
    }
}

/// Per-prayer on/off switches (for example which prayers alert, or which play a sound).
#[allow(non_snake_case)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PrayerToggles {
    pub Fajr: bool,
    pub Dhuhr: bool,
    pub Asr: bool,
    pub Maghrib: bool,
    pub Isha: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrayerTogglesError(pub String);

impl Default for PrayerToggles {
    /// Every prayer enabled: the shipped behaviour before per-prayer switches existed.
    fn default() -> Self {
        Self::all(true)
    }
}

impl PrayerToggles {
    pub const PRAYERS: [prayer_engine::PrayerName; 5] = prayer_engine::PrayerName::OBLIGATORY;

    pub fn all(enabled: bool) -> Self {
        Self {
            Fajr: enabled,
            Dhuhr: enabled,
            Asr: enabled,
            Maghrib: enabled,
            Isha: enabled,
        }
    }

    pub fn get(&self, prayer: prayer_engine::PrayerName) -> bool {
        use prayer_engine::PrayerName;
        match prayer {
            PrayerName::Fajr => self.Fajr,
            PrayerName::Dhuhr => self.Dhuhr,
            PrayerName::Asr => self.Asr,
            PrayerName::Maghrib => self.Maghrib,
            PrayerName::Isha => self.Isha,
            PrayerName::Sunrise => false,
        }
    }

    pub fn set(&mut self, prayer: prayer_engine::PrayerName, value: bool) {
        use prayer_engine::PrayerName;
        match prayer {
            PrayerName::Fajr => self.Fajr = value,
            PrayerName::Dhuhr => self.Dhuhr = value,
            PrayerName::Asr => self.Asr = value,
            PrayerName::Maghrib => self.Maghrib = value,
            PrayerName::Isha => self.Isha = value,
            PrayerName::Sunrise => {}
        }
    }

    /// True when at least one prayer is enabled.
    pub fn any(&self) -> bool {
        Self::PRAYERS.into_iter().any(|prayer| self.get(prayer))
    }

    pub fn parse(value: &Value) -> Result<Self, PrayerTogglesError> {
        if value.is_null() {
            return Ok(Self::default());
        }
        let Value::Object(map) = value else {
            return Err(PrayerTogglesError(
                "Prayer toggles must be an object or null".into(),
            ));
        };
        let mut result = Self::default();
        for (name, prayer) in [
            ("Fajr", prayer_engine::PrayerName::Fajr),
            ("Dhuhr", prayer_engine::PrayerName::Dhuhr),
            ("Asr", prayer_engine::PrayerName::Asr),
            ("Maghrib", prayer_engine::PrayerName::Maghrib),
            ("Isha", prayer_engine::PrayerName::Isha),
        ] {
            if let Some(v) = get_ci(map, name) {
                let Value::Bool(enabled) = v else {
                    return Err(PrayerTogglesError(format!("{name} must be a boolean")));
                };
                result.set(prayer, *enabled);
            }
        }
        Ok(result)
    }
}

/// Permanent user configuration stored in `settings.json`.
#[allow(non_snake_case)]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AppSettings {
    pub SchemaVersion: i32,
    pub Language: String,
    pub Country: String,
    pub City: String,
    pub Latitude: Option<f64>,
    pub Longitude: Option<f64>,
    pub Timezone: String,
    pub Method: CalculationMethod,
    pub AsrSchool: AsrSchool,
    pub HighLatitudeRule: HighLatitudeRule,
    pub Adjustments: PrayerAdjustments,
    pub StartWithWindows: bool,
    pub StartMinimized: bool,
    pub ShowInTaskbar: bool,
    pub TimeFormat: TimeFormatPreference,
    pub NextPrayerDisplay: NextPrayerDisplay,
    pub ShowTaskbarStrip: bool,
    pub TaskbarStripPlacement: TaskbarStripPlacement,
    pub TaskbarStripLeft: Option<f64>,
    pub TaskbarStripTop: Option<f64>,
    pub NotificationsEnabled: bool,
    pub PreNotificationEnabled: bool,
    /// Legacy master switch for the prayer-time alert; superseded by `AlertPrayers` (kept so
    /// old settings.json values still migrate).
    pub PrayerTimeNotificationEnabled: bool,
    /// Which prayers raise the prayer-time alert.
    pub AlertPrayers: PrayerToggles,
    /// Which prayers play the alert sound at the prayer time.
    pub SoundPrayers: PrayerToggles,
    /// Play the alert sound for the pre-prayer reminder too.
    pub PrePrayerSound: bool,
    /// Play the alert sound for the after-prayer reminder too.
    pub AfterPrayerSound: bool,
    pub AfterNotificationEnabled: bool,
    pub AfterNotificationMinutes: i32,
    pub SoundEnabled: bool,
    pub SoundChoice: SoundChoice,
    pub CustomSoundFile: Option<String>,
    pub Volume: f64,
    pub ReminderMinutes: i32,
    /// Strict Offline Mode: block every outbound network request in the app.
    pub StrictOfflineMode: bool,
    pub Theme: String,
    pub AccentColor: String,
    pub RoundedCorners: bool,
    /// Draw card surfaces behind content. Off shows the patterned background instead.
    pub ShowCards: bool,
    pub TaskbarStyle: TaskbarWidgetStyle,
    pub TaskbarSide: TaskbarSide,
    /// How digits are displayed (Western or Eastern Arabic). Display only.
    pub NumeralStyle: NumeralStyle,
    /// First day of the week in calendar views.
    pub WeekStartsOn: WeekStartsOn,
    /// High-contrast palette and stronger outlines for low-vision use.
    pub HighContrast: bool,
    /// Which parts of the next prayer the taskbar widget shows.
    pub TaskbarTemplate: TaskbarTemplate,
    /// Action performed by a primary click on the taskbar widget.
    pub TaskbarClickAction: TaskbarClickAction,
    pub IsConfigured: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            SchemaVersion: CURRENT_SCHEMA_VERSION,
            Language: "en".into(),
            Country: String::new(),
            City: String::new(),
            Latitude: None,
            Longitude: None,
            Timezone: String::new(),
            Method: CalculationMethod::MuslimWorldLeague,
            AsrSchool: AsrSchool::Standard,
            HighLatitudeRule: HighLatitudeRule::None,
            Adjustments: PrayerAdjustments::default(),
            StartWithWindows: true,
            StartMinimized: true,
            ShowInTaskbar: false,
            TimeFormat: TimeFormatPreference::System,
            NextPrayerDisplay: NextPrayerDisplay::Countdown,
            ShowTaskbarStrip: true,
            TaskbarStripPlacement: TaskbarStripPlacement::LeftEdge,
            TaskbarStripLeft: None,
            TaskbarStripTop: None,
            NotificationsEnabled: true,
            PreNotificationEnabled: true,
            PrayerTimeNotificationEnabled: true,
            AlertPrayers: PrayerToggles::default(),
            SoundPrayers: PrayerToggles::default(),
            PrePrayerSound: false,
            AfterPrayerSound: false,
            AfterNotificationEnabled: false,
            AfterNotificationMinutes: 10,
            SoundEnabled: true,
            SoundChoice: SoundChoice::BuiltInChime,
            CustomSoundFile: None,
            Volume: 0.8,
            ReminderMinutes: 0,
            StrictOfflineMode: false,
            Theme: ThemeCatalog::DEFAULT_THEME.into(),
            AccentColor: ThemeCatalog::DEFAULT_ACCENT.into(),
            RoundedCorners: true,
            ShowCards: true,
            TaskbarStyle: TaskbarWidgetStyle::Windows11,
            TaskbarSide: TaskbarSide::Center,
            NumeralStyle: NumeralStyle::Western,
            WeekStartsOn: WeekStartsOn::Monday,
            HighContrast: false,
            TaskbarTemplate: TaskbarTemplate::Full,
            TaskbarClickAction: TaskbarClickAction::Popup,
            IsConfigured: false,
        }
    }
}

impl AppSettings {
    pub const fn current_schema_version() -> i32 {
        CURRENT_SCHEMA_VERSION
    }

    pub fn has_valid_coordinates(&self) -> bool {
        matches!((self.Latitude, self.Longitude), (Some(lat), Some(lon))
            if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon))
    }

    pub fn language(&self) -> prayer_engine::Lang {
        prayer_engine::Lang::from_code(&self.Language).unwrap_or(prayer_engine::Lang::En)
    }

    /// Parses one JSON value into `AppSettings` with the original serializer's leniency.
    pub fn from_json_value(value: &Value) -> Result<Self, String> {
        let Value::Object(map) = value else {
            return Err("settings root must be a JSON object".into());
        };
        let d = Self::default();
        Ok(Self {
            SchemaVersion: opt_parse(map, "SchemaVersion", d.SchemaVersion)?,
            Language: opt_string(map, "Language").unwrap_or(d.Language),
            Country: opt_string(map, "Country").unwrap_or(d.Country),
            City: opt_string(map, "City").unwrap_or(d.City),
            Latitude: opt_opt_f64(map, "Latitude")?,
            Longitude: opt_opt_f64(map, "Longitude")?,
            Timezone: opt_string(map, "Timezone").unwrap_or(d.Timezone),
            Method: opt_enum(map, "Method", d.Method, parse_method, method_from_int)?,
            AsrSchool: opt_enum(
                map,
                "AsrSchool",
                d.AsrSchool,
                parse_asr_school,
                asr_school_from_int,
            )?,
            HighLatitudeRule: opt_enum(
                map,
                "HighLatitudeRule",
                d.HighLatitudeRule,
                parse_high_lat,
                high_lat_from_int,
            )?,
            Adjustments: match get_ci(map, "Adjustments") {
                Some(v) => PrayerAdjustments::parse(v).map_err(|e| e.0)?,
                None => d.Adjustments,
            },
            StartWithWindows: opt_parse(map, "StartWithWindows", d.StartWithWindows)?,
            StartMinimized: opt_parse(map, "StartMinimized", d.StartMinimized)?,
            ShowInTaskbar: opt_parse(map, "ShowInTaskbar", d.ShowInTaskbar)?,
            TimeFormat: opt_enum(
                map,
                "TimeFormat",
                d.TimeFormat,
                parse_time_format,
                time_format_from_int,
            )?,
            NextPrayerDisplay: opt_enum(
                map,
                "NextPrayerDisplay",
                d.NextPrayerDisplay,
                parse_display,
                display_from_int,
            )?,
            ShowTaskbarStrip: opt_parse(map, "ShowTaskbarStrip", d.ShowTaskbarStrip)?,
            TaskbarStripPlacement: opt_enum(
                map,
                "TaskbarStripPlacement",
                d.TaskbarStripPlacement,
                parse_strip_placement,
                strip_placement_from_int,
            )?,
            TaskbarStripLeft: opt_opt_f64(map, "TaskbarStripLeft")?,
            TaskbarStripTop: opt_opt_f64(map, "TaskbarStripTop")?,
            NotificationsEnabled: opt_parse(map, "NotificationsEnabled", d.NotificationsEnabled)?,
            PreNotificationEnabled: opt_parse(
                map,
                "PreNotificationEnabled",
                d.PreNotificationEnabled,
            )?,
            PrayerTimeNotificationEnabled: opt_parse(
                map,
                "PrayerTimeNotificationEnabled",
                d.PrayerTimeNotificationEnabled,
            )?,
            AlertPrayers: match get_ci(map, "AlertPrayers") {
                Some(v) => PrayerToggles::parse(v).map_err(|e| e.0)?,
                None => d.AlertPrayers,
            },
            SoundPrayers: match get_ci(map, "SoundPrayers") {
                Some(v) => PrayerToggles::parse(v).map_err(|e| e.0)?,
                None => d.SoundPrayers,
            },
            PrePrayerSound: opt_parse(map, "PrePrayerSound", d.PrePrayerSound)?,
            AfterPrayerSound: opt_parse(map, "AfterPrayerSound", d.AfterPrayerSound)?,
            AfterNotificationEnabled: opt_parse(
                map,
                "AfterNotificationEnabled",
                d.AfterNotificationEnabled,
            )?,
            AfterNotificationMinutes: opt_parse(
                map,
                "AfterNotificationMinutes",
                d.AfterNotificationMinutes,
            )?,
            SoundEnabled: opt_parse(map, "SoundEnabled", d.SoundEnabled)?,
            SoundChoice: opt_enum(
                map,
                "SoundChoice",
                d.SoundChoice,
                parse_sound_choice,
                sound_choice_from_int,
            )?,
            CustomSoundFile: opt_string(map, "CustomSoundFile"),
            Volume: opt_parse(map, "Volume", d.Volume)?,
            ReminderMinutes: opt_parse(map, "ReminderMinutes", d.ReminderMinutes)?,
            StrictOfflineMode: opt_parse(map, "StrictOfflineMode", d.StrictOfflineMode)?,
            Theme: opt_string(map, "Theme").unwrap_or(d.Theme),
            AccentColor: opt_string(map, "AccentColor").unwrap_or(d.AccentColor),
            RoundedCorners: opt_parse(map, "RoundedCorners", d.RoundedCorners)?,
            ShowCards: opt_parse(map, "ShowCards", d.ShowCards)?,
            TaskbarStyle: opt_enum(
                map,
                "TaskbarStyle",
                d.TaskbarStyle,
                parse_taskbar_style,
                taskbar_style_from_int,
            )?,
            TaskbarSide: opt_enum(
                map,
                "TaskbarSide",
                d.TaskbarSide,
                parse_taskbar_side,
                taskbar_side_from_int,
            )?,
            NumeralStyle: opt_enum(
                map,
                "NumeralStyle",
                d.NumeralStyle,
                parse_numeral_style,
                numeral_style_from_int,
            )?,
            WeekStartsOn: opt_enum(
                map,
                "WeekStartsOn",
                d.WeekStartsOn,
                parse_week_starts_on,
                week_starts_on_from_int,
            )?,
            HighContrast: opt_parse(map, "HighContrast", d.HighContrast)?,
            TaskbarTemplate: opt_enum(
                map,
                "TaskbarTemplate",
                d.TaskbarTemplate,
                parse_taskbar_template,
                taskbar_template_from_int,
            )?,
            TaskbarClickAction: opt_enum(
                map,
                "TaskbarClickAction",
                d.TaskbarClickAction,
                parse_taskbar_click_action,
                taskbar_click_action_from_int,
            )?,
            IsConfigured: opt_parse(map, "IsConfigured", d.IsConfigured)?,
        })
    }
}

// ---------------------------------------------------------------------------
// Lenient JSON helpers
// ---------------------------------------------------------------------------

/// Case-insensitive property lookup (the original uses `PropertyNameCaseInsensitive = true`).
pub(crate) fn get_ci<'a>(map: &'a Map<String, Value>, name: &str) -> Option<&'a Value> {
    // Exact match first (the common case), then a case-insensitive scan.
    if let Some(v) = map.get(name) {
        return Some(v);
    }
    map.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v)
}

pub(crate) fn parse_i32(value: &Value, name: &str) -> Result<i32, PrayerAdjustmentsError> {
    let Value::Number(n) = value else {
        return Err(PrayerAdjustmentsError(format!("{name} must be a number")));
    };
    n.as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| PrayerAdjustmentsError(format!("{name} is out of range")))
}

fn opt_parse<T: serde::de::DeserializeOwned>(
    map: &Map<String, Value>,
    name: &str,
    default: T,
) -> Result<T, String> {
    match get_ci(map, name) {
        None => Ok(default),
        Some(Value::Null) => Err(format!("{name} must not be null")),
        Some(v) => serde_json::from_value::<T>(v.clone()).map_err(|e| format!("{name}: {e}")),
    }
}

fn opt_opt_f64(map: &Map<String, Value>, name: &str) -> Result<Option<f64>, String> {
    match get_ci(map, name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("{name} must be a number")),
        Some(_) => Err(format!("{name} must be a number or null")),
    }
}

/// String property: missing → `None`; JSON `null` → empty string (the original leaves the string
/// `null`, which `Normalize` treats as empty).
fn opt_string(map: &Map<String, Value>, name: &str) -> Option<String> {
    match get_ci(map, name) {
        None => None,
        Some(Value::Null) => Some(String::new()),
        Some(Value::String(s)) => Some(s.clone()),
        // Wrong type: the caller will receive an empty string, then normalization repairs it.
        Some(_) => Some(String::new()),
    }
}

fn opt_enum<T: Copy>(
    map: &Map<String, Value>,
    name: &str,
    default: T,
    parse_string: fn(&str) -> Option<T>,
    from_int: fn(i64) -> T,
) -> Result<T, String> {
    match get_ci(map, name) {
        None => Ok(default),
        Some(Value::String(s)) => {
            parse_string(s).ok_or_else(|| format!("{name}: unknown value '{s}'"))
        }
        Some(Value::Number(n)) => n
            .as_i64()
            .map(from_int)
            .ok_or_else(|| format!("{name}: invalid enum value")),
        Some(_) => Err(format!("{name} must be a string or integer")),
    }
}

fn parse_method(s: &str) -> Option<CalculationMethod> {
    CalculationMethod::parse(s)
}

fn method_from_int(i: i64) -> CalculationMethod {
    CalculationMethod::ALL
        .into_iter()
        .find(|m| m.index() as i64 == i)
        .unwrap_or_default()
}

fn parse_asr_school(s: &str) -> Option<AsrSchool> {
    match s {
        "Standard" => Some(AsrSchool::Standard),
        "Hanafi" => Some(AsrSchool::Hanafi),
        _ => None,
    }
}

fn asr_school_from_int(i: i64) -> AsrSchool {
    match i {
        1 => AsrSchool::Hanafi,
        _ => AsrSchool::Standard,
    }
}

fn parse_high_lat(s: &str) -> Option<HighLatitudeRule> {
    HighLatitudeRule::ALL.into_iter().find(|r| r.as_str() == s)
}

fn high_lat_from_int(i: i64) -> HighLatitudeRule {
    HighLatitudeRule::ALL
        .into_iter()
        .find(|r| i64::from(r.aladhan_id()) == i)
        .unwrap_or_default()
}

fn parse_time_format(s: &str) -> Option<TimeFormatPreference> {
    TimeFormatPreference::ALL
        .into_iter()
        .find(|r| r.as_str() == s)
}

fn time_format_from_int(i: i64) -> TimeFormatPreference {
    match i {
        1 => TimeFormatPreference::TwelveHour,
        2 => TimeFormatPreference::TwentyFourHour,
        _ => TimeFormatPreference::System,
    }
}

fn parse_display(s: &str) -> Option<NextPrayerDisplay> {
    match s {
        "Countdown" => Some(NextPrayerDisplay::Countdown),
        "PrayerTime" => Some(NextPrayerDisplay::PrayerTime),
        _ => None,
    }
}

fn display_from_int(i: i64) -> NextPrayerDisplay {
    match i {
        1 => NextPrayerDisplay::PrayerTime,
        _ => NextPrayerDisplay::Countdown,
    }
}

fn parse_sound_choice(s: &str) -> Option<SoundChoice> {
    SoundChoice::ALL.into_iter().find(|r| r.as_str() == s)
}

fn sound_choice_from_int(i: i64) -> SoundChoice {
    match i {
        0 => SoundChoice::BuiltInChime,
        1 => SoundChoice::BuiltInAdhan,
        2 => SoundChoice::Custom,
        // Unknown numeric value: select the legacy adhan so normalization repairs it like any
        // other unknown sound choice (to the built-in chime).
        _ => SoundChoice::BuiltInAdhan,
    }
}

fn parse_taskbar_style(s: &str) -> Option<TaskbarWidgetStyle> {
    match s {
        "Islamic" => Some(TaskbarWidgetStyle::Islamic),
        "Windows11" => Some(TaskbarWidgetStyle::Windows11),
        _ => None,
    }
}

fn taskbar_style_from_int(i: i64) -> TaskbarWidgetStyle {
    match i {
        0 => TaskbarWidgetStyle::Islamic,
        _ => TaskbarWidgetStyle::Windows11,
    }
}

fn parse_taskbar_side(s: &str) -> Option<TaskbarSide> {
    match s {
        "Left" => Some(TaskbarSide::Left),
        "Center" => Some(TaskbarSide::Center),
        "Right" => Some(TaskbarSide::Right),
        _ => None,
    }
}

fn taskbar_side_from_int(i: i64) -> TaskbarSide {
    match i {
        0 => TaskbarSide::Left,
        1 => TaskbarSide::Right,
        _ => TaskbarSide::Center,
    }
}

fn parse_numeral_style(s: &str) -> Option<NumeralStyle> {
    match s {
        "Western" => Some(NumeralStyle::Western),
        "EasternArabic" => Some(NumeralStyle::EasternArabic),
        _ => None,
    }
}

fn numeral_style_from_int(i: i64) -> NumeralStyle {
    match i {
        1 => NumeralStyle::EasternArabic,
        _ => NumeralStyle::Western,
    }
}

fn parse_week_starts_on(s: &str) -> Option<WeekStartsOn> {
    match s {
        "Monday" => Some(WeekStartsOn::Monday),
        "Sunday" => Some(WeekStartsOn::Sunday),
        "Saturday" => Some(WeekStartsOn::Saturday),
        _ => None,
    }
}

fn week_starts_on_from_int(i: i64) -> WeekStartsOn {
    match i {
        1 => WeekStartsOn::Sunday,
        2 => WeekStartsOn::Saturday,
        _ => WeekStartsOn::Monday,
    }
}

fn parse_taskbar_template(s: &str) -> Option<TaskbarTemplate> {
    match s {
        "Full" => Some(TaskbarTemplate::Full),
        "Compact" => Some(TaskbarTemplate::Compact),
        "TextOnly" => Some(TaskbarTemplate::TextOnly),
        _ => None,
    }
}

fn taskbar_template_from_int(i: i64) -> TaskbarTemplate {
    match i {
        1 => TaskbarTemplate::Compact,
        2 => TaskbarTemplate::TextOnly,
        _ => TaskbarTemplate::Full,
    }
}

fn parse_taskbar_click_action(s: &str) -> Option<TaskbarClickAction> {
    match s {
        "Popup" => Some(TaskbarClickAction::Popup),
        "Schedule" => Some(TaskbarClickAction::Schedule),
        "Refresh" => Some(TaskbarClickAction::Refresh),
        _ => None,
    }
}

fn taskbar_click_action_from_int(i: i64) -> TaskbarClickAction {
    match i {
        1 => TaskbarClickAction::Schedule,
        2 => TaskbarClickAction::Refresh,
        _ => TaskbarClickAction::Popup,
    }
}

fn parse_strip_placement(s: &str) -> Option<TaskbarStripPlacement> {
    match s {
        "BeforeTrayIcons" => Some(TaskbarStripPlacement::BeforeTrayIcons),
        "AboveTaskbar" => Some(TaskbarStripPlacement::AboveTaskbar),
        "Custom" => Some(TaskbarStripPlacement::Custom),
        "Automatic" => Some(TaskbarStripPlacement::Automatic),
        "LeftEdge" => Some(TaskbarStripPlacement::LeftEdge),
        "Center" => Some(TaskbarStripPlacement::Center),
        _ => None,
    }
}

fn strip_placement_from_int(i: i64) -> TaskbarStripPlacement {
    match i {
        0 => TaskbarStripPlacement::BeforeTrayIcons,
        1 => TaskbarStripPlacement::AboveTaskbar,
        2 => TaskbarStripPlacement::Custom,
        3 => TaskbarStripPlacement::Automatic,
        4 => TaskbarStripPlacement::LeftEdge,
        5 => TaskbarStripPlacement::Center,
        _ => TaskbarStripPlacement::LeftEdge,
    }
}
