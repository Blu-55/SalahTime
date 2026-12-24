//! Data exchanged between the controller and the windows: a cheap snapshot of the app state,
//! the actions a screen can request, and the shared localizer.

use chrono::{DateTime, NaiveDateTime, Utc};
use localization::Localizer;
use prayer_engine::{
    DailySchedule, Lang, LocationSelection, PrayerName, ScheduleOrigin, ScheduleResult,
    format_countdown_compact, format_time, localize_digits,
};
use settings::AppSettings;

use crate::color::Color;
use crate::theme::Theme;

/// Stable identity of a top-level window, used by the controller to reuse/destroy windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WindowKind {
    Schedule,
    Settings,
    Onboarding,
    Location,
    About,
    Widget,
    Popup,
    Toast,
    Tools,
    Shell,
}

impl WindowKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            WindowKind::Schedule => "Schedule",
            WindowKind::Settings => "Settings",
            WindowKind::Onboarding => "Onboarding",
            WindowKind::Location => "Location",
            WindowKind::About => "About",
            WindowKind::Widget => "Widget",
            WindowKind::Popup => "Popup",
            WindowKind::Toast => "Toast",
            WindowKind::Tools => "Tools",
            WindowKind::Shell => "Shell",
        }
    }
}

/// View opened inside the Tools window (calendar, health checks, verification and privacy).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolsView {
    Calendar,
    Doctor,
    Playground,
    Privacy,
}

impl ToolsView {
    pub const ALL: [ToolsView; 4] = [
        ToolsView::Calendar,
        ToolsView::Doctor,
        ToolsView::Playground,
        ToolsView::Privacy,
    ];

    pub const fn label_key(self) -> &'static str {
        match self {
            ToolsView::Calendar => "ToolsTabCalendar",
            ToolsView::Doctor => "ToolsTabDoctor",
            ToolsView::Playground => "ToolsTabPlayground",
            ToolsView::Privacy => "ToolsTabPrivacy",
        }
    }
}

/// Everything a screen needs to render one frame.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub settings: AppSettings,
    pub today: Option<DailySchedule>,
    pub tomorrow: Option<DailySchedule>,
    pub loading: bool,
    pub error_key: Option<String>,
    pub source: Option<ScheduleOrigin>,
    pub from_cache: bool,
    pub retrieved_utc: Option<DateTime<Utc>>,
    pub now: NaiveDateTime,
    /// True when the taskbar widget can be hosted on this Windows build.
    pub taskbar_supported: bool,
    /// Windows taskbar uses the light theme.
    pub win11_light: bool,
    /// Windows accent colour (ARGB, opaque).
    pub system_accent: Color,
    /// Windows short time pattern uses a 24-hour clock.
    pub system_24h: bool,
    /// Location chosen in the modal dialog but not saved yet.
    pub pending_location: Option<LocationSelection>,
    /// The configured custom sound file exists in the audio folder.
    pub custom_sound_available: bool,
    /// First-run configuration completed.
    pub configured: bool,
    /// The taskbar popup is currently open (flips the widget chevron).
    pub popup_open: bool,
    /// Results of the last city search in the location panel.
    pub location_results: Vec<LocationSelection>,
    /// True while a city search is in flight.
    pub location_searching: bool,
    /// Localized error key of the last city search.
    pub location_error: Option<String>,
    /// Receipt ("Why this time?") for the schedule currently shown.
    pub receipt: Option<app_core::trust::ScheduleReceipt>,
    /// Notification/audio/scheduler watchdog result, sampled by the controller.
    pub watchdog: Option<app_core::watchdog::WatchdogReport>,
    /// Incremented whenever a custom sound file is imported, so an open Onboarding screen can
    /// adopt the picked file into its draft.
    pub sound_imports: u32,
    /// File names of the imported custom sounds in the app audio folder, newest first.
    pub custom_sounds: Vec<String>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            settings: AppSettings::default(),
            today: None,
            tomorrow: None,
            loading: false,
            error_key: None,
            source: None,
            from_cache: false,
            retrieved_utc: None,
            now: chrono::Local::now().naive_local(),
            taskbar_supported: false,
            win11_light: false,
            system_accent: Color::rgb(0x0078D4),
            system_24h: false,
            pending_location: None,
            custom_sound_available: false,
            configured: false,
            popup_open: false,
            location_results: Vec::new(),
            location_searching: false,
            location_error: None,
            receipt: None,
            watchdog: None,
            sound_imports: 0,
            custom_sounds: Vec::new(),
        }
    }
}

impl Snapshot {
    pub fn lang(&self) -> Lang {
        self.settings.language()
    }

    pub fn rtl(&self) -> bool {
        self.lang().is_rtl()
    }

    pub fn theme(&self) -> Theme {
        Theme::from_settings(
            &self.settings.Theme,
            &self.settings.AccentColor,
            self.settings.RoundedCorners,
        )
        .with_cards(self.settings.ShowCards)
    }

    pub fn win11(&self) -> crate::theme::Win11Palette {
        Theme::win11(self.win11_light, self.system_accent)
    }

    pub fn next_prayer(&self) -> Option<(PrayerName, NaiveDateTime)> {
        app_core::planner::find_next_prayer(self.today.as_ref(), self.tomorrow.as_ref(), self.now)
    }

    /// Formatted wall-clock time according to the user's preference and numeral style.
    pub fn prayer_time(&self, time: NaiveDateTime) -> String {
        let formatted = format_time(
            time.time(),
            self.settings.TimeFormat,
            self.lang(),
            self.system_24h,
        );
        localize_digits(&formatted, self.settings.NumeralStyle)
    }

    /// Compact countdown (`1h 23m`) between `target` and now, localized units.
    pub fn compact_countdown(&self, target: NaiveDateTime) -> String {
        let seconds = (target - self.now).num_milliseconds() as f64 / 1000.0;
        let (hour, minute) = match self.lang() {
            Lang::Ar => ("س", "د"),
            Lang::En => ("h", "m"),
        };
        localize_digits(
            &format_countdown_compact(seconds, hour, minute),
            self.settings.NumeralStyle,
        )
    }

    /// A schedule outcome applied to the snapshot (keeps the previous schedule on failure).
    pub fn apply_result(&mut self, result: &ScheduleResult) {
        match result {
            Ok(schedule) => {
                self.today = Some(schedule.clone());
                self.source = Some(schedule.origin);
                self.from_cache = schedule.from_cache;
                self.retrieved_utc = Some(schedule.retrieved_utc);
                self.error_key = None;
            }
            Err(key) => self.error_key = Some(key.clone()),
        }
        self.loading = false;
    }

    /// Localized source description key for the current schedule.
    pub fn source_key(&self) -> Option<&'static str> {
        self.source.map(|origin| match origin {
            ScheduleOrigin::OnlineProvider => "Source_OnlineProvider",
            ScheduleOrigin::OfflineCalculation => "Source_OfflineCalculation",
        })
    }
}

/// A request produced by a screen and handled by the controller.
#[derive(Clone, Debug, PartialEq)]
pub enum UiAction {
    Refresh,
    OpenSchedule,
    OpenSettings,
    OpenAbout,
    OpenLocation,
    OpenTools(ToolsView),
    Close(WindowKind),
    HideWidget,
    Exit,
    /// Play the alert sound at this volume (0.0..=1.0), so the Settings test uses the slider
    /// value currently on screen instead of the last saved one.
    TestSound {
        volume: f64,
    },
    TestNotification,
    StopSound,
    BrowseSound,
    RestoreBuiltIn,
    /// Opens Explorer at the imported-sound folder, selecting this file when given.
    OpenSoundFolder(Option<String>),
    /// Moves an imported sound (plain file name) to the Recycle Bin.
    DeleteSound(String),
    SaveSettings(Box<AppSettings>),
    CancelSettings,
    SetLanguage(Lang),
    LocationChosen(LocationSelection),
    TogglePopup,
    ClosePopup,
    WidgetMenu,
    TrayMenu,
    OpenLink(String),
    OpenCredits,
    SearchCity {
        country: String,
        city: String,
    },
    FinishOnboarding(Box<AppSettings>),
    CancelOnboarding,
    Tick,
    Recalculate,
    TaskbarChanged,
    /// Runs one watchdog repair action (open settings, re-register startup, restart scheduler...).
    Repair(app_core::watchdog::RepairAction),
    Nothing,
}

/// Localizer plus the latest snapshot shared by every window of the process.
pub struct SharedUi {
    pub snapshot: Snapshot,
    pub loc: Localizer,
}

impl SharedUi {
    pub fn new(snapshot: Snapshot) -> Self {
        let loc = Localizer::new(snapshot.lang());
        Self { snapshot, loc }
    }

    /// Replaces the snapshot, switching the catalog when the language changed.
    pub fn update(&mut self, snapshot: Snapshot) {
        if snapshot.lang() != self.loc.language() {
            self.loc.set_language(snapshot.lang());
        }
        self.snapshot = snapshot;
    }

    pub fn rtl(&self) -> bool {
        self.loc.is_rtl()
    }

    pub fn text(&self, key: &str) -> String {
        self.loc.text(key)
    }

    pub fn format(&self, key: &str, args: &[&str]) -> String {
        self.loc.format(key, args)
    }

    pub fn prayer_name(&self, prayer: PrayerName) -> String {
        self.loc.text(&prayer.localization_key())
    }
}

/// Lines shown in the "Why this time?" receipt dialog for the current schedule: one plain
/// explanation per obligatory prayer, then the technical provenance rows. Coordinates stay
/// hidden here; nothing is invented when no receipt exists.
pub fn receipt_lines(shared: &SharedUi) -> Vec<String> {
    let Some(receipt) = shared.snapshot.receipt.as_ref() else {
        return vec![shared.text("ReceiptNoData")];
    };
    let mut lines = Vec::new();
    if let Some(schedule) = shared.snapshot.today.as_ref() {
        for prayer in PrayerName::OBLIGATORY {
            if let Some(time) = schedule.get(prayer) {
                lines.push(receipt.summary(prayer, time));
            }
        }
        lines.push(String::new());
    }
    for (key, value) in receipt.technical_details(false) {
        lines.push(format!("{key}: {value}"));
    }
    lines
}
