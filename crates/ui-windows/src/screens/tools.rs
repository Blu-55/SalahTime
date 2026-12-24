//! Tools window: month calendar with Hijri dates, system health check, calculation-method
//! verification playground and the privacy dashboard.
//!
//! Everything shown here is computed on this device from the same components the rest of the
//! app uses. Long-running or platform-only work (clock sampling, file deletion) is bounded and
//! surfaced with its real result; nothing is simulated.

use std::collections::BTreeMap;
use std::path::PathBuf;

use app_core::comparison::{MethodComparison, compare_methods};
use app_core::diary::Diary;
use app_core::doctor::{self, CheckSeverity, ClockReading, DoctorReport};
use app_core::hijri;
use app_core::privacy::{self, AuditEntry, DiagnosticReport, PrivacySummary};
use app_core::seasonal::{self, SeasonalRuleSet};
use app_core::trust::{Freshness, ScheduleModel};
use app_core::watchdog::{RepairAction, WatchdogCheckId};
use chrono::{Datelike, Duration, Local, Months, NaiveDate, NaiveDateTime, Utc};
use prayer_engine::{PrayerName, WeekStartsOn};
use settings::AppSettings;

use crate::geometry::{Column, HAlign, Insets, Rect, VAlign};
use crate::icons::Glyph;
use crate::painter::{Painter, TextStyle};
use crate::shared::{SharedUi, ToolsView, UiAction, WindowKind};
use crate::theme::Theme;
use crate::ui::{self, ButtonKind, Id, Interaction};
use crate::window::{CloseBehavior, Screen, UiEvent};

const PADDING: f32 = 24.0;
const TAB_WIDTH: f32 = 136.0;
const TAB_GAP: f32 = 8.0;
/// Space kept free under the week table for the selected-day details card.
const WEEK_DETAILS_RESERVE: f32 = 208.0;
/// Activity-grid colours: some prayers recorded (sage) and all five (stronger green).
const DIARY_PARTIAL: crate::color::Color = crate::color::Color::rgb(0x6FA57C);
const DIARY_FULL: crate::color::Color = crate::color::Color::rgb(0x46A55F);

/// First day of the month containing `date`.
pub fn month_start(date: NaiveDate) -> NaiveDate {
    NaiveDate::from_ymd_opt(date.year(), date.month(), 1).unwrap_or(date)
}

/// Moves a month anchor by `delta` months (positive = later). Always returns the first day.
pub fn shift_month(first: NaiveDate, delta: i32) -> NaiveDate {
    let total = first.year() * 12 + first.month0() as i32 + delta;
    let year = total.div_euclid(12);
    let month = total.rem_euclid(12) as u32 + 1;
    NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(first)
}

/// Calendar cells for the month starting at `first`, laid out from the user's first weekday:
/// whole weeks, `None` padding before the first day and after the last.
pub fn month_grid(first: NaiveDate, starts_on: WeekStartsOn) -> Vec<Option<NaiveDate>> {
    let first = month_start(first);
    let next = first
        .checked_add_months(Months::new(1))
        .unwrap_or(first + Duration::days(31));
    let index = first.weekday().num_days_from_monday() as i64;
    let lead = (index - starts_on.first_weekday() as i64).rem_euclid(7) as usize;
    let mut cells: Vec<Option<NaiveDate>> = vec![None; lead];
    let mut date = first;
    while date < next {
        cells.push(Some(date));
        date += Duration::days(1);
    }
    while cells.len() % 7 != 0 {
        cells.push(None);
    }
    cells
}

/// Start of the civil week containing `date`, honouring the user's first weekday.
pub fn week_start(date: NaiveDate, starts_on: WeekStartsOn) -> NaiveDate {
    let index = date.weekday().num_days_from_monday() as i64;
    let offset = (index - starts_on.first_weekday() as i64).rem_euclid(7);
    date - Duration::days(offset)
}

/// Seven consecutive civil dates starting at `start` (a civil week, not seven 24-hour UTC
/// periods: each date is interpreted in the active location's time zone by callers).
pub fn civil_week(start: NaiveDate) -> [NaiveDate; 7] {
    std::array::from_fn(|index| start + Duration::days(index as i64))
}

/// Civil date of the active location (falls back to the computer's date when the time zone is
/// not resolvable). The diary and its streaks always use this date, never the raw UTC date.
fn civil_today(shared: &SharedUi) -> NaiveDate {
    app_core::daily::DailyPrayerService::get_local_date(
        Utc::now(),
        &shared.snapshot.settings.Timezone,
    )
    .unwrap_or_else(|| Local::now().date_naive())
}

/// Prayer rows of a schedule in canonical order (Fajr, Sunrise, Dhuhr, ...).
pub fn prayer_rows(model: &ScheduleModel) -> Vec<(PrayerName, NaiveDateTime)> {
    let times: BTreeMap<PrayerName, NaiveDateTime> = model
        .times
        .iter()
        .map(|(prayer, time)| (*prayer, time.effective_local))
        .collect();
    ordered_prayers(&times)
}

/// Canonical order for a prayer map; prayers absent from the map are skipped.
pub fn ordered_prayers(
    times: &BTreeMap<PrayerName, NaiveDateTime>,
) -> Vec<(PrayerName, NaiveDateTime)> {
    PrayerName::ALL
        .iter()
        .filter_map(|prayer| times.get(prayer).map(|time| (*prayer, *time)))
        .collect()
}

/// Key covering every setting that changes a locally calculated schedule. Used to drop cached
/// calendar results when the user changes location, method or adjustments.
pub fn schedule_key(settings: &AppSettings) -> String {
    format!(
        "{:?}|{:?}|{}|{:?}|{:?}|{:?}|{:?}",
        settings.Latitude,
        settings.Longitude,
        settings.Timezone,
        settings.Method,
        settings.AsrSchool,
        settings.HighLatitudeRule,
        settings.Adjustments
    )
}

/// Localization key for a calculation error code, so the Playground never shows raw codes.
pub fn error_key(code: &str) -> &'static str {
    match code {
        "invalid_coordinates" => "ErrMissingCoordinates",
        "invalid_timezone" => "ErrInvalidTimezone",
        _ => "ErrCalculationFailed",
    }
}

/// Localization key of a doctor severity.
pub fn severity_key(severity: CheckSeverity) -> &'static str {
    match severity {
        CheckSeverity::Pass => "Severity_pass",
        CheckSeverity::Info => "Severity_info",
        CheckSeverity::Warning => "Severity_warning",
        CheckSeverity::Critical => "Severity_critical",
    }
}

/// Localization key of a watchdog finding. The watchdog itself returns typed ids only, so the
/// same policy result can be rendered in any language.
pub fn watchdog_key(id: WatchdogCheckId) -> &'static str {
    match id {
        WatchdogCheckId::NotificationPermission => "Watchdog_notification_permission",
        WatchdogCheckId::FocusAssist => "Watchdog_focus_assist",
        WatchdogCheckId::StartupRegistration => "Watchdog_startup_registration",
        WatchdogCheckId::SoundFile => "Watchdog_sound_file",
        WatchdogCheckId::SchedulerHeartbeat => "Watchdog_scheduler_heartbeat",
        WatchdogCheckId::NotifierErrors => "Watchdog_notifier_errors",
        WatchdogCheckId::NotificationIdentity => "Watchdog_notification_identity",
    }
}

/// Localization key of a watchdog repair button.
pub fn repair_key(action: RepairAction) -> &'static str {
    match action {
        RepairAction::OpenNotificationSettings => "RepairOpenNotificationSettings",
        RepairAction::SendTestNotification => "RepairSendTestNotification",
        RepairAction::ReRegisterStartup => "RepairReRegisterStartup",
        RepairAction::ChooseSoundFile => "RepairChooseSoundFile",
        RepairAction::RestartScheduler => "RepairRestartScheduler",
        RepairAction::OpenDiagnostics => "RepairOpenDiagnostics",
        RepairAction::ReRegisterNotificationIdentity => "RepairReRegisterNotificationIdentity",
    }
}

/// Applies the user's numeral style to a display-only number (never to stored values).
fn digits(text: &str, shared: &SharedUi) -> String {
    prayer_engine::localize_digits(text, shared.snapshot.settings.NumeralStyle)
}

/// Builds the safe diagnostics report shown in the preview and saved on export.
///
/// Only structured, explicitly safe facts are included. Anything that identifies where the
/// user is (time zone, country, city, coordinates) is pushed as *sensitive*, so it is exported
/// as `<redacted>`; journal text, travel state and personal file paths never enter the report.
pub fn diagnostics_report(
    settings: &AppSettings,
    audit: &[AuditEntry],
    watchdog: Option<&app_core::watchdog::WatchdogReport>,
    generated_at: chrono::DateTime<Utc>,
) -> DiagnosticReport {
    let mut report = DiagnosticReport::new(generated_at);
    report.push_public("app_version", crate::screens::about::APP_VERSION);
    report.push_public(
        "calculation_engine",
        prayer_engine::advanced::ENGINE_VERSION,
    );
    report.push_public("settings_schema", settings.SchemaVersion.to_string());
    report.push_public("language", settings.Language.clone());
    report.push_public("numeral_style", settings.NumeralStyle.as_str());
    report.push_public("high_contrast", settings.HighContrast.to_string());
    report.push_public("strict_offline", privacy::strict_offline().to_string());
    report.push_public("allowed_hosts", privacy::ALLOWED_HOSTS.join(", "));
    report.push_public("outbound_attempts", audit.len().to_string());
    for (index, entry) in audit.iter().take(5).enumerate() {
        report.push_public(format!("outbound_{index}"), entry.safe_line());
    }
    // Watchdog health: stable ids and severities only, never location or file paths.
    if let Some(watchdog) = watchdog {
        report.push_public("watchdog_overall", watchdog.overall().as_str());
        for finding in &watchdog.findings {
            report.push_public(
                format!("watchdog_{}", finding.id.as_str()),
                format!(
                    "{} (repair: {})",
                    finding.severity.as_str(),
                    finding
                        .repair
                        .map(|repair| repair.as_str())
                        .unwrap_or("none")
                ),
            );
        }
    }
    // Location-identifying values are kept private even though some are visible in the app.
    report.push_sensitive("timezone", settings.Timezone.clone());
    report.push_sensitive("country", settings.Country.clone());
    report.push_sensitive("city", settings.City.clone());
    if let (Some(latitude), Some(longitude)) = (settings.Latitude, settings.Longitude) {
        report.push_sensitive("coordinates", format!("{latitude:.4}, {longitude:.4}"));
    }
    report
}

fn severity_color(theme: &Theme, severity: CheckSeverity) -> crate::color::Color {
    match severity {
        CheckSeverity::Pass => theme.gold,
        CheckSeverity::Info => theme.palette.text_secondary,
        CheckSeverity::Warning => theme.gold,
        CheckSeverity::Critical => theme.danger,
    }
}

fn monotonic_seconds() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
}

fn clock_reading() -> ClockReading {
    ClockReading {
        wall_utc: Utc::now(),
        monotonic_seconds: monotonic_seconds(),
    }
}

/// Month grid or civil week rows in the Calendar view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CalendarMode {
    Month,
    Week,
    Diary,
}

/// One displayed week row: civil date plus formatted prayer times, or a calculation failure.
type WeekRow = (NaiveDate, Result<Vec<(PrayerName, String)>, ()>);

/// Seven calculated days for one displayed week.
struct WeekDetails {
    start: NaiveDate,
    key: String,
    days: Vec<Result<ScheduleModel, String>>,
}

/// Redacted diagnostics shown in the preview modal before the user saves them.
#[derive(Clone)]
struct DiagnosticsPreview {
    text: String,
    json: String,
}

struct DayDetails {
    date: NaiveDate,
    key: String,
    result: Result<ScheduleModel, String>,
}

/// The Tools window. Owns its cached calendar day, doctor report, method comparison and
/// privacy snapshot so opening a tab never recalculates on every repaint.
pub struct ToolsScreen {
    interaction: Interaction,
    view: ToolsView,
    month: NaiveDate,
    selected: NaiveDate,
    mode: CalendarMode,
    day: Option<DayDetails>,
    week: Option<WeekDetails>,
    doctor_anchor: Option<ClockReading>,
    doctor: Option<DoctorReport>,
    doctor_key: Option<String>,
    comparison: Option<Result<MethodComparison, String>>,
    comparison_key: Option<String>,
    privacy: Option<PrivacySummary>,
    audit: Vec<AuditEntry>,
    status: Option<String>,
    scroll: f32,
    diagnostics: Option<DiagnosticsPreview>,
    data_dir: PathBuf,
    /// Lazily loaded private prayer diary (only when its tab is shown).
    diary: Option<Diary>,
    /// Activity grid range: recent weeks (false) or a full year (true).
    diary_year: bool,
    /// Deferred tooltips of the `?` hint icons, drawn after the page so nothing covers them.
    hints: ui::Hints,
}

impl ToolsScreen {
    pub fn new(data_dir: PathBuf, view: ToolsView) -> Self {
        let today = Local::now().date_naive();
        Self {
            interaction: Interaction::default(),
            view,
            month: month_start(today),
            selected: today,
            mode: CalendarMode::Month,
            day: None,
            week: None,
            doctor_anchor: None,
            doctor: None,
            doctor_key: None,
            comparison: None,
            comparison_key: None,
            privacy: None,
            audit: Vec::new(),
            status: None,
            scroll: 0.0,
            diagnostics: None,
            data_dir,
            diary: None,
            diary_year: false,
            hints: ui::Hints::default(),
        }
    }

    fn on_view_changed(&mut self) {
        self.status = None;
        match self.view {
            ToolsView::Calendar => {
                self.day = None;
                self.week = None;
            }
            ToolsView::Doctor => {
                self.doctor_anchor = Some(clock_reading());
                self.doctor = None;
                self.doctor_key = None;
            }
            ToolsView::Playground => {
                self.comparison = None;
                self.comparison_key = None;
                self.scroll = 0.0;
            }
            ToolsView::Privacy => self.refresh_privacy(true),
        }
    }

    fn ensure_day(&mut self, shared: &SharedUi) {
        let key = schedule_key(&shared.snapshot.settings);
        if self
            .day
            .as_ref()
            .is_some_and(|day| day.date == self.selected && day.key == key)
        {
            return;
        }
        let result = seasonal::schedule_for_date(
            &shared.snapshot.settings,
            self.selected,
            Utc::now(),
            Freshness::CalculatedOnDevice,
            &SeasonalRuleSet::default(),
        );
        self.day = Some(DayDetails {
            date: self.selected,
            key,
            result,
        });
    }

    fn refresh_privacy(&mut self, force: bool) {
        let strict = privacy::strict_offline();
        if force
            || self
                .privacy
                .as_ref()
                .is_none_or(|summary| summary.strict_offline != strict)
        {
            self.privacy = Some(privacy::privacy_summary(
                &privacy::runtime_policy(),
                &self.data_dir,
            ));
        }
        self.audit = privacy::runtime_audit_recent(5);
    }

    // ------------------------------------------------------------------
    // Calendar
    // ------------------------------------------------------------------

    fn shift_days(&mut self, days: i64) {
        self.selected += Duration::days(days);
        self.month = month_start(self.selected);
        self.day = None;
    }

    fn ensure_week(&mut self, shared: &SharedUi) {
        let start = week_start(self.selected, shared.snapshot.settings.WeekStartsOn);
        let key = format!("{}|{}", schedule_key(&shared.snapshot.settings), start);
        if self
            .week
            .as_ref()
            .is_some_and(|week| week.start == start && week.key == key)
        {
            return;
        }
        let days = civil_week(start)
            .iter()
            .map(|date| {
                seasonal::schedule_for_date(
                    &shared.snapshot.settings,
                    *date,
                    Utc::now(),
                    Freshness::CalculatedOnDevice,
                    &SeasonalRuleSet::default(),
                )
            })
            .collect();
        self.week = Some(WeekDetails { start, key, days });
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_week(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        column: &mut Column,
        area: Rect,
        rtl: bool,
        available: f32,
    ) {
        self.ensure_week(shared);
        let date_width = 150.0;
        let time_width = ((area.width - date_width) / 6.0).max(50.0);
        let header = column.row_gap(6.0, 20.0);
        let header_style = TextStyle::new(10.5, theme.palette.text_muted)
            .align(HAlign::Center)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        for (index, prayer) in PrayerName::ALL.iter().enumerate() {
            let x = if rtl {
                header.x + (5 - index) as f32 * time_width
            } else {
                header.x + date_width + index as f32 * time_width
            };
            p.text(
                &shared.prayer_name(*prayer),
                Rect::new(x, header.y, time_width, header.height),
                &header_style,
            );
        }

        // Owned display strings so the cached models are not borrowed while interacting.
        let week_days: Vec<WeekRow> = match &self.week {
            Some(week) => civil_week(week.start)
                .iter()
                .zip(week.days.iter())
                .map(|(date, result)| {
                    let times = match result {
                        Ok(model) => prayer_rows(model)
                            .into_iter()
                            .map(|(prayer, time)| (prayer, shared.snapshot.prayer_time(time)))
                            .collect(),
                        Err(_) => Vec::new(),
                    };
                    (*date, if result.is_ok() { Ok(times) } else { Err(()) })
                })
                .collect(),
            None => Vec::new(),
        };

        // The table shrinks to the space left over so the details card below stays visible.
        let retry = week_days.iter().any(|(_, result)| result.is_err());
        let retry_space = if retry { 32.0 } else { 0.0 };
        let row_height = ((available - 26.0 - retry_space - 6.0 * 4.0) / 7.0).clamp(18.0, 32.0);
        let today = Local::now().date_naive();
        let date_style = TextStyle::new(11.5, theme.palette.text_primary)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        let badge_style = TextStyle::new(9.5, theme.on_accent)
            .weight(600)
            .align(HAlign::Center)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        let time_style = TextStyle::new(11.5, theme.palette.text_primary)
            .align(HAlign::Center)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        let error_style = TextStyle::new(11.0, theme.danger)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        let mut clicked: Option<NaiveDate> = None;
        for (date, result) in &week_days {
            let row = column.row_gap(4.0, row_height);
            let id = Id::index("cal-week-day", date.day() as usize);
            self.interaction.register(id, row);
            let inner = row.inset(Insets::all(2.0));
            if *date == self.selected {
                p.fill_round_rect(inner, theme.radius_small, theme.selected_fill);
            } else if *date == today {
                p.stroke_round_rect(inner, theme.radius_small, theme.gold, 1.0);
            } else if self.interaction.hovered(id) {
                p.fill_round_rect(inner, theme.radius_small, theme.palette.card_hover);
            }
            let date_rect = if rtl {
                Rect::new(
                    row.right() - date_width,
                    row.y,
                    date_width - 6.0,
                    row.height,
                )
            } else {
                Rect::new(row.x + 6.0, row.y, date_width - 6.0, row.height)
            };
            let weekday = shared.text(&format!(
                "CalendarWeekday_{}",
                date.weekday().num_days_from_monday() + 1
            ));
            let label = digits(&format!("{} {}", weekday, date.day()), shared);
            p.text(&label, date_rect, &date_style);
            if *date == today {
                let badge = Rect::new(
                    if rtl {
                        date_rect.x
                    } else {
                        date_rect.right() - 46.0
                    },
                    row.y + 8.0,
                    46.0,
                    16.0,
                );
                p.fill_round_rect(badge, 8.0, theme.gold);
                p.text(&shared.text("CalendarToday"), badge, &badge_style);
            }
            match result {
                Ok(times) => {
                    let times: BTreeMap<PrayerName, String> = times.iter().cloned().collect();
                    for (index, prayer) in PrayerName::ALL.iter().enumerate() {
                        let Some(text) = times.get(prayer) else {
                            continue;
                        };
                        let x = if rtl {
                            row.x + (5 - index) as f32 * time_width
                        } else {
                            row.x + date_width + index as f32 * time_width
                        };
                        p.text(
                            text,
                            Rect::new(x, row.y, time_width, row.height),
                            &time_style,
                        );
                    }
                }
                Err(()) => {
                    let x = if rtl { row.x } else { row.x + date_width };
                    p.text(
                        &shared.text("CalendarCannotCalculate"),
                        Rect::new(x, row.y, row.width - date_width, row.height),
                        &error_style,
                    );
                }
            }
            if self.interaction.was_clicked(id) {
                clicked = Some(*date);
            }
        }
        if let Some(date) = clicked
            && date != self.selected
        {
            self.selected = date;
            self.day = None;
        }
        if retry {
            let row = column.row_gap(6.0, 26.0);
            let button = Rect::new(
                if rtl { row.right() - 90.0 } else { row.x },
                row.y,
                90.0,
                row.height,
            );
            ui::button(
                p,
                theme,
                &mut self.interaction,
                Id::new("cal-week-retry"),
                button,
                &shared.text("Retry"),
                ButtonKind::Secondary,
                rtl,
            );
            if self.interaction.was_clicked(Id::new("cal-week-retry")) {
                self.week = None;
            }
        }
    }

    fn paint_calendar(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
    ) {
        let mut column = Column::new(area, rtl);

        // Header: [Month] [Week] at the start, title, then [<] [Today] [>] at the end.
        let nav = column.row(30.0);
        let mode_width = 222.0;
        let buttons_width = 34.0 + 6.0 + 88.0 + 6.0 + 34.0;
        let (modes_rect, label_rect, buttons) = if rtl {
            (
                Rect::new(nav.right() - mode_width, nav.y, mode_width, nav.height),
                Rect::new(
                    nav.x + buttons_width + 10.0,
                    nav.y,
                    (nav.width - mode_width - buttons_width - 20.0).max(80.0),
                    nav.height,
                ),
                Rect::new(nav.x, nav.y, buttons_width, nav.height),
            )
        } else {
            (
                Rect::new(nav.x, nav.y, mode_width, nav.height),
                Rect::new(
                    nav.x + mode_width + 10.0,
                    nav.y,
                    (nav.width - mode_width - buttons_width - 20.0).max(80.0),
                    nav.height,
                ),
                Rect::new(
                    nav.right() - buttons_width,
                    nav.y,
                    buttons_width,
                    nav.height,
                ),
            )
        };
        for (index, (mode, key)) in [
            (CalendarMode::Month, "CalendarMonthView"),
            (CalendarMode::Week, "CalendarWeekView"),
            (CalendarMode::Diary, "CalendarDiaryView"),
        ]
        .into_iter()
        .enumerate()
        {
            let col = if rtl { 1 - index } else { index };
            let rect = Rect::new(
                modes_rect.x + col as f32 * 74.0,
                modes_rect.y,
                70.0,
                modes_rect.height,
            );
            let id = Id::index("cal-mode", index);
            let kind = if self.mode == mode {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            };
            ui::button(
                p,
                theme,
                &mut self.interaction,
                id,
                rect,
                &shared.text(key),
                kind,
                rtl,
            );
            if self.interaction.was_clicked(id) && self.mode != mode {
                self.mode = mode;
                if mode == CalendarMode::Month {
                    self.month = month_start(self.selected);
                }
            }
        }

        let title = if self.mode == CalendarMode::Week {
            let start = week_start(self.selected, shared.snapshot.settings.WeekStartsOn);
            let month_name = shared.text(&format!("Month_{}", start.month()));
            let date = digits(
                &format!("{} {} {}", start.day(), month_name, start.year()),
                shared,
            );
            shared.format("CalendarWeekOf", &[&date])
        } else {
            let month_name = shared.text(&format!("Month_{}", self.month.month()));
            shared.format(
                "CalendarMonthTitle",
                &[&month_name, &digits(&self.month.year().to_string(), shared)],
            )
        };
        let title_style = TextStyle::new(15.0, theme.gold)
            .weight(600)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(&title, label_rect, &title_style);

        let mut x = buttons.x;
        let prev = Rect::new(x, buttons.y, 34.0, buttons.height);
        x += 34.0 + 6.0;
        let today_button = Rect::new(x, buttons.y, 88.0, buttons.height);
        x += 88.0 + 6.0;
        let next = Rect::new(x, buttons.y, 34.0, buttons.height);
        for (id, rect, text) in [
            (Id::new("cal-prev"), prev, "<".to_string()),
            (
                Id::new("cal-today"),
                today_button,
                shared.text("CalendarToday"),
            ),
            (Id::new("cal-next"), next, ">".to_string()),
        ] {
            ui::button(
                p,
                theme,
                &mut self.interaction,
                id,
                rect,
                &text,
                ButtonKind::Secondary,
                rtl,
            );
            if self.interaction.was_clicked(id) {
                match id.name {
                    "cal-prev" if self.mode == CalendarMode::Week => self.shift_days(-7),
                    "cal-next" if self.mode == CalendarMode::Week => self.shift_days(7),
                    "cal-prev" => self.month = shift_month(self.month, -1),
                    "cal-next" => self.month = shift_month(self.month, 1),
                    _ => {
                        let today = Local::now().date_naive();
                        self.month = month_start(today);
                        self.selected = today;
                        self.day = None;
                    }
                }
            }
        }

        if self.mode == CalendarMode::Diary {
            self.paint_diary(p, theme, shared, &mut column, rtl);
            return;
        }
        if self.mode == CalendarMode::Week {
            // Leave room for the details card below, so the week table can shrink instead of
            // pushing it off the page.
            let available = (column.remaining().height - WEEK_DETAILS_RESERVE - 12.0).max(120.0);
            self.paint_week(p, theme, shared, &mut column, area, rtl, available);
        } else {
            // Weekday header.
            let cell_width = area.width / 7.0;
            let weekday_style = TextStyle::new(11.0, theme.palette.text_muted)
                .align(HAlign::Center)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false);
            let header = column.row_gap(8.0, 20.0);
            let starts_on = shared.snapshot.settings.WeekStartsOn;
            let first_weekday = starts_on.first_weekday();
            for index in 0..7 {
                let col = if rtl { 6 - index } else { index };
                let cell = Rect::new(
                    header.x + col as f32 * cell_width,
                    header.y,
                    cell_width,
                    header.height,
                );
                p.text(
                    &shared.text(&format!(
                        "CalendarWeekday_{}",
                        (first_weekday + index) % 7 + 1
                    )),
                    cell,
                    &weekday_style,
                );
            }

            // Day grid from the user's first weekday (right-to-left in Arabic).
            let grid = month_grid(self.month, starts_on);
            let weeks = grid.len() / 7;
            let grid_area = column.row_gap(8.0, weeks as f32 * 42.0);
            let today = Local::now().date_naive();
            let mut clicked: Option<NaiveDate> = None;
            for (index, cell_date) in grid.iter().enumerate() {
                let Some(date) = cell_date else { continue };
                let row = index / 7;
                let col = index % 7;
                let visual_col = if rtl { 6 - col } else { col };
                let cell = Rect::new(
                    grid_area.x + visual_col as f32 * cell_width,
                    grid_area.y + row as f32 * 42.0,
                    cell_width,
                    42.0,
                );
                let id = Id::index("cal-day", date.day() as usize);
                self.interaction.register(id, cell);
                let inner = cell.inset(Insets::all(4.0));
                let selected = *date == self.selected;
                let is_today = *date == today;
                // Every day is a boxed cell like the app's cards; the selected day is filled
                // with the accent, today keeps an accent outline.
                if selected {
                    p.fill_round_rect(inner, theme.radius_small, theme.gold);
                } else if self.interaction.hovered(id) {
                    p.fill_round_rect(inner, theme.radius_small, theme.palette.card_hover);
                    p.stroke_round_rect(inner, theme.radius_small, theme.palette.border, 1.0);
                } else {
                    p.fill_round_rect(inner, theme.radius_small, theme.palette.card);
                    p.stroke_round_rect(
                        inner,
                        theme.radius_small,
                        if is_today {
                            theme.gold
                        } else {
                            theme.palette.border
                        },
                        1.0,
                    );
                }
                let color = if selected {
                    theme.on_accent
                } else if is_today {
                    theme.gold
                } else {
                    theme.palette.text_primary
                };
                let style = TextStyle::new(13.5, color)
                    .align(HAlign::Center)
                    .valign(VAlign::Center)
                    .rtl(rtl)
                    .wrap(false);
                p.text(&digits(&date.day().to_string(), shared), cell, &style);
                if hijri::is_ramadan(*date) {
                    let center = cell.center();
                    p.fill_round_rect(
                        Rect::new(center.0 - 2.0, cell.bottom() - 8.0, 4.0, 4.0),
                        2.0,
                        theme.gold,
                    );
                }
                if self.interaction.was_clicked(id) {
                    clicked = Some(*date);
                }
            }
            if let Some(date) = clicked
                && date != self.selected
            {
                self.selected = date;
                self.day = None;
            }
        }

        // Selected day details, including its calculated prayer times, in their own card,
        // with breathing room below the grid.
        let remaining = column.remaining();
        if remaining.height < 72.0 {
            return;
        }
        let details = Rect::new(
            remaining.x,
            remaining.y + 12.0,
            remaining.width,
            remaining.height - 12.0,
        );
        ui::card(p, theme, details, theme.palette.card, theme.palette.border);
        let mut d = Column::new(details.inset(Insets::all(14.0)), rtl);
        let selected_month = shared.text(&format!("Month_{}", self.selected.month()));
        let date_text = digits(
            &format!(
                "{} {} {}",
                self.selected.day(),
                selected_month,
                self.selected.year()
            ),
            shared,
        );
        let date_row = d.row(24.0);
        let date_style = TextStyle::new(16.0, theme.palette.text_primary)
            .weight(600)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(&date_text, date_row, &date_style);

        let hijri_date = hijri::to_hijri(self.selected);
        let hijri_month = shared.text(&format!("HijriMonth_{}", hijri_date.month));
        let hijri_label = shared.format(
            "CalendarHijri",
            &[
                &digits(&hijri_date.day.to_string(), shared),
                &hijri_month,
                &digits(&hijri_date.year.to_string(), shared),
            ],
        );
        let meta_style = TextStyle::new(12.5, theme.palette.text_secondary)
            .rtl(rtl)
            .wrap(false);
        let hijri_row = d.row(20.0);
        p.text(&hijri_label, hijri_row, &meta_style);
        if let Some(ramadan_day) = hijri::ramadan_day(self.selected) {
            let row = d.row(18.0);
            p.text(
                &shared.format(
                    "CalendarRamadanDay",
                    &[&digits(&ramadan_day.to_string(), shared)],
                ),
                row,
                &meta_style,
            );
        }

        self.ensure_day(shared);
        let (rows, error) = match self.day.as_ref() {
            Some(day) if day.date == self.selected => match &day.result {
                Ok(model) => (prayer_rows(model), None),
                Err(message) => (Vec::new(), Some(message.clone())),
            },
            _ => (Vec::new(), None),
        };
        if let Some(error) = error {
            let row = d.row_gap(4.0, 20.0);
            p.text(
                &shared.text("CalendarCannotCalculate"),
                row,
                &TextStyle::new(12.0, theme.danger).rtl(rtl).wrap(false),
            );
            let row = d.row(16.0);
            p.text(
                &error,
                row,
                &TextStyle::new(11.0, theme.palette.text_muted)
                    .rtl(rtl)
                    .wrap(false),
            );
        }

        // Two columns of boxed rows: [prayer] [glyph] ......... [time].
        let prayer_name_style = TextStyle::new(13.5, theme.palette.text_secondary)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        let prayer_time_style = TextStyle::new(14.0, theme.palette.text_primary)
            .weight(600)
            .align(HAlign::End)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        let inner_width = (details.width - 28.0).max(0.0);
        let column_gap = 12.0;
        let half = ((inner_width - column_gap) / 2.0).max(60.0);
        for (row_index, pair) in rows.chunks(2).enumerate() {
            let row = d.row_gap(if row_index == 0 { 10.0 } else { 6.0 }, 34.0);
            for (col, (prayer, time)) in pair.iter().enumerate() {
                let offset = col as f32 * (half + column_gap);
                let pill = Rect::new(row.x + offset, row.y, half, row.height);
                p.fill_round_rect(pill, theme.radius_small, theme.palette.field);
                p.stroke_round_rect(pill, theme.radius_small, theme.palette.border, 1.0);
                let content = pill.inset(Insets::xy(12.0, 0.0, 12.0, 0.0));
                let time_width = 72.0;
                let glyph_size = 20.0;
                let name_width = (content.width - time_width - glyph_size - 10.0).max(30.0);
                // Glyph first (the prayer's sun/moon), then its name, then the time at the end.
                let (glyph_x, name_rect, time_rect) = if rtl {
                    (
                        content.right() - glyph_size,
                        Rect::new(
                            content.right() - glyph_size - 8.0 - name_width,
                            content.y,
                            name_width,
                            content.height,
                        ),
                        Rect::new(content.x, content.y, time_width, content.height),
                    )
                } else {
                    (
                        content.x,
                        Rect::new(
                            content.x + glyph_size + 8.0,
                            content.y,
                            name_width,
                            content.height,
                        ),
                        Rect::new(
                            content.right() - time_width,
                            content.y,
                            time_width,
                            content.height,
                        ),
                    )
                };
                p.text(&shared.prayer_name(*prayer), name_rect, &prayer_name_style);
                ui::draw_glyph_themed(
                    p,
                    theme,
                    Glyph::for_prayer(prayer.as_str()),
                    (glyph_x + glyph_size / 2.0, content.y + content.height / 2.0),
                    glyph_size,
                );
                p.text(
                    &shared.snapshot.prayer_time(*time),
                    time_rect,
                    &prayer_time_style,
                );
            }
        }
    }

    // ------------------------------------------------------------------
    // Prayer diary
    // ------------------------------------------------------------------

    /// Private prayer diary: the selected day's checklist, a GitHub-style activity grid and
    /// gentle streak counters. Entries live only in `diary.json`; nothing here is logged.
    fn paint_diary(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        column: &mut Column,
        rtl: bool,
    ) {
        let today = civil_today(shared);
        let path = Diary::path(&self.data_dir);
        let mut diary = self
            .diary
            .take()
            .unwrap_or_else(|| Diary::load(&path, today));
        let mut changed = false;

        self.ensure_day(shared);
        let times: BTreeMap<PrayerName, NaiveDateTime> = match self.day.as_ref() {
            Some(day) if day.date == self.selected => match &day.result {
                Ok(model) => prayer_rows(model).into_iter().collect(),
                Err(_) => BTreeMap::new(),
            },
            _ => BTreeMap::new(),
        };
        let future = self.selected > today;

        // Header: title and the selected civil date.
        let header = column.row(24.0);
        let trailing_width = 170.0;
        p.text(
            &shared.text("DiaryTitle"),
            Rect::new(
                header.x,
                header.y,
                (header.width - trailing_width).max(80.0),
                header.height,
            ),
            &TextStyle::new(16.0, theme.gold)
                .weight(600)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );
        let selected_weekday = shared.text(&format!(
            "CalendarWeekday_{}",
            self.selected.weekday().num_days_from_monday() + 1
        ));
        let selected_month = shared.text(&format!("Month_{}", self.selected.month()));
        let selected_label = digits(
            &format!(
                "{} {} {} {}",
                selected_weekday,
                self.selected.day(),
                selected_month,
                self.selected.year()
            ),
            shared,
        );
        p.text(
            &selected_label,
            Rect::new(
                header.right() - trailing_width,
                header.y,
                trailing_width,
                header.height,
            ),
            &TextStyle::new(12.5, theme.palette.text_secondary)
                .align(HAlign::End)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );
        let subtitle = column.row(18.0);
        p.text(
            &shared.text("DiarySubtitle"),
            subtitle,
            &TextStyle::new(12.0, theme.palette.text_muted)
                .rtl(rtl)
                .wrap(false),
        );

        // Checklist for the selected day (times come from the same calculated schedule).
        let time_style = TextStyle::new(12.5, theme.palette.text_primary)
            .weight(600)
            .align(HAlign::End)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        for (index, prayer) in PrayerName::OBLIGATORY.into_iter().enumerate() {
            let row = column.row_gap(4.0, 26.0);
            let id = Id::index("diary-prayer", index);
            let checked = diary.day(self.selected).is_some_and(|day| day.get(prayer));
            let label = shared.prayer_name(prayer);
            ui::checkbox(
                p,
                theme,
                &mut self.interaction,
                id,
                row,
                checked,
                &label,
                rtl,
            );
            if let Some(time) = times.get(&prayer) {
                p.text(
                    &shared.snapshot.prayer_time(*time),
                    Rect::new(
                        if rtl { row.x } else { row.right() - 90.0 },
                        row.y,
                        90.0,
                        row.height,
                    ),
                    &time_style,
                );
            }
            if !future && self.interaction.was_clicked(id) {
                changed |= diary.set(
                    today,
                    self.selected,
                    prayer,
                    !checked,
                    &shared.snapshot.settings.Timezone,
                );
            }
        }

        let count = diary.count(self.selected);
        let count_row = column.row(20.0);
        p.text(
            &shared.format("DiaryRecorded", &[&count.to_string()]),
            count_row,
            &TextStyle::new(12.0, theme.palette.text_secondary)
                .rtl(rtl)
                .wrap(false),
        );

        // Activity grid: one square per civil day, weeks left to right (mirrored in RTL).
        let grid_header = column.row_gap(10.0, 22.0);
        p.text(
            &shared.text("DiaryRecentDays"),
            Rect::new(
                grid_header.x,
                grid_header.y,
                (grid_header.width - 110.0).max(80.0),
                grid_header.height,
            ),
            &TextStyle::new(13.0, theme.palette.text_primary)
                .weight(600)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );
        let toggle_width = 100.0;
        let toggle = Rect::new(
            if rtl {
                grid_header.x
            } else {
                grid_header.right() - toggle_width
            },
            grid_header.y,
            toggle_width,
            grid_header.height,
        );
        ui::button(
            p,
            theme,
            &mut self.interaction,
            Id::new("diary-range"),
            toggle,
            &shared.text(if self.diary_year {
                "DiaryFewerWeeks"
            } else {
                "DiaryFullYear"
            }),
            ButtonKind::Secondary,
            rtl,
        );
        if self.interaction.was_clicked(Id::new("diary-range")) {
            self.diary_year = !self.diary_year;
        }

        let weeks: usize = if self.diary_year { 53 } else { 12 };
        let starts_on = shared.snapshot.settings.WeekStartsOn;
        let first_weekday = starts_on.first_weekday();
        let label_width = 30.0;
        let stride = ((grid_header.width - label_width) / weeks as f32).clamp(8.0, 20.0);
        let cell = (stride - 3.0).max(5.0);
        let grid = column.row_gap(6.0, stride * 7.0);
        let last_week = week_start(today, starts_on);
        let first_day = last_week - Duration::days(((weeks - 1) * 7) as i64);
        let weekday_style = TextStyle::new(9.5, theme.palette.text_muted)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        for row_index in 0..7usize {
            if row_index % 2 != 0 {
                continue;
            }
            let weekday = (first_weekday + row_index) % 7;
            p.text(
                &shared.text(&format!("CalendarWeekday_{}", weekday + 1)),
                Rect::new(
                    grid.x,
                    grid.y + row_index as f32 * stride,
                    label_width - 4.0,
                    stride,
                ),
                &weekday_style,
            );
        }
        let mut hovered: Option<NaiveDate> = None;
        let mut clicked: Option<NaiveDate> = None;
        for week_index in 0..weeks {
            let visual = if rtl {
                weeks - 1 - week_index
            } else {
                week_index
            };
            for row_index in 0..7usize {
                let date = first_day + Duration::days((week_index * 7 + row_index) as i64);
                let rect = Rect::new(
                    grid.x + label_width + visual as f32 * stride,
                    grid.y + row_index as f32 * stride,
                    cell,
                    cell,
                );
                if date > today {
                    // Future days are faded and disabled.
                    p.fill_round_rect(rect, 2.0, theme.palette.border.alpha(0.3));
                    continue;
                }
                let id = Id::index("diary-grid", date.num_days_from_ce() as usize);
                self.interaction.register(id, rect);
                let recorded = diary.count(date);
                let fill = if recorded == 0 {
                    theme.palette.border
                } else if recorded >= 5 {
                    DIARY_FULL
                } else {
                    DIARY_PARTIAL
                };
                p.fill_round_rect(rect, 2.0, fill);
                if date == self.selected {
                    p.stroke_round_rect(rect, 2.0, theme.gold, 1.4);
                }
                if self.interaction.hovered(id) {
                    hovered = Some(date);
                }
                if self.interaction.was_clicked(id) {
                    clicked = Some(date);
                }
            }
        }
        if let Some(date) = clicked {
            self.selected = date;
            self.day = None;
        }

        // Hovered (or selected) day summary - the grid never relies on colour alone.
        let info_date = hovered.unwrap_or(self.selected);
        let info = column.row_gap(6.0, 18.0);
        let info_text = if info_date > today {
            shared.text("DiaryFutureDay")
        } else {
            let recorded = diary.count(info_date);
            let summary = if recorded == 0 {
                shared.text("DiaryNoneRecorded")
            } else {
                let names = diary
                    .prayed(info_date)
                    .into_iter()
                    .map(|prayer| shared.prayer_name(prayer))
                    .collect::<Vec<_>>()
                    .join(", ");
                shared.format("DiarySummary", &[&recorded.to_string(), &names])
            };
            let month = shared.text(&format!("Month_{}", info_date.month()));
            let weekday = shared.text(&format!(
                "CalendarWeekday_{}",
                info_date.weekday().num_days_from_monday() + 1
            ));
            let date_text = digits(
                &format!("{} {} {}", weekday, info_date.day(), month),
                shared,
            );
            shared.format("DiaryDayLine", &[&date_text, &summary])
        };
        p.text(
            &info_text,
            info,
            &TextStyle::new(11.5, theme.palette.text_muted)
                .rtl(rtl)
                .wrap(false),
        );

        // Streaks (hideable) and one gentle message.
        let (current, best) = diary.streaks(today);
        let streak_row = column.row_gap(8.0, 22.0);
        if diary.StreaksVisible {
            let text = format!(
                "{}    {}",
                shared.format("DiaryCurrentStreak", &[&current.to_string()]),
                shared.format("DiaryBestStreak", &[&best.to_string()]),
            );
            p.text(
                &text,
                Rect::new(
                    streak_row.x,
                    streak_row.y,
                    (streak_row.width - 150.0).max(80.0),
                    streak_row.height,
                ),
                &TextStyle::new(12.0, theme.palette.text_secondary)
                    .valign(VAlign::Center)
                    .rtl(rtl)
                    .wrap(false),
            );
        }
        let hide_width = 150.0;
        let hide = Rect::new(
            if rtl {
                streak_row.x
            } else {
                streak_row.right() - hide_width
            },
            streak_row.y,
            hide_width,
            streak_row.height,
        );
        ui::checkbox(
            p,
            theme,
            &mut self.interaction,
            Id::new("diary-hide-streaks"),
            hide,
            !diary.StreaksVisible,
            &shared.text("DiaryHideStreaks"),
            rtl,
        );
        if self.interaction.was_clicked(Id::new("diary-hide-streaks")) {
            diary.StreaksVisible = !diary.StreaksVisible;
            changed = true;
        }
        let message = if diary.is_complete(today) {
            "DiaryAllFive"
        } else if diary.count(today) > 0 {
            "DiaryShowedUp"
        } else {
            "DiaryNewBegin"
        };
        let message_row = column.row_gap(4.0, 18.0);
        p.text(
            &shared.text(message),
            message_row,
            &TextStyle::new(11.5, theme.palette.text_muted)
                .align(HAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );

        if changed {
            let _ = diary.save(&path);
        }
        self.diary = Some(diary);
    }

    // ------------------------------------------------------------------
    // Doctor
    // ------------------------------------------------------------------

    fn paint_doctor(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
        actions: &mut Vec<UiAction>,
    ) {
        let mut column = Column::new(area, rtl);
        let hint_text = shared.text("DoctorHint");
        let hint = column.row_gap(0.0, 18.0);
        self.hints.icon(
            p,
            theme,
            &mut self.interaction,
            Id::new("doctor_hint"),
            hint,
            &hint_text,
            rtl,
        );

        let doctor_key = shared.snapshot.settings.Timezone.clone();
        if self.doctor_key.as_deref() != Some(&doctor_key) {
            // The selected zone changed (or the report is new): start a fresh sample window.
            self.doctor_anchor = Some(clock_reading());
            self.doctor = None;
            self.doctor_key = Some(doctor_key);
        }
        if self.doctor.is_none()
            && let Some(anchor) = self.doctor_anchor
        {
            self.doctor = Some(doctor::diagnose(
                &shared.snapshot.settings,
                &anchor,
                &clock_reading(),
                "",
            ));
        }
        if let Some(report) = &self.doctor {
            let overall = column.row_gap(12.0, 26.0);
            let overall_style = TextStyle::new(15.0, severity_color(theme, report.overall))
                .weight(600)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false);
            p.text(
                &shared.format(
                    "DoctorOverall",
                    &[&shared.text(severity_key(report.overall))],
                ),
                overall,
                &overall_style,
            );
            let message_style = TextStyle::new(13.0, theme.palette.text_primary).rtl(rtl);
            let chip_width = 100.0;
            let message_width = (area.width - chip_width - 8.0).max(80.0);
            for check in &report.checks {
                let measured = p.measure(&check.message, &message_style, message_width);
                let row = column.row_gap(8.0, measured.height.max(22.0));
                let chip_x = if rtl { row.right() - chip_width } else { row.x };
                let chip = Rect::new(chip_x, row.y, chip_width, 20.0);
                let chip_style = TextStyle::new(11.5, severity_color(theme, check.severity))
                    .weight(600)
                    .align(if rtl { HAlign::End } else { HAlign::Start })
                    .rtl(rtl)
                    .wrap(false);
                p.text(
                    &shared.text(severity_key(check.severity)),
                    chip,
                    &chip_style,
                );
                let message_x = if rtl { row.x } else { row.x + chip_width + 8.0 };
                let message = Rect::new(message_x, row.y, message_width, row.height);
                p.text(&check.message, message, &message_style);
            }
        }

        self.paint_watchdog(p, theme, shared, &mut column, rtl, actions);

        let button_row = column.row_gap(14.0, 30.0);
        let button_width = 170.0;
        let button_rect = Rect::new(
            if rtl {
                button_row.right() - button_width
            } else {
                button_row.x
            },
            button_row.y,
            button_width,
            button_row.height,
        );
        ui::button(
            p,
            theme,
            &mut self.interaction,
            Id::new("doctor-recalc"),
            button_rect,
            &shared.text("DoctorRecalculate"),
            ButtonKind::Secondary,
            rtl,
        );
        if self.interaction.was_clicked(Id::new("doctor-recalc")) {
            actions.push(UiAction::Recalculate);
            self.doctor = None;
        }
    }

    /// Watchdog findings below the clock checks: only actionable (warning/critical) rows are
    /// listed, each with its repair button. A healthy sample collapses to one line.
    fn paint_watchdog(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        column: &mut Column,
        rtl: bool,
        actions: &mut Vec<UiAction>,
    ) {
        let Some(report) = shared.snapshot.watchdog.clone() else {
            return;
        };
        let heading = column.row_gap(12.0, 20.0);
        ui::section_header(p, theme, heading, &shared.text("WatchdogHeading"), rtl);
        let actionable: Vec<_> = report.actionable().cloned().collect();
        if actionable.is_empty() {
            let row = column.row_gap(4.0, 20.0);
            p.text(
                &shared.text("WatchdogAllOk"),
                row,
                &TextStyle::new(12.0, theme.palette.text_secondary)
                    .rtl(rtl)
                    .wrap(false),
            );
            return;
        }
        for (index, finding) in actionable.into_iter().enumerate() {
            let row = column.row_gap(4.0, 28.0);
            let chip_width = 92.0;
            let chip = Rect::new(
                if rtl { row.right() - chip_width } else { row.x },
                row.y,
                chip_width,
                18.0,
            );
            p.text(
                &shared.text(severity_key(finding.severity)),
                chip,
                &TextStyle::new(11.0, severity_color(theme, finding.severity))
                    .weight(600)
                    .align(if rtl { HAlign::End } else { HAlign::Start })
                    .rtl(rtl)
                    .wrap(false),
            );
            let button_width = if finding.repair.is_some() { 190.0 } else { 0.0 };
            let text_width = (row.width - chip_width - button_width - 16.0).max(80.0);
            let text_x = if rtl {
                row.x + button_width + 8.0
            } else {
                row.x + chip_width + 8.0
            };
            p.text(
                &shared.text(watchdog_key(finding.id)),
                Rect::new(text_x, row.y, text_width, 20.0),
                &TextStyle::new(12.0, theme.palette.text_primary)
                    .rtl(rtl)
                    .wrap(false),
            );
            if let Some(repair) = finding.repair {
                let rect = Rect::new(
                    if rtl {
                        row.x
                    } else {
                        row.right() - button_width
                    },
                    row.y,
                    button_width,
                    26.0,
                );
                let id = Id::index("watchdog-repair", index);
                ui::button(
                    p,
                    theme,
                    &mut self.interaction,
                    id,
                    rect,
                    &shared.text(repair_key(repair)),
                    ButtonKind::Secondary,
                    rtl,
                );
                if self.interaction.was_clicked(id) {
                    actions.push(UiAction::Repair(repair));
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Playground
    // ------------------------------------------------------------------

    fn ensure_comparison(&mut self, shared: &SharedUi) {
        let key = format!(
            "{}|{}",
            schedule_key(&shared.snapshot.settings),
            Local::now().date_naive()
        );
        if self.comparison.is_some() && self.comparison_key.as_deref() == Some(&key) {
            return;
        }
        self.comparison_key = Some(key);
        let settings = &shared.snapshot.settings;
        let result = match (settings.Latitude, settings.Longitude) {
            (Some(latitude), Some(longitude)) => compare_methods(
                Local::now().date_naive(),
                latitude,
                longitude,
                &settings.Timezone,
                settings.AsrSchool,
                settings.HighLatitudeRule,
                settings.Method,
                &prayer_engine::CalculationMethod::ALL,
            )
            .map_err(|error| error_key(error.code()).to_string()),
            _ => Err("ErrMissingCoordinates".to_string()),
        };
        self.comparison = Some(result);
    }

    fn save_report(&mut self, shared: &SharedUi, csv: bool) {
        let report = match &self.comparison {
            Some(Ok(comparison)) if csv => Some((
                "playground-report.csv",
                app_core::playground::comparison_to_csv(comparison),
            )),
            Some(Ok(comparison)) => match app_core::playground::comparison_to_json(comparison) {
                Ok(json) => Some(("playground-report.json", json)),
                Err(error) => {
                    self.status = Some(shared.format("PlaygroundSaveFailed", &[&error]));
                    None
                }
            },
            _ => None,
        };
        let Some((name, contents)) = report else {
            return;
        };
        let path = self.data_dir.join(name);
        self.status = Some(match std::fs::write(&path, contents) {
            Ok(()) => shared.format("PlaygroundSaved", &[&path.display().to_string()]),
            Err(error) => shared.format("PlaygroundSaveFailed", &[&error.to_string()]),
        });
    }

    fn paint_playground(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
    ) {
        let mut column = Column::new(area, rtl);
        let hint_text = shared.text("PlaygroundHint");
        let hint = column.row_gap(0.0, 18.0);
        self.hints.icon(
            p,
            theme,
            &mut self.interaction,
            Id::new("playground_hint"),
            hint,
            &hint_text,
            rtl,
        );

        self.ensure_comparison(shared);
        let text = match &self.comparison {
            Some(Ok(comparison)) => app_core::playground::comparison_to_text(comparison),
            Some(Err(key)) => shared.format("PlaygroundUnavailable", &[&shared.text(key)]),
            None => String::new(),
        };
        let has_result = matches!(self.comparison, Some(Ok(_)));

        let rest = column.remaining();
        let remaining = column.row_gap(10.0, rest.height);
        let text_height = (remaining.height - 74.0).max(48.0);
        let text_area = Rect::new(remaining.x, remaining.y, remaining.width, text_height);
        p.push_clip(text_area);
        let text_style = TextStyle::new(11.5, theme.palette.text_primary)
            .rtl(false)
            .wrap(false);
        let line_height = p.line_height(11.5, 400);
        let lines = text.lines().count() as f32;
        let max_scroll = (lines * line_height - text_area.height).max(0.0);
        let wheel = self.interaction.take_wheel();
        self.scroll = (self.scroll - wheel * 40.0).clamp(0.0, max_scroll);
        let content = Rect::new(
            text_area.x,
            text_area.y - self.scroll,
            text_area.width,
            lines * line_height + line_height,
        );
        p.text(&text, content, &text_style);
        p.pop_clip();

        let mut bottom = Column::new(
            Rect::new(text_area.x, text_area.bottom() + 8.0, text_area.width, 66.0),
            rtl,
        );
        if has_result {
            let buttons = bottom.row(30.0);
            let csv = Rect::new(
                if rtl {
                    buttons.right() - 170.0
                } else {
                    buttons.x
                },
                buttons.y,
                170.0,
                buttons.height,
            );
            ui::button(
                p,
                theme,
                &mut self.interaction,
                Id::new("play-save-csv"),
                csv,
                &shared.text("PlaygroundSaveCsv"),
                ButtonKind::Secondary,
                rtl,
            );
            if self.interaction.was_clicked(Id::new("play-save-csv")) {
                self.save_report(shared, true);
            }
            let json = Rect::new(
                if rtl {
                    csv.x - 8.0 - 170.0
                } else {
                    csv.right() + 8.0
                },
                buttons.y,
                170.0,
                buttons.height,
            );
            ui::button(
                p,
                theme,
                &mut self.interaction,
                Id::new("play-save-json"),
                json,
                &shared.text("PlaygroundSaveJson"),
                ButtonKind::Secondary,
                rtl,
            );
            if self.interaction.was_clicked(Id::new("play-save-json")) {
                self.save_report(shared, false);
            }
        }
        if let Some(status) = &self.status {
            let row = bottom.row_gap(6.0, 20.0);
            p.text(
                status,
                row,
                &TextStyle::new(11.5, theme.palette.text_muted)
                    .rtl(rtl)
                    .wrap(false),
            );
        }
    }

    // ------------------------------------------------------------------
    // Privacy
    // ------------------------------------------------------------------

    fn paint_privacy(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
    ) {
        self.refresh_privacy(false);
        let summary = self.privacy.clone().unwrap_or_else(|| {
            privacy::privacy_summary(&privacy::runtime_policy(), &self.data_dir)
        });
        let mut column = Column::new(area, rtl);
        let body_style = TextStyle::new(13.0, theme.palette.text_primary).rtl(rtl);
        let muted_style = TextStyle::new(12.5, theme.palette.text_muted).rtl(rtl);
        let measure_row = |p: &mut Painter, column: &mut Column, text: &str, style: &TextStyle| {
            let measured = p.measure(text, style, area.width);
            column.row_gap(6.0, measured.height.max(18.0))
        };

        let heading = column.row(20.0);
        ui::section_header(
            p,
            theme,
            heading,
            &shared.text("PrivacyNetworkHeading"),
            rtl,
        );
        let strict_line = if summary.strict_offline {
            shared.text("PrivacyStrictOfflineOn")
        } else {
            shared.format(
                "PrivacyStrictOfflineOff",
                &[&summary.allowed_hosts.join(", ")],
            )
        };
        let row = measure_row(p, &mut column, &strict_line, &body_style);
        p.text(&strict_line, row, &body_style);
        let offline_note = shared.text("PrivacyOfflineNote");
        let row = measure_row(p, &mut column, &offline_note, &muted_style);
        p.text(&offline_note, row, &muted_style);

        let heading = column.row_gap(10.0, 20.0);
        ui::section_header(p, theme, heading, &shared.text("PrivacyDataHeading"), rtl);
        for store in &summary.stores {
            let exists = shared.text(if store.exists {
                "PrivacyExists"
            } else {
                "PrivacyMissing"
            });
            let line = shared.format("PrivacyStoreLine", &[&store.label, &exists, &store.purpose]);
            let row = measure_row(p, &mut column, &line, &muted_style);
            p.text(&line, row, &muted_style);
        }

        let heading = column.row_gap(10.0, 20.0);
        ui::section_header(p, theme, heading, &shared.text("PrivacyAuditHeading"), rtl);
        if self.audit.is_empty() {
            let empty = shared.text("PrivacyAuditEmpty");
            let row = measure_row(p, &mut column, &empty, &muted_style);
            p.text(&empty, row, &muted_style);
        } else {
            let lines: Vec<String> = self.audit.iter().map(|entry| entry.safe_line()).collect();
            for line in lines {
                let row = column.row_gap(2.0, 16.0);
                p.text(
                    &line,
                    row,
                    &TextStyle::new(11.5, theme.palette.text_secondary)
                        .rtl(false)
                        .wrap(false),
                );
            }
        }

        let buttons = column.row_gap(12.0, 32.0);
        let clear_audit = Rect::new(
            if rtl {
                buttons.right() - 150.0
            } else {
                buttons.x
            },
            buttons.y,
            150.0,
            buttons.height,
        );
        ui::button(
            p,
            theme,
            &mut self.interaction,
            Id::new("privacy-clear-audit"),
            clear_audit,
            &shared.text("PrivacyClearAudit"),
            ButtonKind::Secondary,
            rtl,
        );
        if self.interaction.was_clicked(Id::new("privacy-clear-audit")) {
            privacy::clear_runtime_audit();
            self.audit.clear();
            self.status = None;
        }
        let clear_caches = Rect::new(
            if rtl {
                clear_audit.x - 8.0 - 200.0
            } else {
                clear_audit.right() + 8.0
            },
            buttons.y,
            200.0,
            buttons.height,
        );
        ui::button(
            p,
            theme,
            &mut self.interaction,
            Id::new("privacy-clear-caches"),
            clear_caches,
            &shared.text("PrivacyClearCaches"),
            ButtonKind::Secondary,
            rtl,
        );
        if self
            .interaction
            .was_clicked(Id::new("privacy-clear-caches"))
        {
            let paths: Vec<PathBuf> = ["today.json", "schedule-cache.json", "alerts.json"]
                .into_iter()
                .map(|name| self.data_dir.join(name))
                .collect();
            let result = privacy::clear_files(&paths);
            self.status = if result.failed.is_empty() {
                Some(shared.format("PrivacyCleared", &[&result.deleted.len().to_string()]))
            } else {
                let failed = result
                    .failed
                    .iter()
                    .map(|(path, _)| path.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                Some(shared.format("PrivacyClearFailed", &[&failed]))
            };
            self.refresh_privacy(true);
        }
        let export = Rect::new(
            if rtl {
                clear_caches.x - 8.0 - 160.0
            } else {
                clear_caches.right() + 8.0
            },
            buttons.y,
            160.0,
            buttons.height,
        );
        ui::button(
            p,
            theme,
            &mut self.interaction,
            Id::new("privacy-export"),
            export,
            &shared.text("PrivacyExportDiagnostics"),
            ButtonKind::Primary,
            rtl,
        );
        if self.interaction.was_clicked(Id::new("privacy-export")) {
            let report = diagnostics_report(
                &shared.snapshot.settings,
                &self.audit,
                shared.snapshot.watchdog.as_ref(),
                Utc::now(),
            );
            self.diagnostics = Some(DiagnosticsPreview {
                text: report.redacted_text(),
                json: report.redacted_json(),
            });
        }
        if let Some(status) = &self.status {
            let row = column.row_gap(6.0, 18.0);
            p.text(
                status,
                row,
                &TextStyle::new(11.5, theme.palette.text_muted)
                    .rtl(rtl)
                    .wrap(false),
            );
        }
        let scope = shared.text("PrivacyClearScope");
        let row = measure_row(p, &mut column, &scope, &muted_style);
        p.text(&scope, row, &muted_style);
    }
}

impl ToolsScreen {
    /// Switches the active tab from outside (main-window navigation).
    pub fn set_view(&mut self, view: ToolsView) {
        if self.view != view {
            self.view = view;
            self.on_view_changed();
        }
    }

    /// Paints the Tools tab bar and the active page inside an arbitrary rectangle (used by the
    /// unified main window).
    pub fn paint_embedded(
        &mut self,
        p: &mut Painter,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
    ) -> Vec<UiAction> {
        let mut actions = Vec::new();
        self.interaction.begin_frame();
        self.hints.begin();
        let theme = shared.snapshot.theme();
        let tabs = Rect::new(area.x, area.y, area.width, 32.0);
        for (index, view) in ToolsView::ALL.iter().enumerate() {
            let x = if rtl {
                tabs.right() - (index as f32 + 1.0) * TAB_WIDTH - index as f32 * TAB_GAP
            } else {
                tabs.x + index as f32 * (TAB_WIDTH + TAB_GAP)
            };
            let rect = Rect::new(x, tabs.y, TAB_WIDTH, tabs.height);
            let id = Id::index("tools-tab", index);
            let kind = if *view == self.view {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            };
            ui::button(
                p,
                &theme,
                &mut self.interaction,
                id,
                rect,
                &shared.text(view.label_key()),
                kind,
                rtl,
            );
            if self.interaction.was_clicked(id) && self.view != *view {
                self.view = *view;
                self.on_view_changed();
            }
        }

        let content = Rect::new(
            area.x,
            tabs.bottom() + 10.0,
            area.width,
            (area.bottom() - tabs.bottom() - 10.0).max(0.0),
        );
        ui::card(p, &theme, content, theme.palette.card, theme.palette.border);
        let inner = content.inset(Insets::all(18.0));
        p.push_clip(inner);
        match self.view {
            ToolsView::Calendar => self.paint_calendar(p, &theme, shared, inner, rtl),
            ToolsView::Doctor => self.paint_doctor(p, &theme, shared, inner, rtl, &mut actions),
            ToolsView::Playground => self.paint_playground(p, &theme, shared, inner, rtl),
            ToolsView::Privacy => self.paint_privacy(p, &theme, shared, inner, rtl),
        }
        p.pop_clip();
        self.hints.paint(p, &theme, area, rtl);
        self.paint_diagnostics_modal(p, &theme, shared, area, rtl);
        actions
    }

    fn paint_diagnostics_modal(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        full: Rect,
        rtl: bool,
    ) {
        let Some(preview) = self.diagnostics.clone() else {
            return;
        };
        self.hints.begin();
        p.fill_rect(full, crate::color::Color::new(0, 0, 0, 150));
        let width = (full.width - 96.0).clamp(320.0, 640.0);
        let height = (full.height - 96.0).clamp(240.0, 460.0);
        let panel = Rect::new(
            full.x + (full.width - width) / 2.0,
            full.y + (full.height - height) / 2.0,
            width,
            height,
        );
        p.fill_round_rect(panel, theme.radius_card, theme.palette.card);
        p.stroke_round_rect(panel, theme.radius_card, theme.gold, 1.0);
        let inner = panel.inset(Insets::all(20.0));
        let title = Rect::new(inner.x, inner.y, inner.width, 24.0);
        p.text(
            &shared.text("DiagnosticsPreviewTitle"),
            title,
            &TextStyle::new(16.0, theme.gold)
                .weight(600)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );
        let hint_text = shared.text("DiagnosticsPreviewHint");
        let hint = Rect::new(inner.x, title.bottom() + 4.0, inner.width, 18.0);
        self.hints.icon(
            p,
            theme,
            &mut self.interaction,
            Id::new("diagnostics_hint"),
            hint,
            &hint_text,
            rtl,
        );

        let buttons = Rect::new(inner.x, inner.bottom() - 30.0, inner.width, 30.0);
        let body = Rect::new(
            inner.x,
            hint.bottom() + 8.0,
            inner.width,
            (buttons.y - hint.bottom() - 16.0).max(40.0),
        );
        p.fill_rect(body, theme.palette.field);
        p.stroke_round_rect(body, theme.radius_small, theme.palette.border, 1.0);
        let text_area = body.inset(Insets::all(8.0));
        p.push_clip(text_area);
        p.text(
            &preview.text,
            text_area,
            &TextStyle::new(11.0, theme.palette.text_primary)
                .rtl(false)
                .wrap(false),
        );
        p.pop_clip();

        // Registered after the page, so the backdrop wins over any control behind the dialog;
        // the two buttons are registered after the backdrop and win over it.
        self.interaction.register(Id::new("diag-dismiss"), full);
        let cancel = Rect::new(
            if rtl {
                buttons.x
            } else {
                buttons.right() - 100.0
            },
            buttons.y,
            100.0,
            buttons.height,
        );
        let save = Rect::new(
            if rtl {
                buttons.right() - 100.0
            } else {
                buttons.x
            },
            buttons.y,
            100.0,
            buttons.height,
        );
        ui::button(
            p,
            theme,
            &mut self.interaction,
            Id::new("diag-save"),
            save,
            &shared.text("Save"),
            ButtonKind::Primary,
            rtl,
        );
        ui::button(
            p,
            theme,
            &mut self.interaction,
            Id::new("diag-cancel"),
            cancel,
            &shared.text("Cancel"),
            ButtonKind::Secondary,
            rtl,
        );
        if self.interaction.was_clicked(Id::new("diag-save")) {
            if let Some(preview) = self.diagnostics.take() {
                let name = format!("diagnostics-{}.json", Utc::now().format("%Y%m%d-%H%M%S"));
                let path = self.data_dir.join(name);
                self.status = Some(match std::fs::write(&path, preview.json) {
                    Ok(()) => {
                        shared.format("PrivacyDiagnosticsSaved", &[&path.display().to_string()])
                    }
                    Err(error) => shared.format("PrivacyDiagnosticsFailed", &[&error.to_string()]),
                });
            }
        } else if self.interaction.was_clicked(Id::new("diag-cancel"))
            || self.interaction.was_clicked(Id::new("diag-dismiss"))
        {
            self.diagnostics = None;
        }
        self.hints.paint(p, theme, panel, rtl);
    }
}

impl Screen for ToolsScreen {
    fn paint(&mut self, p: &mut Painter, shared: &SharedUi) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let rtl = shared.rtl();
        let theme = shared.snapshot.theme();
        let full = Rect::from_size(p.size());
        p.clear(theme.palette.window);
        ui::app_background(p, &theme, full);
        self.interaction.begin_frame();
        self.hints.begin();

        let header = Rect::new(
            full.x + PADDING,
            full.y + 18.0,
            full.width - PADDING * 2.0,
            30.0,
        );
        let title_style = TextStyle::new(20.0, theme.gold)
            .weight(600)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(&shared.text("ToolsTitle"), header, &title_style);

        let tabs = Rect::new(
            full.x + PADDING,
            header.bottom() + 10.0,
            full.width - PADDING * 2.0,
            32.0,
        );
        for (index, view) in ToolsView::ALL.iter().enumerate() {
            let x = if rtl {
                tabs.right() - (index as f32 + 1.0) * TAB_WIDTH - index as f32 * TAB_GAP
            } else {
                tabs.x + index as f32 * (TAB_WIDTH + TAB_GAP)
            };
            let rect = Rect::new(x, tabs.y, TAB_WIDTH, tabs.height);
            let id = Id::index("tools-tab", index);
            let kind = if *view == self.view {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            };
            ui::button(
                p,
                &theme,
                &mut self.interaction,
                id,
                rect,
                &shared.text(view.label_key()),
                kind,
                rtl,
            );
            if self.interaction.was_clicked(id) && self.view != *view {
                self.view = *view;
                self.on_view_changed();
            }
        }

        let content = Rect::new(
            full.x + PADDING,
            tabs.bottom() + 12.0,
            full.width - PADDING * 2.0,
            (full.bottom() - tabs.bottom() - 12.0 - PADDING).max(0.0),
        );
        ui::card(p, &theme, content, theme.palette.card, theme.palette.border);
        let inner = content.inset(Insets::all(18.0));
        p.push_clip(inner);
        match self.view {
            ToolsView::Calendar => self.paint_calendar(p, &theme, shared, inner, rtl),
            ToolsView::Doctor => self.paint_doctor(p, &theme, shared, inner, rtl, &mut actions),
            ToolsView::Playground => self.paint_playground(p, &theme, shared, inner, rtl),
            ToolsView::Privacy => self.paint_privacy(p, &theme, shared, inner, rtl),
        }
        p.pop_clip();
        self.hints.paint(p, &theme, content, rtl);

        self.paint_diagnostics_modal(p, &theme, shared, full, rtl);

        actions
    }

    fn event(&mut self, event: &UiEvent, _shared: &SharedUi) -> Vec<UiAction> {
        self.interaction.on_event(event);
        let mut actions = Vec::new();
        match event {
            UiEvent::KeyDown { vk } if *vk == 0x1B => {
                if self.diagnostics.is_some() {
                    self.diagnostics = None;
                } else {
                    actions.push(UiAction::Close(WindowKind::Tools));
                }
            }
            UiEvent::Message { msg, .. } if *msg == 0x0010 => {
                actions.push(UiAction::Close(WindowKind::Tools))
            }
            _ => {}
        }
        actions
    }

    fn close_behavior(&self) -> CloseBehavior {
        CloseBehavior::Destroy
    }

    fn timer_ms(&self) -> Option<u32> {
        // Keeps the privacy audit list and the wall-clock display current while open.
        Some(1000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn month_grid_follows_the_first_weekday_and_pads_to_whole_weeks() {
        // 1 December 2026 is a Tuesday, so one leading Monday padding cell.
        let grid = month_grid(date(2026, 12, 15), WeekStartsOn::Monday);
        assert_eq!(grid.len() % 7, 0);
        assert_eq!(grid[0], None);
        assert_eq!(grid[1], Some(date(2026, 12, 1)));
        assert_eq!(grid[31], Some(date(2026, 12, 31)));
        assert_eq!(grid[32], None);

        // February 2026 starts on a Sunday: six leading padding cells.
        let grid = month_grid(date(2026, 2, 10), WeekStartsOn::Monday);
        assert_eq!(grid[..6], [None; 6]);
        assert_eq!(grid[6], Some(date(2026, 2, 1)));
        assert_eq!(grid.iter().flatten().count(), 28);

        // Sunday-first shifts the same month by one cell, Saturday-first by six.
        let sunday = month_grid(date(2026, 12, 15), WeekStartsOn::Sunday);
        assert_eq!(sunday[2], Some(date(2026, 12, 1)));
        let saturday = month_grid(date(2026, 12, 15), WeekStartsOn::Saturday);
        assert_eq!(saturday[3], Some(date(2026, 12, 1)));
    }

    #[test]
    fn shift_month_crosses_year_boundaries_both_ways() {
        let december = date(2026, 12, 1);
        assert_eq!(shift_month(december, 1), date(2027, 1, 1));
        assert_eq!(shift_month(december, -1), date(2026, 11, 1));
        assert_eq!(shift_month(december, 12), date(2027, 12, 1));
        assert_eq!(shift_month(december, -12), date(2025, 12, 1));
        assert_eq!(shift_month(date(2026, 1, 1), -1), date(2025, 12, 1));
        assert_eq!(month_start(date(2026, 7, 19)), date(2026, 7, 1));
    }

    #[test]
    fn ordered_prayers_follow_canonical_order_and_skip_missing() {
        let mut times = BTreeMap::new();
        times.insert(
            PrayerName::Isha,
            date(2026, 12, 22).and_hms_opt(19, 30, 0).unwrap(),
        );
        times.insert(
            PrayerName::Fajr,
            date(2026, 12, 22).and_hms_opt(6, 0, 0).unwrap(),
        );
        times.insert(
            PrayerName::Maghrib,
            date(2026, 12, 22).and_hms_opt(17, 5, 0).unwrap(),
        );
        let rows = ordered_prayers(&times);
        let names: Vec<PrayerName> = rows.iter().map(|(prayer, _)| *prayer).collect();
        assert_eq!(
            names,
            vec![PrayerName::Fajr, PrayerName::Maghrib, PrayerName::Isha]
        );
    }

    #[test]
    fn schedule_key_tracks_every_input_that_changes_times() {
        use prayer_engine::CalculationMethod;
        let base = AppSettings::default();
        assert_eq!(schedule_key(&base), schedule_key(&base.clone()));
        let mut moved = base.clone();
        moved.Latitude = Some(1.0);
        assert_ne!(schedule_key(&base), schedule_key(&moved));
        let mut method = base.clone();
        method.Method = CalculationMethod::Karachi;
        assert_ne!(schedule_key(&base), schedule_key(&method));
        let mut adjusted = base;
        adjusted.Adjustments.Fajr = 3;
        assert_ne!(
            schedule_key(&AppSettings::default()),
            schedule_key(&adjusted)
        );
    }

    #[test]
    fn every_calculation_error_code_maps_to_a_localized_error() {
        for code in [
            "invalid_coordinates",
            "invalid_timezone",
            "invalid_method",
            "no_solar_solution",
            "unresolved_prayer",
        ] {
            let key = error_key(code);
            assert!(key.starts_with("Err"), "{code} -> {key}");
            assert!(!key.ends_with('_'), "{code} -> {key}");
        }
        assert_eq!(error_key("invalid_coordinates"), "ErrMissingCoordinates");
        assert_eq!(error_key("invalid_timezone"), "ErrInvalidTimezone");
        assert_eq!(error_key("no_solar_solution"), "ErrCalculationFailed");
    }

    #[test]
    fn week_start_aligns_to_the_preference() {
        // 22 December 2026 is a Tuesday.
        let day = date(2026, 12, 22);
        assert_eq!(week_start(day, WeekStartsOn::Monday), date(2026, 12, 21));
        assert_eq!(week_start(day, WeekStartsOn::Sunday), date(2026, 12, 20));
        assert_eq!(week_start(day, WeekStartsOn::Saturday), date(2026, 12, 19));
        // The start day itself is returned unchanged.
        assert_eq!(
            week_start(date(2026, 12, 21), WeekStartsOn::Monday),
            date(2026, 12, 21)
        );
    }

    #[test]
    fn civil_week_crosses_month_and_year_boundaries() {
        let week = civil_week(date(2026, 12, 28));
        assert_eq!(week[0], date(2026, 12, 28));
        assert_eq!(week[6], date(2027, 1, 3));
    }

    #[test]
    fn civil_week_is_seven_consecutive_dates() {
        let week = civil_week(date(2026, 3, 8));
        for pair in week.windows(2) {
            assert_eq!(pair[1] - pair[0], Duration::days(1));
        }
    }

    #[test]
    fn diagnostics_redact_location_and_never_contain_sentinels() {
        use app_core::privacy::AuditOutcome;

        let settings = AppSettings {
            City: "SENTINEL_CITY".into(),
            Country: "SENTINEL_COUNTRY".into(),
            Timezone: "SENTINEL_ZONE".into(),
            Latitude: Some(12.3456),
            Longitude: Some(65.4321),
            Language: "ar".into(),
            ..AppSettings::default()
        };
        let audit = vec![AuditEntry {
            at_utc: Utc::now(),
            purpose: "test".into(),
            origin: "api.aladhan.com".into(),
            path: "/v1/timings".into(),
            outcome: AuditOutcome::Allowed,
        }];
        let report = diagnostics_report(&settings, &audit, None, Utc::now());
        let json = report.redacted_json();
        let text = report.redacted_text();
        for sentinel in [
            "SENTINEL_CITY",
            "SENTINEL_COUNTRY",
            "SENTINEL_ZONE",
            "12.3456",
            "65.4321",
        ] {
            assert!(!json.contains(sentinel), "{sentinel} leaked into {json}");
            assert!(!text.contains(sentinel), "{sentinel} leaked into {text}");
        }
        assert!(json.contains("\"city\":\"<redacted>\""));
        assert!(text.contains("city: <redacted>"));
        // Public, non-identifying facts survive the redaction.
        assert!(json.contains("api.aladhan.com"));
        assert!(json.contains("app_version"));
        assert!(json.contains("allowed_hosts"));
    }

    #[test]
    fn diagnostics_include_watchdog_health_without_private_data() {
        let settings = AppSettings::default();
        let watchdog = app_core::watchdog::evaluate(
            &app_core::watchdog::WatchdogInputs {
                notifications: app_core::watchdog::NotificationPermission::DisabledForApplication,
                heartbeat_age_seconds: Some(
                    app_core::watchdog::DEFAULT_HEARTBEAT_STALE_SECONDS + 1,
                ),
                ..app_core::watchdog::WatchdogInputs::default()
            },
            Utc::now(),
        );
        let report = diagnostics_report(&settings, &[], Some(&watchdog), Utc::now());
        let json = report.redacted_json();
        let text = report.redacted_text();
        assert!(json.contains("watchdog_overall"));
        assert!(json.contains("\"watchdog_overall\":\"critical\""));
        assert!(json.contains("watchdog_notification_permission"));
        assert!(json.contains("watchdog_scheduler_heartbeat"));
        assert!(json.contains("open_notification_settings"));
        assert!(json.contains("restart_scheduler"));
        assert!(text.contains("watchdog_overall: critical"));
        // The diagnostic carries no location, path or audio file data.
        assert!(!json.contains("latitude"));
        assert!(!json.contains("C:\\"));
    }

    #[test]
    fn every_watchdog_check_and_repair_has_a_distinct_localization_key() {
        let mut check_keys: Vec<&str> =
            WatchdogCheckId::ALL.into_iter().map(watchdog_key).collect();
        check_keys.sort_unstable();
        check_keys.dedup();
        assert_eq!(check_keys.len(), WatchdogCheckId::ALL.len());
        assert!(check_keys.iter().all(|key| key.starts_with("Watchdog_")));

        let repairs = [
            RepairAction::OpenNotificationSettings,
            RepairAction::SendTestNotification,
            RepairAction::ReRegisterStartup,
            RepairAction::ChooseSoundFile,
            RepairAction::RestartScheduler,
            RepairAction::OpenDiagnostics,
            RepairAction::ReRegisterNotificationIdentity,
        ];
        let mut repair_keys: Vec<&str> = repairs.into_iter().map(repair_key).collect();
        repair_keys.sort_unstable();
        repair_keys.dedup();
        assert_eq!(repair_keys.len(), repairs.len());
        assert!(repair_keys.iter().all(|key| key.starts_with("Repair")));
    }

    #[test]
    fn every_severity_has_a_distinct_localization_key() {
        let keys: Vec<&str> = [
            CheckSeverity::Pass,
            CheckSeverity::Info,
            CheckSeverity::Warning,
            CheckSeverity::Critical,
        ]
        .into_iter()
        .map(severity_key)
        .collect();
        assert_eq!(
            keys,
            vec![
                "Severity_pass",
                "Severity_info",
                "Severity_warning",
                "Severity_critical"
            ]
        );
    }
}
