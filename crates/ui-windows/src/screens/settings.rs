//! Settings window: sidebar navigation with General, Prayer Times, Notifications and Appearance
//! pages. Ported from `SettingsWindow.xaml` / `.xaml.cs`; the About page lives in the main
//! window's own About section.

use prayer_engine::{
    AsrSchool, CalculationMethod, HighLatitudeRule, NextPrayerDisplay, NumeralStyle, PrayerName,
    SoundChoice, TaskbarClickAction, TaskbarSide, TaskbarTemplate, TimeFormatPreference,
    WeekStartsOn,
};
use settings::AppSettings;
use std::time::{Duration, Instant};

use crate::dropdown::DropdownList;
use crate::geometry::{Column, HAlign, Insets, Rect, VAlign, split_columns};
use crate::painter::{Painter, TextStyle};
use crate::shared::{SharedUi, UiAction};
use crate::theme::{self, Theme};
use crate::ui::{self, ButtonKind, Id, Interaction};
use crate::window::{CloseBehavior, Screen, UiEvent};

const SIDEBAR_WIDTH: f32 = 216.0;
const PADDING: f32 = 26.0;
/// Quiet period after the last edit before it is saved automatically.
const AUTO_SAVE_DELAY: Duration = Duration::from_millis(800);
/// How long the footer status line ("Settings saved.") stays visible.
const STATUS_LIFETIME: Duration = Duration::from_secs(4);

/// Splits a content area into two equal columns; the first is on the reading side (right for
/// right-to-left languages) so the layout mirrors naturally.
/// Height of one imported-sound row: 24 px buttons plus 6 px breathing room between rows.
const SOUND_ROW_HEIGHT: f32 = 30.0;
/// Height of the Alerts/Sound row on the Notifications page; the imported-sound card fills the
/// rest of the page and scrolls inside itself.
const NOTIFY_TOP_HEIGHT: f32 = 360.0;

/// Shortens an imported-sound file name so it fits the row next to its buttons.
fn short_sound_name(name: &str, width: f32) -> String {
    // Roughly 6.2 px per character at 12 px Segoe UI.
    let max = ((width / 6.2).floor() as usize).max(4);
    if name.chars().count() <= max {
        return name.to_string();
    }
    let mut short: String = name.chars().take(max.saturating_sub(1)).collect();
    short.push('…');
    short
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    General,
    PrayerTimes,
    Notifications,
    Appearance,
}

impl Page {
    const ALL: [Page; 4] = [
        Page::General,
        Page::PrayerTimes,
        Page::Notifications,
        Page::Appearance,
    ];

    fn label_key(self) -> &'static str {
        match self {
            Page::General => "NavGeneral",
            Page::PrayerTimes => "NavPrayerTimes",
            Page::Notifications => "NavNotifications",
            Page::Appearance => "NavAppearance",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Language,
    Method,
    Asr,
    HighLatitude,
    TimeFormat,
    NextDisplay,
    TaskbarSide,
    Reminder,
    AfterReminder,
    Theme,
    Numerals,
    WeekStart,
    WidgetTemplate,
    WidgetClick,
}

struct Dropdown {
    target: Target,
    list: DropdownList,
}

pub struct SettingsScreen {
    interaction: Interaction,
    draft: AppSettings,
    page: Page,
    dropdown: Option<Dropdown>,
    scroll: f32,
    content_height: f32,
    status: Option<(String, bool)>,
    /// When the status line was set, so it can fade out on its own.
    status_at: Option<Instant>,
    credits_open: bool,
    /// Location picked in the modal Location dialog but not saved yet.
    pending_location: Option<prayer_engine::LocationSelection>,
    /// Settings as last handed to the controller, used to detect edits for automatic saving.
    saved: AppSettings,
    /// First moment the current unsaved edit was noticed; the save waits for a quiet period.
    dirty_since: Option<Instant>,
    /// Height of the scrolling page viewport, so wheel scrolling uses the real layout.
    viewport_height: f32,
    /// Area an open dropdown must stay inside (the scrolling page viewport, so it never covers
    /// the page tabs or the footer with the Save button and status line).
    dropdown_bounds: Rect,
    /// Deferred tooltips of the `?` hint icons, drawn after the page so nothing covers them.
    hints: ui::Hints,
    /// Height of the imported-sound list viewport and its content (for wheel scrolling).
    sound_list_bounds: Rect,
    sound_list_content: f32,
    /// Scroll offset inside the imported-sound card (the page itself does not scroll).
    sound_scroll: f32,
    /// Page height painted by the Notifications page (it never scrolls).
    notifications_height: f32,
    /// Last observed custom-sound import counter; a change is adopted into the draft so the
    /// debounced auto-save never overwrites a freshly imported sound with stale values.
    sound_imports: Option<u32>,
    /// Running index for hint ids inside one paint pass.
    hint_seq: usize,
}

impl SettingsScreen {
    pub fn new(settings: AppSettings) -> Self {
        Self {
            interaction: Interaction::default(),
            saved: settings.clone(),
            draft: settings,
            page: Page::General,
            dropdown: None,
            scroll: 0.0,
            content_height: 0.0,
            status: None,
            status_at: None,
            credits_open: false,
            pending_location: None,
            dirty_since: None,
            viewport_height: 600.0,
            dropdown_bounds: Rect::default(),
            hints: ui::Hints::default(),
            sound_list_bounds: Rect::default(),
            sound_list_content: 0.0,
            sound_scroll: 0.0,
            notifications_height: 0.0,
            sound_imports: None,
            hint_seq: 0,
        }
    }

    fn theme(&self) -> Theme {
        Theme::from_settings(
            &self.draft.Theme,
            &self.draft.AccentColor,
            self.draft.RoundedCorners,
        )
        .with_cards(self.draft.ShowCards)
    }

    fn apply_dropdown(&mut self, target: Target, index: usize) {
        match target {
            Target::Language => {
                self.draft.Language = if index == 1 { "ar" } else { "en" }.to_string();
            }
            Target::Method => self.draft.Method = CalculationMethod::ALL[index],
            Target::Asr => self.draft.AsrSchool = AsrSchool::ALL[index],
            Target::HighLatitude => self.draft.HighLatitudeRule = HighLatitudeRule::ALL[index],
            Target::TimeFormat => self.draft.TimeFormat = TimeFormatPreference::ALL[index],
            Target::NextDisplay => self.draft.NextPrayerDisplay = NextPrayerDisplay::ALL[index],
            Target::TaskbarSide => self.draft.TaskbarSide = TaskbarSide::ALL[index.min(2)],
            Target::Reminder => {
                self.draft.ReminderMinutes = [2, 5, 10, 15, 30][index.min(4)];
            }
            Target::AfterReminder => {
                self.draft.AfterNotificationMinutes = [5, 10, 15, 20, 30][index.min(4)];
            }
            Target::Theme => {
                self.draft.Theme = theme::THEMES[index.min(theme::THEMES.len() - 1)].to_string();
            }
            Target::Numerals => {
                self.draft.NumeralStyle = NumeralStyle::ALL[index.min(NumeralStyle::ALL.len() - 1)];
            }
            Target::WeekStart => {
                self.draft.WeekStartsOn = WeekStartsOn::ALL[index.min(WeekStartsOn::ALL.len() - 1)];
            }
            Target::WidgetTemplate => {
                self.draft.TaskbarTemplate =
                    TaskbarTemplate::ALL[index.min(TaskbarTemplate::ALL.len() - 1)];
            }
            Target::WidgetClick => {
                self.draft.TaskbarClickAction =
                    TaskbarClickAction::ALL[index.min(TaskbarClickAction::ALL.len() - 1)];
            }
        }
    }

    // ------------------------------------------------------------------
    // Drawing helpers
    // ------------------------------------------------------------------

    fn card_begin(&self, p: &mut Painter, theme: &Theme, rect: Rect) {
        ui::card(p, theme, rect, theme.palette.card, theme.palette.border);
    }

    #[allow(clippy::too_many_arguments)]
    fn check(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        rect: Rect,
        id: Id,
        label: &str,
        value: &mut bool,
        rtl: bool,
    ) {
        self.check_hinted(p, theme, rect, id, label, value, None, rtl);
    }

    /// Checkbox with an inline `?` hint right after its label (hover or click shows `hint`).
    #[allow(clippy::too_many_arguments)]
    fn check_hinted(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        rect: Rect,
        id: Id,
        label: &str,
        value: &mut bool,
        hint: Option<&str>,
        rtl: bool,
    ) {
        ui::checkbox(
            p,
            theme,
            &mut self.interaction,
            id,
            rect,
            *value,
            label,
            rtl,
        );
        if let Some(text) = hint {
            let edge = ui::checkbox_hint_x(p, theme, rect, label, rtl);
            let icon = Rect::new(edge, rect.y, 14.0, rect.height);
            let hint_id = Id::index("hint", self.hint_seq);
            self.hint_seq += 1;
            self.hints
                .icon(p, theme, &mut self.interaction, hint_id, icon, text, false);
        }
        if self.interaction.was_clicked(id) {
            *value = !*value;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn combo_row(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        column: &mut Column,
        id: Id,
        target: Target,
        label: &str,
        value: &str,
        options: Vec<String>,
        selected: usize,
    ) {
        let rtl = shared.rtl();
        let label_rect = column.row(20.0);
        let style = TextStyle::new(12.5, theme.palette.text_secondary)
            .align(HAlign::Start)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(label, label_rect, &style);
        let field = column.row_gap(2.0, 34.0);
        ui::combo(
            p,
            theme,
            &mut self.interaction,
            id,
            field,
            value,
            self.dropdown.as_ref().is_some_and(|d| d.target == target),
            rtl,
        );
        if self.interaction.was_clicked(id) {
            if self.dropdown.as_ref().is_some_and(|d| d.target == target) {
                self.dropdown = None;
            } else {
                self.dropdown = Some(Dropdown {
                    target,
                    list: DropdownList::new(field, options, selected),
                });
            }
        }
        column.row_gap(0.0, 10.0);
    }

    fn paint_dropdown(&mut self, p: &mut Painter, theme: &Theme, rtl: bool) {
        let Some(mut dropdown) = self.dropdown.take() else {
            return;
        };
        dropdown.list.layout(self.dropdown_bounds);
        match dropdown.list.paint(p, theme, &mut self.interaction, rtl) {
            Some(index) => self.apply_dropdown(dropdown.target, index),
            // Outside clicks are dismissed in `event` (empty space produces no `clicked` id).
            None => self.dropdown = Some(dropdown),
        }
    }

    fn field_label(&self, p: &mut Painter, theme: &Theme, rect: Rect, text: &str, rtl: bool) {
        let style = TextStyle::new(12.5, theme.palette.text_secondary)
            .align(HAlign::Start)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(text, rect, &style);
    }

    /// Draws a `?` hint icon inside `rect`; its explanation appears on hover or click.
    /// Shows a status line in the footer; it clears itself after [`STATUS_LIFETIME`].
    fn set_status(&mut self, text: String, error: bool) {
        self.status = Some((text, error));
        self.status_at = Some(Instant::now());
    }

    /// Clears the footer status once its lifetime elapsed (the 1 s window timer repaints).
    fn expire_status(&mut self) {
        if self
            .status_at
            .is_some_and(|at| at.elapsed() >= STATUS_LIFETIME)
        {
            self.status = None;
            self.status_at = None;
        }
    }

    /// Moves one prayer adjustment by `delta`, clamped to the supported -30..=30 minutes.
    fn step_adjustment(&mut self, prayer: PrayerName, delta: i32) {
        let value = (self.draft.Adjustments.get(prayer) + delta).clamp(-30, 30);
        self.draft.Adjustments.set(prayer, value);
    }

    fn hint(&self, p: &mut Painter, theme: &Theme, rect: Rect, text: &str, rtl: bool) -> f32 {
        let style = TextStyle::new(12.0, theme.palette.text_muted).rtl(rtl);
        p.text(text, rect, &style).height.max(16.0)
    }

    /// Allocates exactly the height a hint needs at the current column width, then draws it.
    fn hint_auto(
        &self,
        p: &mut Painter,
        theme: &Theme,
        column: &mut Column,
        text: &str,
        rtl: bool,
    ) -> Rect {
        let style = TextStyle::new(12.0, theme.palette.text_muted).rtl(rtl);
        let width = column.remaining().width.max(1.0);
        let height = p.measure(text, &style, width).height.max(16.0);
        let row = column.row(height);
        p.text(text, row, &style);
        row
    }

    // ------------------------------------------------------------------
    // Pages
    // ------------------------------------------------------------------

    fn paint_general(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
    ) {
        let (first, second) = split_columns(area, 14.0, rtl);
        let mut column = Column::new(first, rtl);
        // -------- General --------
        let card = column.row(430.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionGeneral"), rtl);
        // Language: the same English/العربية choice as Onboarding; applied on Save (the open
        // window re-localizes live when the saved language changes).
        let languages = vec!["English".to_string(), "العربية".to_string()];
        let language_index = usize::from(self.draft.Language == "ar");
        let language_value = languages[language_index].clone();
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("language"),
            Target::Language,
            &shared.text("LanguageLabel"),
            &language_value,
            languages,
            language_index,
        );
        for (id, key) in [
            ("start_windows", "StartWithWindows"),
            ("start_minimized", "StartMinimized"),
            ("show_taskbar", "ShowInTaskbar"),
        ] {
            let row = c.row(28.0);
            let label = shared.text(key);
            let mut value = match id {
                "start_windows" => self.draft.StartWithWindows,
                "start_minimized" => self.draft.StartMinimized,
                _ => self.draft.ShowInTaskbar,
            };
            self.check(p, theme, row, Id::new(id), &label, &mut value, rtl);
            match id {
                "start_windows" => self.draft.StartWithWindows = value,
                "start_minimized" => self.draft.StartMinimized = value,
                _ => self.draft.ShowInTaskbar = value,
            }
        }
        let strict_row = c.row(28.0);
        let strict_label = shared.text("StrictOfflineMode");
        let mut strict_value = self.draft.StrictOfflineMode;
        self.check_hinted(
            p,
            theme,
            strict_row,
            Id::new("strict_offline"),
            &strict_label,
            &mut strict_value,
            Some(&shared.text("StrictOfflineHint")),
            rtl,
        );
        self.draft.StrictOfflineMode = strict_value;
        let formats: Vec<String> = TimeFormatPreference::ALL
            .iter()
            .map(|value| shared.text(&value.localization_key()))
            .collect();
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("time_format"),
            Target::TimeFormat,
            &shared.text("TimeFormatLabel"),
            &formats[self.draft.TimeFormat as usize].clone(),
            formats,
            TimeFormatPreference::ALL
                .iter()
                .position(|v| *v == self.draft.TimeFormat)
                .unwrap_or(0),
        );
        let displays: Vec<String> = NextPrayerDisplay::ALL
            .iter()
            .map(|value| shared.text(&value.localization_key()))
            .collect();
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("next_display"),
            Target::NextDisplay,
            &shared.text("NextPrayerDisplayLabel"),
            &displays[self.draft.NextPrayerDisplay as usize].clone(),
            displays,
            NextPrayerDisplay::ALL
                .iter()
                .position(|v| *v == self.draft.NextPrayerDisplay)
                .unwrap_or(0),
        );

        // -------- Taskbar --------
        let mut column = Column::new(second, rtl);
        // Same height as the left card so both columns end on one line.
        let card = column.row(430.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionTaskbar"), rtl);
        let row = c.row(28.0);
        let label = shared.text("ShowTaskbarStrip");
        let mut value = self.draft.ShowTaskbarStrip;
        self.check_hinted(
            p,
            theme,
            row,
            Id::new("show_strip"),
            &label,
            &mut value,
            Some(&shared.text("WidgetPlacementNote")),
            rtl,
        );
        self.draft.ShowTaskbarStrip = value;
        let sides: Vec<String> = TaskbarSide::ALL
            .iter()
            .map(|value| shared.text(&value.localization_key()))
            .collect();
        let selected_side = TaskbarSide::ALL
            .iter()
            .position(|v| *v == self.draft.TaskbarSide)
            .unwrap_or(1);
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("taskbar_side"),
            Target::TaskbarSide,
            &shared.text("TaskbarSideLabel"),
            &sides[selected_side].clone(),
            sides,
            selected_side,
        );
        self.hint_auto(p, theme, &mut c, &shared.text("TaskbarSideHint"), rtl);
        self.hint_auto(p, theme, &mut c, &shared.text("TaskbarStripHint"), rtl);
        if !shared.snapshot.taskbar_supported {
            let text = shared.text("TaskbarWidgetUnavailable");
            let style = TextStyle::new(12.0, theme.danger).rtl(rtl);
            let height = p
                .measure(&text, &style, c.remaining().width.max(1.0))
                .height
                .max(18.0);
            let warning = c.row(height);
            p.text(&text, warning, &style);
        }
    }

    fn paint_prayer_times(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
    ) {
        let snapshot = &shared.snapshot;
        self.pending_location = snapshot.pending_location.clone();
        let (first, second) = split_columns(area, 14.0, rtl);
        let mut column = Column::new(first, rtl);

        // -------- Location --------
        // Card heights are paired with the right column so every row stays level.
        let card = column.row(210.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionLocationCard"), rtl);
        let location = snapshot.pending_location.clone().or_else(|| {
            Some(prayer_engine::LocationSelection {
                country: self.draft.Country.clone(),
                city: self.draft.City.clone(),
                latitude: self.draft.Latitude?,
                longitude: self.draft.Longitude?,
                timezone: self.draft.Timezone.clone(),
            })
        });
        let summary = match &location {
            Some(location) => [location.city.clone(), location.country.clone()]
                .into_iter()
                .filter(|part| !part.trim().is_empty())
                .collect::<Vec<_>>()
                .join(", "),
            None => shared.text("LocationRequired"),
        };
        let style = TextStyle::new(13.0, theme.palette.text_primary)
            .rtl(rtl)
            .wrap(false);
        p.text(&summary, c.row(20.0), &style);
        if let Some(location) = &location {
            let style = TextStyle::new(12.0, theme.palette.text_muted)
                .rtl(rtl)
                .wrap(false);
            p.text(
                &ui::isolate_ltr(&format!("{}, {}", location.latitude, location.longitude)),
                c.row(18.0),
                &style,
            );
            p.text(&ui::isolate_ltr(&location.timezone), c.row(18.0), &style);
        }
        let edit = c.row_gap(6.0, 32.0);
        let edit_width = 130.0;
        let edit_rect = Rect::new(
            if rtl {
                edit.right() - edit_width
            } else {
                edit.x
            },
            edit.y,
            edit_width,
            edit.height,
        );
        ui::button(
            p,
            theme,
            &mut self.interaction,
            Id::new("edit_location"),
            edit_rect,
            &shared.text("EditLocation"),
            ButtonKind::Secondary,
            rtl,
        );

        // -------- Calculation --------
        let card = column.row_gap(14.0, 260.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionCalculationCard"), rtl);
        let methods: Vec<String> = CalculationMethod::ALL
            .iter()
            .map(|value| shared.text(&value.localization_key()))
            .collect();
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("method"),
            Target::Method,
            &shared.text("MethodLabel"),
            &methods[self.draft.Method.index()].clone(),
            methods,
            self.draft.Method.index(),
        );
        let schools = vec![shared.text("AsrStandard"), shared.text("AsrHanafi")];
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("asr"),
            Target::Asr,
            &shared.text("AsrSchoolLabel"),
            &schools[AsrSchool::ALL
                .iter()
                .position(|v| *v == self.draft.AsrSchool)
                .unwrap_or(0)]
            .clone(),
            schools,
            AsrSchool::ALL
                .iter()
                .position(|v| *v == self.draft.AsrSchool)
                .unwrap_or(0),
        );
        let rules: Vec<String> = HighLatitudeRule::ALL
            .iter()
            .map(|value| shared.text(&value.localization_key()))
            .collect();
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("high_lat"),
            Target::HighLatitude,
            &shared.text("HighLatitudeLabel"),
            &rules[HighLatitudeRule::ALL
                .iter()
                .position(|v| *v == self.draft.HighLatitudeRule)
                .unwrap_or(0)]
            .clone(),
            rules,
            HighLatitudeRule::ALL
                .iter()
                .position(|v| *v == self.draft.HighLatitudeRule)
                .unwrap_or(0),
        );

        // -------- Adjustments --------
        let mut column = Column::new(second, rtl);
        let card = column.row(210.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionAdjustmentsCard"), rtl);
        let hint = c.row(18.0);
        self.hint(p, theme, hint, &shared.text("AdjustmentsHint"), rtl);
        // One tall stepper box per prayer (label, +1, value, -1) so each control has room to
        // breathe; values clamp to -30..=30 and nothing is typed.
        let boxes = c.row_gap(6.0, 120.0);
        let box_gap = 8.0;
        let box_width = ((boxes.width - 4.0 * box_gap) / 5.0).max(44.0);
        for (index, prayer) in PrayerName::OBLIGATORY.into_iter().enumerate() {
            let slot = if rtl {
                (4 - index) as f32
            } else {
                index as f32
            };
            let outer = Rect::new(
                boxes.x + slot * (box_width + box_gap),
                boxes.y,
                box_width,
                boxes.height,
            );
            p.fill_round_rect(outer, theme.radius_control, theme.palette.field);
            p.stroke_round_rect(outer, theme.radius_control, theme.palette.border, 1.0);
            let inner = outer.inset(Insets::xy(6.0, 5.0, 6.0, 5.0));
            p.text(
                &shared.prayer_name(prayer),
                Rect::new(inner.x, inner.y + 5.0, inner.width, 18.0),
                &TextStyle::new(12.0, theme.palette.text_secondary)
                    .align(HAlign::Center)
                    .valign(VAlign::Center)
                    .rtl(rtl)
                    .wrap(false),
            );
            let value = self.draft.Adjustments.get(prayer);
            let value_color = if value == 0 {
                theme.palette.text_primary
            } else {
                theme.gold
            };
            p.text(
                &if value == 0 {
                    "0".to_string()
                } else {
                    format!("{value:+}")
                },
                Rect::new(inner.x, inner.y + 57.0, inner.width, 18.0),
                &TextStyle::new(13.0, value_color)
                    .weight(600)
                    .align(HAlign::Center)
                    .valign(VAlign::Center)
                    .rtl(rtl)
                    .wrap(false),
            );
            let minus = Id::index("adjustment_minus", index);
            let plus = Id::index("adjustment_plus", index);
            let _ = ui::button(
                p,
                theme,
                &mut self.interaction,
                plus,
                Rect::new(inner.x, inner.y + 27.0, inner.width, 26.0),
                "+1",
                ButtonKind::Secondary,
                rtl,
            );
            let _ = ui::button(
                p,
                theme,
                &mut self.interaction,
                minus,
                Rect::new(inner.x, inner.y + 79.0, inner.width, 26.0),
                "-1",
                ButtonKind::Secondary,
                rtl,
            );
            if self.interaction.was_clicked(minus) {
                self.step_adjustment(prayer, -1);
            }
            if self.interaction.was_clicked(plus) {
                self.step_adjustment(prayer, 1);
            }
        }

        // -------- Data --------
        let card = column.row_gap(14.0, 260.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionDataCard"), rtl);
        let refresh = c.row(32.0);
        let refresh_width = 170.0;
        let refresh_rect = Rect::new(
            if rtl {
                refresh.right() - refresh_width
            } else {
                refresh.x
            },
            refresh.y,
            refresh_width,
            refresh.height,
        );
        ui::button(
            p,
            theme,
            &mut self.interaction,
            Id::new("refresh_times"),
            refresh_rect,
            &shared.text("RefreshPrayerTimes"),
            ButtonKind::Secondary,
            rtl,
        );
        let attribution = format!(
            "{} {}",
            shared.text("ProviderAttribution"),
            shared.text("Source_OfflineCalculation")
        );
        self.hint_auto(p, theme, &mut c, &attribution, rtl);
    }

    fn paint_notifications(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
    ) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let snapshot = &shared.snapshot;
        let imported = snapshot.custom_sounds.clone();
        // The page itself never scrolls: the imported-sound card is fixed and scrolls inside.
        self.notifications_height = area.height;
        let (first, second) = split_columns(area, 14.0, rtl);
        let top_height = NOTIFY_TOP_HEIGHT.min((area.height - 140.0).max(200.0));

        // -------- Alerts --------
        let mut column = Column::new(first, rtl);
        let card = column.row(top_height);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionAlertsCard"), rtl);

        // Prayer-time alert: one switch per prayer, laid out horizontally.
        let label = c.row(18.0);
        self.field_label(p, theme, label, &shared.text("PrayerAlertsLabel"), rtl);
        let row = c.row(24.0);
        let cell_width = row.width / 5.0;
        for (index, prayer) in PrayerName::OBLIGATORY.into_iter().enumerate() {
            let slot = if rtl {
                (4 - index) as f32
            } else {
                index as f32
            };
            let cell = Rect::new(row.x + slot * cell_width, row.y, cell_width, row.height);
            let id = Id::index("alert_prayer", index);
            let value = self.draft.AlertPrayers.get(prayer);
            let _ = ui::checkbox_compact(
                p,
                theme,
                &mut self.interaction,
                id,
                cell,
                value,
                &shared.prayer_name(prayer),
                rtl,
            );
            if self.interaction.was_clicked(id) {
                self.draft.AlertPrayers.set(prayer, !value);
            }
        }

        // Master switch: every alert below is delivered as a native Windows notification.
        let row = c.row(28.0);
        let label = shared.text("NotificationsEnabled");
        let mut value = self.draft.NotificationsEnabled;
        self.check(
            p,
            theme,
            row,
            Id::new("notifications"),
            &label,
            &mut value,
            rtl,
        );
        self.draft.NotificationsEnabled = value;

        // Pre-prayer reminder: checkbox plus how many minutes before the prayer it fires.
        let row = c.row(28.0);
        let label = shared.text("PreNotificationEnabled");
        let mut value = self.draft.PreNotificationEnabled;
        self.check(
            p,
            theme,
            row,
            Id::new("pre_notification"),
            &label,
            &mut value,
            rtl,
        );
        self.draft.PreNotificationEnabled = value;
        let before: Vec<String> = [
            "Reminder_2",
            "Reminder_5",
            "Reminder_10",
            "Reminder_15",
            "Reminder_30",
        ]
        .iter()
        .map(|key| shared.text(key))
        .collect();
        let before_index = match self.draft.ReminderMinutes {
            2 => 0,
            5 => 1,
            15 => 3,
            30 => 4,
            _ => 2,
        };
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("reminder"),
            Target::Reminder,
            &shared.text("ReminderLabel"),
            &before[before_index].clone(),
            before,
            before_index,
        );

        // After-prayer reminder: checkbox plus how many minutes after the prayer time.
        let row = c.row(28.0);
        let label = shared.text("AfterNotificationEnabled");
        let mut value = self.draft.AfterNotificationEnabled;
        self.check(
            p,
            theme,
            row,
            Id::new("after_notification"),
            &label,
            &mut value,
            rtl,
        );
        self.draft.AfterNotificationEnabled = value;
        let after: Vec<String> = ["After_5", "After_10", "After_15", "After_20", "After_30"]
            .iter()
            .map(|key| shared.text(key))
            .collect();
        let after_index = match self.draft.AfterNotificationMinutes {
            5 => 0,
            15 => 2,
            20 => 3,
            30 => 4,
            _ => 1,
        };
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("after_reminder"),
            Target::AfterReminder,
            &shared.text("AfterLabel"),
            &after[after_index].clone(),
            after,
            after_index,
        );

        // "Test notification": fires one native Windows notification immediately.
        let button_row = c.row_gap(8.0, 30.0);
        let label = shared.text("TestNotification");
        let rect = button_row;
        ui::button(
            p,
            theme,
            &mut self.interaction,
            Id::new("test_notification"),
            rect,
            &label,
            ButtonKind::Secondary,
            rtl,
        );

        // -------- Sound --------
        let mut column = Column::new(second, rtl);
        let card = column.row(top_height);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionSoundCard"), rtl);
        // Audio licenses: a `!` at the end of the card title, the tooltip carries the notice.
        let license_id = Id::index("hint", self.hint_seq);
        self.hint_seq += 1;
        self.hints.alert(
            p,
            theme,
            &mut self.interaction,
            license_id,
            Rect::new(title.right() - 18.0, title.y + 3.0, 18.0, 18.0),
            &shared.text("AudioLicenses"),
            rtl,
        );

        // Prayer sounds: one switch per prayer (the pre/after switches below cover reminders).
        let label = c.row(18.0);
        self.field_label(p, theme, label, &shared.text("PrayerSoundsLabel"), rtl);
        let row = c.row(24.0);
        let cell_width = row.width / 5.0;
        for (index, prayer) in PrayerName::OBLIGATORY.into_iter().enumerate() {
            let slot = if rtl {
                (4 - index) as f32
            } else {
                index as f32
            };
            let cell = Rect::new(row.x + slot * cell_width, row.y, cell_width, row.height);
            let id = Id::index("sound_prayer", index);
            let value = self.draft.SoundPrayers.get(prayer);
            let _ = ui::checkbox_compact(
                p,
                theme,
                &mut self.interaction,
                id,
                cell,
                value,
                &shared.prayer_name(prayer),
                rtl,
            );
            if self.interaction.was_clicked(id) {
                self.draft.SoundPrayers.set(prayer, !value);
            }
        }

        let row = c.row(28.0);
        let label = shared.text("SoundEnabled");
        let mut value = self.draft.SoundEnabled;
        self.check(
            p,
            theme,
            row,
            Id::new("sound_enabled"),
            &label,
            &mut value,
            rtl,
        );
        self.draft.SoundEnabled = value;

        for (index, key) in ["Sound_BuiltInChime", "Sound_Custom"]
            .into_iter()
            .enumerate()
        {
            let row = c.row(26.0);
            let id = Id::index("sound_choice", index);
            let selected = (index == 1) == (self.draft.SoundChoice == SoundChoice::Custom);
            ui::radio(
                p,
                theme,
                &mut self.interaction,
                id,
                row,
                selected,
                &shared.text(key),
                rtl,
            );
            if self.interaction.was_clicked(id) {
                self.draft.SoundChoice = if index == 1 {
                    SoundChoice::Custom
                } else {
                    SoundChoice::BuiltInChime
                };
                // Choosing Custom with nothing picked selects the newest import, so the choice
                // survives normalization on save.
                if index == 1 && self.draft.CustomSoundFile.is_none() {
                    self.draft.CustomSoundFile = imported.first().cloned();
                }
            }
        }

        let row = c.row(26.0);
        let label = shared.text("PrePrayerSound");
        let mut value = self.draft.PrePrayerSound;
        self.check(p, theme, row, Id::new("pre_sound"), &label, &mut value, rtl);
        self.draft.PrePrayerSound = value;
        let row = c.row(26.0);
        let label = shared.text("AfterPrayerSound");
        let mut value = self.draft.AfterPrayerSound;
        self.check(
            p,
            theme,
            row,
            Id::new("after_sound"),
            &label,
            &mut value,
            rtl,
        );
        self.draft.AfterPrayerSound = value;

        let file_text = match &self.draft.CustomSoundFile {
            Some(name) => shared.format("CustomSoundFile", &[name]),
            None => shared.text("NoCustomSound"),
        };
        let file_row = c.row_gap(6.0, 20.0);
        let file_style = TextStyle::new(12.0, theme.palette.text_muted)
            .rtl(rtl)
            .wrap(false);
        p.text(&ui::isolate_ltr(&file_text), file_row, &file_style);

        // Test / stop the alert sound.
        let buttons = c.row_gap(8.0, 32.0);
        let gap = 8.0;
        let width = ((buttons.width - gap) / 2.0).max(64.0);
        for (slot, (id, key)) in [
            (Id::index("sound_button", 0), "TestSound"),
            (Id::index("sound_button", 1), "Stop"),
        ]
        .iter()
        .enumerate()
        {
            let x = if rtl {
                buttons.right() - width - slot as f32 * (width + gap)
            } else {
                buttons.x + slot as f32 * (width + gap)
            };
            ui::button(
                p,
                theme,
                &mut self.interaction,
                *id,
                Rect::new(x, buttons.y, width, buttons.height),
                &shared.text(key),
                ButtonKind::Secondary,
                rtl,
            );
        }

        let volume_label = c.row_gap(10.0, 18.0);
        self.field_label(p, theme, volume_label, &shared.text("VolumeLabel"), rtl);
        let slider_row = c.row(24.0);
        let percent = format!("{}%", (self.draft.Volume * 100.0).round() as i32);
        let percent_width = 44.0;
        let percent_gap = 12.0;
        let track_width = (slider_row.width - percent_width - percent_gap).max(80.0);
        let (slider_rect, percent_rect) = if rtl {
            (
                Rect::new(
                    slider_row.x + percent_width + percent_gap,
                    slider_row.y,
                    track_width,
                    slider_row.height,
                ),
                Rect::new(slider_row.x, slider_row.y, percent_width, slider_row.height),
            )
        } else {
            (
                Rect::new(slider_row.x, slider_row.y, track_width, slider_row.height),
                Rect::new(
                    slider_row.right() - percent_width,
                    slider_row.y,
                    percent_width,
                    slider_row.height,
                ),
            )
        };
        if let Some(fraction) = ui::slider(
            p,
            theme,
            &mut self.interaction,
            Id::new("volume"),
            slider_rect,
            self.draft.Volume as f32,
            rtl,
        ) {
            self.draft.Volume = ((fraction as f64 * 20.0).round() / 20.0).clamp(0.0, 1.0);
        }
        let style = TextStyle::new(12.5, theme.palette.text_primary)
            .align(if rtl { HAlign::Start } else { HAlign::End })
            .valign(VAlign::Center)
            .wrap(false);
        p.text(&percent, percent_rect, &style);

        // -------- Imported sounds --------
        // Full width and fixed height: the list scrolls inside the card, never the page.
        let bottom = Rect::new(
            area.x,
            area.y + top_height + 14.0,
            area.width,
            (area.height - top_height - 14.0).max(120.0),
        );
        self.card_begin(p, theme, bottom);
        let inner = bottom.inset(Insets::xy(16.0, 12.0, 16.0, 12.0));
        let header = Rect::new(inner.x, inner.y, inner.width, 24.0);
        ui::section_header(p, theme, header, &shared.text("ImportedSounds"), rtl);
        // One trailing column for every action: Browse spans exactly the Open + Delete pair,
        // so all their edges line up.
        let delete_label = shared.text("SoundDelete");
        let open_label = shared.text("SoundOpenFolder");
        let delete_width = (ui::measure_line(p, &delete_label, 12.0, 400).width + 18.0).max(58.0);
        let open_width = (ui::measure_line(p, &open_label, 12.0, 400).width + 18.0).max(74.0);
        let gap = 6.0;
        let browse_label = shared.text("Browse");
        let browse_width = open_width + gap + delete_width;
        let browse_rect = Rect::new(
            if rtl {
                header.x
            } else {
                header.right() - browse_width
            },
            header.y,
            browse_width,
            header.height,
        );
        ui::button(
            p,
            theme,
            &mut self.interaction,
            Id::new("browse_sound"),
            browse_rect,
            &browse_label,
            ButtonKind::Secondary,
            rtl,
        );

        let list = Rect::new(
            inner.x,
            header.bottom() + 6.0,
            inner.width,
            (inner.bottom() - header.bottom() - 6.0).max(30.0),
        );
        self.sound_list_bounds = list;
        self.sound_list_content = imported.len() as f32 * SOUND_ROW_HEIGHT;
        let max_scroll = (self.sound_list_content - list.height).max(0.0);
        self.sound_scroll = self.sound_scroll.clamp(0.0, max_scroll);

        if imported.is_empty() {
            p.text(
                &shared.text("NoImportedSounds"),
                Rect::new(list.x, list.y, list.width, 20.0),
                &TextStyle::new(12.0, theme.palette.text_muted)
                    .rtl(rtl)
                    .wrap(false),
            );
        } else {
            let circle_width = 20.0;
            let row_width = (list.width - 10.0).max(40.0);
            let custom_active = self.draft.SoundChoice == SoundChoice::Custom;
            p.push_clip(list);
            for (index, name) in imported.iter().enumerate() {
                let row_y = list.y + index as f32 * SOUND_ROW_HEIGHT - self.sound_scroll;
                if row_y + SOUND_ROW_HEIGHT <= list.y || row_y >= list.bottom() {
                    continue;
                }
                let row = Rect::new(list.x, row_y, row_width, SOUND_ROW_HEIGHT);
                let name_width =
                    (row.width - circle_width - delete_width - open_width - gap * 2.0).max(40.0);
                let (circle_rect, name_rect, open_rect, delete_rect) = if rtl {
                    (
                        Rect::new(row.right() - circle_width, row.y, circle_width, row.height),
                        Rect::new(
                            row.right() - circle_width - name_width,
                            row.y,
                            name_width,
                            row.height,
                        ),
                        Rect::new(row.x + delete_width + gap, row.y, open_width, row.height),
                        Rect::new(row.x, row.y, delete_width, row.height),
                    )
                } else {
                    (
                        Rect::new(row.x, row.y, circle_width, row.height),
                        Rect::new(row.x + circle_width, row.y, name_width, row.height),
                        Rect::new(
                            row.right() - delete_width - gap - open_width,
                            row.y,
                            open_width,
                            row.height,
                        ),
                        Rect::new(row.right() - delete_width, row.y, delete_width, row.height),
                    )
                };
                let selected =
                    custom_active && self.draft.CustomSoundFile.as_deref() == Some(name.as_str());
                // A single-choice circle: greyed out while the built-in sound is selected.
                let circle = circle_rect.center();
                let (ring, dot) = if !custom_active {
                    (theme.palette.text_muted.alpha(0.4), None)
                } else if selected {
                    (theme.gold, Some(theme.gold))
                } else {
                    (theme.palette.border, None)
                };
                p.stroke_ellipse(circle, 6.5, 6.5, ring, 1.2);
                if let Some(dot) = dot {
                    p.fill_ellipse(circle, 3.5, 3.5, dot);
                }
                if custom_active {
                    self.interaction
                        .register(Id::index("sound_pick", index), circle_rect);
                    if self.interaction.was_clicked(Id::index("sound_pick", index)) {
                        self.draft.CustomSoundFile = Some(name.clone());
                    }
                }
                p.text(
                    &ui::isolate_ltr(&short_sound_name(name, name_width)),
                    name_rect,
                    &TextStyle::new(
                        12.0,
                        if custom_active {
                            theme.palette.text_primary
                        } else {
                            theme.palette.text_muted
                        },
                    )
                    .valign(VAlign::Center)
                    .rtl(rtl)
                    .wrap(false),
                );
                // `ui::button` reports hover, not clicks: read the click from the interaction.
                let _ = ui::button(
                    p,
                    theme,
                    &mut self.interaction,
                    Id::index("sound_open", index),
                    Rect::new(open_rect.x, open_rect.y + 3.0, open_rect.width, 24.0),
                    &open_label,
                    ButtonKind::Secondary,
                    rtl,
                );
                if self.interaction.was_clicked(Id::index("sound_open", index)) {
                    actions.push(UiAction::OpenSoundFolder(Some(name.clone())));
                }
                let _ = ui::button(
                    p,
                    theme,
                    &mut self.interaction,
                    Id::index("sound_delete", index),
                    Rect::new(delete_rect.x, delete_rect.y + 3.0, delete_rect.width, 24.0),
                    &delete_label,
                    ButtonKind::Secondary,
                    rtl,
                );
                if self
                    .interaction
                    .was_clicked(Id::index("sound_delete", index))
                {
                    actions.push(UiAction::DeleteSound(name.clone()));
                }
            }
            p.pop_clip();
            ui::scrollbar(
                p,
                theme,
                Rect::new(list.right() - 8.0, list.y, 8.0, list.height),
                self.sound_scroll,
                self.sound_list_content,
                list.height,
            );
        }

        let _ = snapshot;
        actions
    }

    fn paint_appearance(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
    ) {
        let (first, second) = split_columns(area, 14.0, rtl);
        let mut column = Column::new(first, rtl);

        // -------- Theme --------
        // Matches the right column (widget card + preview = 464) so both sides end level.
        let card = column.row(464.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionThemeCard"), rtl);
        let themes: Vec<String> = theme::THEMES
            .iter()
            .map(|name| shared.text(&format!("Theme_{name}")))
            .collect();
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("theme"),
            Target::Theme,
            &shared.text("ThemeLabel"),
            &themes[theme::THEMES
                .iter()
                .position(|v| *v == self.draft.Theme)
                .unwrap_or(0)]
            .clone(),
            themes,
            theme::THEMES
                .iter()
                .position(|v| *v == self.draft.Theme)
                .unwrap_or(0),
        );

        let accent_label = c.row(20.0);
        self.field_label(p, theme, accent_label, &shared.text("AccentLabel"), rtl);
        // Accent swatches flow in rows of four so the label stays readable with eight accents.
        const ACCENT_COLUMNS: usize = 4;
        let accent_rows = theme::ACCENTS.len().div_ceil(ACCENT_COLUMNS);
        let swatches = c.row(accent_rows as f32 * 30.0 + (accent_rows as f32 - 1.0) * 4.0);
        let item_width = swatches.width / ACCENT_COLUMNS as f32;
        for (index, name) in theme::ACCENTS.iter().enumerate() {
            let visual_column = index % ACCENT_COLUMNS;
            let row_index = index / ACCENT_COLUMNS;
            // WPF mirrors a horizontal StackPanel in RTL: Emerald sits on the right.
            let slot = if rtl {
                (ACCENT_COLUMNS - 1 - visual_column) as f32
            } else {
                visual_column as f32
            };
            let item = Rect::new(
                swatches.x + slot * item_width,
                swatches.y + row_index as f32 * 34.0,
                item_width,
                30.0,
            );
            let id = Id::index("accent", index);
            self.interaction.register(id, item);
            let circle = (
                if rtl {
                    item.right() - 14.0
                } else {
                    item.x + 14.0
                },
                item.y + item.height / 2.0,
            );
            let color = theme::accent(name).normal;
            p.fill_ellipse(circle, 10.0, 10.0, color);
            if self.draft.AccentColor == *name {
                p.stroke_ellipse(circle, 13.0, 13.0, theme.palette.text_primary, 1.6);
            } else if self.interaction.hovered(id) {
                p.stroke_ellipse(circle, 13.0, 13.0, theme.palette.text_muted, 1.2);
            }
            let style = TextStyle::new(12.0, theme.palette.text_primary)
                .align(HAlign::Start)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false);
            let label_rect = if rtl {
                Rect::new(item.x + 6.0, item.y, item.width - 36.0, item.height)
            } else {
                Rect::new(item.x + 30.0, item.y, item.width - 36.0, item.height)
            };
            p.text(&shared.text(&format!("Accent_{name}")), label_rect, &style);
            if self.interaction.was_clicked(id) {
                self.draft.AccentColor = (*name).to_string();
            }
        }
        let row = c.row(28.0);
        let label = shared.text("RoundedCorners");
        let mut value = self.draft.RoundedCorners;
        self.check(p, theme, row, Id::new("rounded"), &label, &mut value, rtl);
        self.draft.RoundedCorners = value;
        let row = c.row(28.0);
        let label = shared.text("ShowCards");
        let mut show_cards = self.draft.ShowCards;
        self.check_hinted(
            p,
            theme,
            row,
            Id::new("show_cards"),
            &label,
            &mut show_cards,
            Some(&shared.text("ShowCardsHint")),
            rtl,
        );
        self.draft.ShowCards = show_cards;
        let numeral_options: Vec<String> = NumeralStyle::ALL
            .iter()
            .map(|style| shared.text(&style.localization_key()))
            .collect();
        let numeral_index = NumeralStyle::ALL
            .iter()
            .position(|style| *style == self.draft.NumeralStyle)
            .unwrap_or(0);
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("numerals"),
            Target::Numerals,
            &shared.text("NumeralStyleLabel"),
            &numeral_options[numeral_index].clone(),
            numeral_options,
            numeral_index,
        );
        let week_options: Vec<String> = WeekStartsOn::ALL
            .iter()
            .map(|start| shared.text(&start.localization_key()))
            .collect();
        let week_index = WeekStartsOn::ALL
            .iter()
            .position(|start| *start == self.draft.WeekStartsOn)
            .unwrap_or(0);
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("week_start"),
            Target::WeekStart,
            &shared.text("WeekStartLabel"),
            &week_options[week_index].clone(),
            week_options,
            week_index,
        );
        self.hint_auto(p, theme, &mut c, &shared.text("AppearanceHint"), rtl);

        // -------- Taskbar widget --------
        let mut column = Column::new(second, rtl);
        let card = column.row(220.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionWidgetCard"), rtl);
        let template_options: Vec<String> = TaskbarTemplate::ALL
            .iter()
            .map(|template| shared.text(&template.localization_key()))
            .collect();
        let template_index = TaskbarTemplate::ALL
            .iter()
            .position(|template| *template == self.draft.TaskbarTemplate)
            .unwrap_or(0);
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("widget_template"),
            Target::WidgetTemplate,
            &shared.text("WidgetTemplateLabel"),
            &template_options[template_index].clone(),
            template_options,
            template_index,
        );
        let click_options: Vec<String> = TaskbarClickAction::ALL
            .iter()
            .map(|action| shared.text(&action.localization_key()))
            .collect();
        let click_index = TaskbarClickAction::ALL
            .iter()
            .position(|action| *action == self.draft.TaskbarClickAction)
            .unwrap_or(0);
        self.combo_row(
            p,
            theme,
            shared,
            &mut c,
            Id::new("widget_click"),
            Target::WidgetClick,
            &shared.text("WidgetClickActionLabel"),
            &click_options[click_index].clone(),
            click_options,
            click_index,
        );
        self.hint_auto(p, theme, &mut c, &shared.text("WidgetSectionHint"), rtl);

        // -------- Preview --------
        let card = column.row_gap(14.0, 230.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionPreviewCard"), rtl);
        let preview = c.row(150.0);
        let hero_width = preview.width * 0.5;
        let hero = Rect::new(preview.x, preview.y, hero_width, preview.height);
        ui::card(p, theme, hero, theme.palette.card, theme.gold);
        let star = Rect::new(hero.x + 12.0, hero.y + 12.0, 60.0, 60.0);
        ui::decorative_star(p, theme, star, 1.2);
        let name = shared
            .snapshot
            .next_prayer()
            .map(|(prayer, _)| shared.prayer_name(prayer))
            .unwrap_or_else(|| shared.text("NoSchedule"));
        let style = TextStyle::new(14.0, theme.palette.text_primary)
            .weight(600)
            .rtl(rtl)
            .wrap(false);
        p.text(
            &name,
            Rect::new(hero.x + 84.0, hero.y + 24.0, hero.width - 96.0, 24.0),
            &style,
        );
        let countdown = shared
            .snapshot
            .next_prayer()
            .map(|(_, time)| shared.snapshot.compact_countdown(time))
            .unwrap_or_default();
        let style = TextStyle::new(20.0, theme.gold)
            .weight(700)
            .rtl(rtl)
            .wrap(false);
        p.text(
            &countdown,
            Rect::new(hero.x + 84.0, hero.y + 48.0, hero.width - 96.0, 30.0),
            &style,
        );

        let widget = Rect::new(
            hero.right() + 14.0,
            preview.y + 40.0,
            preview.width - hero_width - 14.0,
            48.0,
        );
        p.fill_round_rect(
            widget,
            theme.radius_control,
            theme.palette.window.alpha(0.85),
        );
        p.stroke_round_rect(widget, theme.radius_control, theme.gold.alpha(0.55), 1.0);
        let style = TextStyle::new(12.5, theme.palette.text_primary)
            .align(HAlign::Center)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(&format!("{name} | {countdown}"), widget, &style);
    }
}

impl Screen for SettingsScreen {
    fn paint(&mut self, p: &mut Painter, shared: &SharedUi) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let rtl = shared.rtl();
        self.expire_status();
        self.sync_external_settings(shared);
        self.sync_imported_sound(shared);
        let theme = self.theme();
        let full = Rect::from_size(p.size());
        p.clear(theme.palette.window);
        ui::app_background(p, &theme, full);
        self.interaction.begin_frame();
        self.hints.begin();
        self.hint_seq = 0;
        if self.credits_open {
            // Modal Credits dialog: ignore typing/clicks on the page behind it; any click,
            // Escape or Enter dismisses the dialog.
            self.interaction.chars.clear();
            self.interaction.keys.clear();
            if self.interaction.was_clicked(Id::new("credits_dismiss")) {
                self.credits_open = false;
            } else {
                crate::screens::about::paint_credits_modal(
                    p,
                    &theme,
                    shared,
                    full,
                    rtl,
                    &mut self.interaction,
                );
                return actions;
            }
        }
        // Apply a sidebar navigation click before drawing so the highlight and the page agree
        // in the same frame.
        for (index, page) in Page::ALL.into_iter().enumerate() {
            if self.interaction.was_clicked(Id::index("nav", index)) {
                self.page = page;
                self.scroll = 0.0;
                self.dropdown = None;
            }
        }

        // -------- Sidebar --------
        let sidebar = if rtl {
            Rect::new(
                full.right() - SIDEBAR_WIDTH,
                full.y,
                SIDEBAR_WIDTH,
                full.height,
            )
        } else {
            Rect::new(full.x, full.y, SIDEBAR_WIDTH, full.height)
        };
        p.fill_rect(sidebar, theme.palette.sidebar);
        ui::pattern_background(p, &theme, sidebar, 64.0, 0.05);
        p.fill_rect(
            Rect::new(
                if rtl {
                    sidebar.x
                } else {
                    sidebar.right() - 1.0
                },
                sidebar.y,
                1.0,
                sidebar.height,
            ),
            theme.palette.border,
        );

        let brand = Rect::new(
            sidebar.x + 18.0,
            sidebar.y + 18.0,
            sidebar.width - 36.0,
            32.0,
        );
        let star = Rect::new(brand.x, brand.y + 6.0, 20.0, 20.0);
        let star_points = crate::icons::star_points(star.center().0, star.center().1, 9.0, 0.0);
        p.fill_polygon(&star_points, theme.gold);
        let style = TextStyle::new(16.0, theme.palette.text_primary)
            .weight(600)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(
            &shared.text("AppTitle"),
            Rect::new(brand.x + 28.0, brand.y, brand.width - 28.0, brand.height),
            &style,
        );

        let nav_top = sidebar.y + 72.0;
        for (index, page) in Page::ALL.into_iter().enumerate() {
            let item = Rect::new(
                sidebar.x + 14.0,
                nav_top + index as f32 * 42.0,
                sidebar.width - 28.0,
                36.0,
            );
            let id = Id::index("nav", index);
            self.interaction.register(id, item);
            let selected = self.page == page;
            if selected {
                p.fill_round_rect(item, theme.radius_control, theme.selected_fill);
                p.fill_round_rect(
                    Rect::new(
                        if rtl { item.right() - 3.0 } else { item.x },
                        item.y + 6.0,
                        3.0,
                        item.height - 12.0,
                    ),
                    1.5,
                    theme.gold,
                );
            } else if self.interaction.hovered(id) {
                p.fill_round_rect(item, theme.radius_control, theme.palette.secondary);
            }
            let style = TextStyle::new(
                13.5,
                if selected {
                    theme.palette.text_primary
                } else {
                    theme.palette.text_secondary
                },
            )
            .weight(if selected { 600 } else { 400 })
            .align(HAlign::Start)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
            p.text(
                &shared.text(page.label_key()),
                Rect::new(item.x + 12.0, item.y, item.width - 24.0, item.height),
                &style,
            );
        }

        // Sidebar footer: status, Save, Cancel.
        let footer_height = 118.0;
        let footer = Rect::new(
            sidebar.x + 14.0,
            sidebar.bottom() - footer_height - 14.0,
            sidebar.width - 28.0,
            footer_height,
        );
        if let Some((text, is_error)) = &self.status {
            let style =
                TextStyle::new(12.0, if *is_error { theme.danger } else { theme.gold }).rtl(rtl);
            p.text(
                text,
                Rect::new(footer.x, footer.y, footer.width, 30.0),
                &style,
            );
        }
        let cancel = Rect::new(footer.x, footer.bottom() - 36.0, footer.width, 32.0);
        ui::button(
            p,
            &theme,
            &mut self.interaction,
            Id::new("cancel"),
            cancel,
            &shared.text("Close"),
            ButtonKind::Ghost,
            rtl,
        );

        // -------- Content --------
        let content = if rtl {
            Rect::new(
                full.x + PADDING,
                full.y,
                full.width - SIDEBAR_WIDTH - PADDING * 2.0,
                full.height,
            )
        } else {
            Rect::new(
                full.x + SIDEBAR_WIDTH + PADDING,
                full.y,
                full.width - SIDEBAR_WIDTH - PADDING * 2.0,
                full.height,
            )
        };
        // Keep dropdown lists inside the content area and the window edges.
        self.dropdown_bounds =
            Rect::new(content.x, 8.0, content.width, (full.height - 16.0).max(0.0));
        let header = Rect::new(content.x, content.y + 18.0, content.width, 36.0);
        let title_style = TextStyle::new(26.0, theme.palette.text_primary)
            .weight(700)
            .align(HAlign::Start)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(&shared.text("SettingsTitle"), header, &title_style);

        let viewport = Rect::new(
            content.x,
            content.y + 66.0,
            content.width,
            content.height - 66.0 - 12.0,
        );
        self.viewport_height = viewport.height;
        p.push_clip(viewport);
        let area = Rect::new(
            viewport.x,
            viewport.y - self.scroll,
            viewport.width,
            viewport.height,
        );
        match self.page {
            Page::General => self.paint_general(p, &theme, shared, area, rtl),
            Page::PrayerTimes => self.paint_prayer_times(p, &theme, shared, area, rtl),
            Page::Notifications => {
                actions.extend(self.paint_notifications(p, &theme, shared, area, rtl))
            }
            Page::Appearance => self.paint_appearance(p, &theme, shared, area, rtl),
        }
        p.pop_clip();

        // Content height for scrolling: the last card bottom is tracked by the page helpers via
        // the fixed card heights; recompute from the current page's tallest layout.
        self.content_height = match self.page {
            Page::General => 430.0,
            Page::PrayerTimes => 484.0,
            Page::Notifications => self.notifications_height,
            Page::Appearance => 464.0,
        };

        self.paint_dropdown(p, &theme, rtl);
        self.hints.paint(p, &theme, full, rtl);

        if actions.contains(&UiAction::OpenCredits) {
            actions.retain(|action| *action != UiAction::OpenCredits);
            self.credits_open = true;
            // Cover the freshly painted page with the opaque backdrop used on later frames so
            // opening the dialog does not change the background behind it.
            p.fill_rect(full, theme.palette.window);
            crate::screens::about::paint_credits_modal(
                p,
                &theme,
                shared,
                full,
                rtl,
                &mut self.interaction,
            );
            return actions;
        }

        if self.interaction.was_clicked(Id::new("cancel")) {
            self.flush_pending(&mut actions);
            actions.push(UiAction::CancelSettings);
        }
        if self.interaction.was_clicked(Id::new("edit_location")) {
            actions.push(UiAction::OpenLocation);
        }
        if self.interaction.was_clicked(Id::new("refresh_times")) {
            actions.push(UiAction::Refresh);
        }
        if self.interaction.was_clicked(Id::new("test_notification")) {
            actions.push(UiAction::TestNotification);
        }
        if self.interaction.was_clicked(Id::new("browse_sound")) {
            actions.push(UiAction::BrowseSound);
        }
        for (index, key) in ["test", "stop"].into_iter().enumerate() {
            if self
                .interaction
                .was_clicked(Id::index("sound_button", index))
            {
                actions.push(match key {
                    "test" => UiAction::TestSound {
                        volume: self.draft.Volume,
                    },
                    _ => UiAction::StopSound,
                });
            }
        }
        // Everything on screen is valid: persist edits unless the user is still adjusting them.
        self.auto_save(&mut actions);
        actions
    }

    fn event(&mut self, event: &UiEvent, _shared: &SharedUi) -> Vec<UiAction> {
        self.interaction.on_event(event);
        match event {
            // Any press outside an open dropdown dismisses it - including empty space, which
            // never produces a `clicked` id. Presses on the field (toggle) and on the list
            // (selection) are left to the normal click handling.
            UiEvent::LeftDown { x, y } | UiEvent::RightUp { x, y }
                if self.dropdown.as_ref().is_some_and(|dropdown| {
                    !dropdown.list.field.contains(*x, *y) && !dropdown.list.surface.contains(*x, *y)
                }) =>
            {
                self.dropdown = None;
            }
            UiEvent::Wheel { .. } => {
                // `take_wheel` consumes this event's delta: reading it would re-apply the
                // accumulated burst on every event before the next paint, which made the page
                // jump several times further than the wheel actually turned.
                let delta = self.interaction.take_wheel();
                if let Some(dropdown) = self.dropdown.as_mut() {
                    // While a list is open the wheel belongs to it (even when the pointer is
                    // still resting on the field that opened it); never dismiss the list here.
                    dropdown.list.scroll_wheel(delta);
                    return Vec::new();
                }
                if let UiEvent::Wheel { x, y, .. } = event
                    && self.sound_list_bounds.contains(*x, *y)
                {
                    // The imported-sound card scrolls inside itself; the page stays put.
                    let max = (self.sound_list_content - self.sound_list_bounds.height).max(0.0);
                    self.sound_scroll =
                        (self.sound_scroll - delta * SOUND_ROW_HEIGHT).clamp(0.0, max);
                    return Vec::new();
                }
                let viewport = self.viewport_height;
                self.scroll =
                    ui::scroll_offset(self.scroll - delta * 48.0, self.content_height, viewport);
            }
            UiEvent::KeyDown { vk } => match *vk {
                0x1B if self.credits_open => {
                    self.credits_open = false;
                    return Vec::new();
                }
                0x0D if self.credits_open => {
                    self.credits_open = false;
                    return Vec::new();
                }
                0x1B if self.dropdown.is_some() => {
                    self.dropdown = None;
                    return Vec::new();
                }
                0x1B => return self.close_actions(),
                0x0D if self.interaction.focus.is_none() => return self.save(),
                _ => {}
            },
            UiEvent::Message { msg, .. } if *msg == 0x0010 => {
                return self.close_actions();
            }
            _ => {}
        }
        Vec::new()
    }

    fn close_behavior(&self) -> CloseBehavior {
        CloseBehavior::Destroy
    }

    fn timer_ms(&self) -> Option<u32> {
        // Drives the debounced automatic save after the last edit.
        Some(1000)
    }
}

impl SettingsScreen {
    /// Adopts settings changed elsewhere (for example the widget menu's "Hide from the
    /// taskbar") while this window is open, but never while the user has a local edit pending
    /// or is typing in an adjustment field.
    /// Adopts a sound imported (or deleted) elsewhere into the draft, so saving afterwards keeps
    /// the user's custom choice instead of reverting to the built-in chime.
    fn sync_imported_sound(&mut self, shared: &SharedUi) {
        let imports = shared.snapshot.sound_imports;
        match self.sound_imports {
            None => self.sound_imports = Some(imports),
            Some(seen) if seen != imports => {
                self.sound_imports = Some(imports);
                self.draft.CustomSoundFile = shared.snapshot.settings.CustomSoundFile.clone();
                self.draft.SoundChoice = shared.snapshot.settings.SoundChoice;
            }
            _ => {}
        }
    }

    fn sync_external_settings(&mut self, shared: &SharedUi) {
        if self.dirty_since.is_some() || self.dropdown.is_some() || self.draft != self.saved {
            return;
        }
        if shared.snapshot.settings == self.saved {
            return;
        }
        self.saved = shared.snapshot.settings.clone();
        self.draft = self.saved.clone();
    }

    /// Clears transient overlays (an open dropdown) when the page is navigated away from.
    pub fn dismiss_overlays(&mut self) {
        self.dropdown = None;
        self.credits_open = false;
    }

    /// Paints the Settings pages inside an arbitrary rectangle (used by the unified main
    /// window): a compact page tab row, the scrolling page content, the dropdown overlay and
    /// the status line. There is no Save/Close footer - edits are saved automatically.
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
        self.hint_seq = 0;
        self.expire_status();
        self.sync_external_settings(shared);
        self.sync_imported_sound(shared);
        let theme = self.theme();

        // Apply a tab click before drawing so the highlight and the page agree in one frame.
        for (index, page) in Page::ALL.into_iter().enumerate() {
            if self.interaction.was_clicked(Id::index("nav", index)) {
                self.page = page;
                self.scroll = 0.0;
                self.dropdown = None;
            }
        }
        let tabs = Rect::new(area.x, area.y, area.width, 30.0);
        let tab_count = Page::ALL.len() as f32;
        let tab_gap = 6.0;
        let tab_width = ((area.width - (tab_count - 1.0) * tab_gap) / tab_count).max(70.0);
        for (index, page) in Page::ALL.into_iter().enumerate() {
            let column = if rtl {
                (Page::ALL.len() - 1 - index) as f32
            } else {
                index as f32
            };
            let rect = Rect::new(
                tabs.x + column * (tab_width + tab_gap),
                tabs.y,
                tab_width,
                tabs.height,
            );
            let kind = if self.page == page {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            };
            ui::button(
                p,
                &theme,
                &mut self.interaction,
                Id::index("nav", index),
                rect,
                &shared.text(page.label_key()),
                kind,
                rtl,
            );
        }

        let footer_height = 34.0;
        let content_top = tabs.bottom() + 10.0;
        let viewport = Rect::new(
            area.x,
            content_top,
            area.width,
            (area.bottom() - content_top - footer_height).max(0.0),
        );
        self.content_height = match self.page {
            Page::General => 430.0,
            Page::PrayerTimes => 484.0,
            Page::Notifications => self.notifications_height,
            Page::Appearance => 464.0,
        };
        self.viewport_height = viewport.height;
        // Dropdown lists are clipped to the page viewport: they scroll inside it instead of
        // covering the tabs above or the footer (Save button and status line) below.
        self.dropdown_bounds = viewport;
        let max_scroll = (self.content_height - viewport.height).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max_scroll);
        p.push_clip(viewport);
        let content_area = Rect::new(
            viewport.x,
            viewport.y - self.scroll,
            viewport.width,
            viewport.height,
        );
        let mut page_actions = match self.page {
            Page::General => {
                self.paint_general(p, &theme, shared, content_area, rtl);
                Vec::new()
            }
            Page::PrayerTimes => {
                self.paint_prayer_times(p, &theme, shared, content_area, rtl);
                Vec::new()
            }
            Page::Notifications => self.paint_notifications(p, &theme, shared, content_area, rtl),
            Page::Appearance => {
                self.paint_appearance(p, &theme, shared, content_area, rtl);
                Vec::new()
            }
        };
        p.pop_clip();
        self.paint_scrollbar(p, &theme, viewport, max_scroll, rtl);

        self.paint_dropdown(p, &theme, rtl);
        self.hints.paint(p, &theme, area, rtl);

        let open_credits = page_actions.contains(&UiAction::OpenCredits);
        page_actions.retain(|action| *action != UiAction::OpenCredits);
        actions.extend(page_actions);
        if open_credits {
            self.credits_open = true;
        }
        if self.credits_open {
            if self.interaction.was_clicked(Id::new("credits_dismiss")) {
                self.credits_open = false;
            } else {
                crate::screens::about::paint_credits_modal(
                    p,
                    &theme,
                    shared,
                    area,
                    rtl,
                    &mut self.interaction,
                );
                return actions;
            }
        }

        if self.interaction.was_clicked(Id::new("edit_location")) {
            actions.push(UiAction::OpenLocation);
        }
        if self.interaction.was_clicked(Id::new("refresh_times")) {
            actions.push(UiAction::Refresh);
        }
        if self.interaction.was_clicked(Id::new("test_notification")) {
            actions.push(UiAction::TestNotification);
        }
        if self.interaction.was_clicked(Id::new("browse_sound")) {
            actions.push(UiAction::BrowseSound);
        }
        for (index, key) in ["test", "stop"].into_iter().enumerate() {
            if self
                .interaction
                .was_clicked(Id::index("sound_button", index))
            {
                actions.push(match key {
                    "test" => UiAction::TestSound {
                        volume: self.draft.Volume,
                    },
                    _ => UiAction::StopSound,
                });
            }
        }
        let footer = Rect::new(area.x, area.bottom() - 30.0, area.width, 30.0);
        let save_width = 110.0;
        let save_rect = Rect::new(
            if rtl {
                footer.x
            } else {
                footer.right() - save_width
            },
            footer.y,
            save_width,
            footer.height,
        );
        ui::button(
            p,
            &theme,
            &mut self.interaction,
            Id::new("save"),
            save_rect,
            &shared.text("Save"),
            ButtonKind::Primary,
            rtl,
        );
        if self.interaction.was_clicked(Id::new("save")) {
            actions.extend(self.save());
        }
        if let Some((text, is_error)) = &self.status {
            let text_width = (footer.width - save_width - 16.0).max(0.0);
            let text_rect = Rect::new(
                if rtl {
                    footer.right() - text_width
                } else {
                    footer.x
                },
                footer.y,
                text_width,
                footer.height,
            );
            p.text(
                text,
                text_rect,
                &TextStyle::new(11.5, if *is_error { theme.danger } else { theme.gold })
                    .valign(VAlign::Center)
                    .rtl(rtl)
                    .wrap(false),
            );
        }
        actions
    }

    /// Visible, draggable scrollbar for the embedded pages (the wheel alone is not
    /// discoverable). The track is registered after the page content so it wins clicks on the
    /// narrow strip it occupies.
    fn paint_scrollbar(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        viewport: Rect,
        max_scroll: f32,
        rtl: bool,
    ) {
        if max_scroll <= 0.0 || viewport.height <= 1.0 {
            return;
        }
        let width = 8.0;
        let track = Rect::new(
            if rtl {
                viewport.x
            } else {
                viewport.right() - width
            },
            viewport.y,
            width,
            viewport.height,
        );
        let thumb_height = (viewport.height * viewport.height / (viewport.height + max_scroll))
            .clamp(30.0, viewport.height);
        let travel = (track.height - thumb_height).max(0.0);
        let id = Id::new("settings-scrollbar");
        self.interaction.register(id, track);
        let dragging = self.interaction.pressed(id);
        if dragging && travel > 0.0 {
            let (_, mouse_y) = self.interaction.mouse;
            let position = (mouse_y - track.y - thumb_height / 2.0).clamp(0.0, travel);
            self.scroll = (position / travel) * max_scroll;
        }
        let thumb_y = if travel > 0.0 {
            track.y + (self.scroll / max_scroll) * travel
        } else {
            track.y
        };
        p.fill_round_rect(track, 4.0, theme.palette.secondary);
        p.fill_round_rect(
            Rect::new(track.x + 2.0, thumb_y, track.width - 4.0, thumb_height),
            3.0,
            if dragging || self.interaction.hovered(id) {
                theme.gold
            } else {
                theme.palette.border
            },
        );
    }

    /// The draft with any pending location folded in.
    fn candidate(&self) -> AppSettings {
        let mut candidate = self.draft.clone();
        if let Some(location) = &self.pending_location {
            candidate.Country = location.country.clone();
            candidate.City = location.city.clone();
            candidate.Latitude = Some(location.latitude);
            candidate.Longitude = Some(location.longitude);
            candidate.Timezone = location.timezone.clone();
        }
        candidate
    }

    /// Saves the current draft once it has been quiet for [`AUTO_SAVE_DELAY`]. Nothing is saved
    /// while an edit is invalid (for example a half-typed adjustment).
    fn auto_save(&mut self, actions: &mut Vec<UiAction>) {
        let candidate = self.candidate();
        if candidate == self.saved {
            self.dirty_since = None;
            return;
        }
        let since = *self.dirty_since.get_or_insert_with(Instant::now);
        if since.elapsed() < AUTO_SAVE_DELAY {
            return;
        }
        self.dirty_since = None;
        self.saved = candidate.clone();
        self.draft = candidate;
        self.set_status(self.status_text("SettingsSaved"), false);
        actions.push(UiAction::SaveSettings(Box::new(self.draft.clone())));
    }

    /// Persists a pending edit immediately (used before the window closes or is dismissed).
    fn flush_pending(&mut self, actions: &mut Vec<UiAction>) {
        let candidate = self.candidate();
        if candidate == self.saved {
            return;
        }
        self.dirty_since = None;
        self.saved = candidate.clone();
        self.draft = candidate;
        actions.push(UiAction::SaveSettings(Box::new(self.draft.clone())));
    }

    /// Saves whatever is pending, then asks the controller to close the window.
    fn close_actions(&mut self) -> Vec<UiAction> {
        let mut actions = Vec::new();
        self.flush_pending(&mut actions);
        actions.push(UiAction::CancelSettings);
        actions
    }

    fn save(&mut self) -> Vec<UiAction> {
        // A location chosen in the Location dialog lives in the shared snapshot until saved.
        if let Some(location) = self.pending_location.take() {
            self.draft.Country = location.country;
            self.draft.City = location.city;
            self.draft.Latitude = Some(location.latitude);
            self.draft.Longitude = Some(location.longitude);
            self.draft.Timezone = location.timezone;
        }
        self.saved = self.draft.clone();
        self.dirty_since = None;
        self.set_status(self.status_text("SettingsSaved"), false);
        vec![UiAction::SaveSettings(Box::new(self.draft.clone()))]
    }

    /// Localized status text from the embedded English catalog (the shared localizer is not
    /// available inside `save`, which may also run from a key event).
    fn status_text(&self, key: &str) -> String {
        localization::Localizer::new(self.draft.language()).text(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dropdown;

    fn screen() -> SettingsScreen {
        SettingsScreen::new(AppSettings::default())
    }

    #[test]
    fn unchanged_settings_are_never_saved_again() {
        let mut screen = screen();
        screen.dirty_since = Some(Instant::now() - AUTO_SAVE_DELAY);
        let mut actions = Vec::new();
        screen.auto_save(&mut actions);
        assert!(actions.is_empty());
        assert!(screen.dirty_since.is_none());
    }

    #[test]
    fn valid_edits_are_saved_once_after_the_quiet_period() {
        let mut screen = screen();
        screen.draft.HighContrast = !screen.draft.HighContrast;
        let expected = screen.draft.HighContrast;

        let mut actions = Vec::new();
        screen.auto_save(&mut actions);
        assert!(actions.is_empty(), "must wait for the quiet period");
        assert!(screen.dirty_since.is_some());

        screen.dirty_since = Some(Instant::now() - AUTO_SAVE_DELAY);
        screen.auto_save(&mut actions);
        assert_eq!(actions.len(), 1);
        match &actions[0] {
            UiAction::SaveSettings(settings) => assert_eq!(settings.HighContrast, expected),
            other => panic!("expected a save action, got {other:?}"),
        }
        assert_eq!(screen.saved.HighContrast, expected);
        assert_eq!(
            screen
                .status
                .as_ref()
                .map(|(text, error)| (text.as_str(), *error)),
            Some(("Settings saved.", false))
        );

        // Exactly once: the next pass has nothing left to save.
        let mut again = Vec::new();
        screen.auto_save(&mut again);
        assert!(again.is_empty());
    }

    #[test]
    fn adjustment_steppers_clamp_and_are_saved_automatically() {
        let mut screen = screen();
        for _ in 0..40 {
            screen.step_adjustment(PrayerName::Maghrib, 1);
        }
        assert_eq!(screen.draft.Adjustments.get(PrayerName::Maghrib), 30);
        for _ in 0..70 {
            screen.step_adjustment(PrayerName::Maghrib, -1);
        }
        assert_eq!(screen.draft.Adjustments.get(PrayerName::Maghrib), -30);
        screen.step_adjustment(PrayerName::Maghrib, 1);
        screen.step_adjustment(PrayerName::Maghrib, 1);
        assert_eq!(screen.draft.Adjustments.get(PrayerName::Maghrib), -28);

        screen.dirty_since = Some(Instant::now() - AUTO_SAVE_DELAY);
        let mut actions = Vec::new();
        screen.auto_save(&mut actions);
        match &actions[0] {
            UiAction::SaveSettings(settings) => {
                assert_eq!(settings.Adjustments.get(PrayerName::Maghrib), -28)
            }
            other => panic!("expected a save action, got {other:?}"),
        }
    }

    #[test]
    fn closing_flushes_a_pending_change_once() {
        let mut screen = screen();
        screen.draft.HighContrast = !screen.draft.HighContrast;
        let actions = screen.close_actions();
        assert_eq!(actions.len(), 2);
        assert!(matches!(&actions[0], UiAction::SaveSettings(_)));
        assert_eq!(actions[1], UiAction::CancelSettings);

        let mut again = Vec::new();
        screen.flush_pending(&mut again);
        assert!(again.is_empty(), "the flushed change must not repeat");
    }

    #[test]
    fn external_settings_are_adopted_only_without_local_edits() {
        let mut snapshot = crate::shared::Snapshot::default();
        snapshot.settings.ShowTaskbarStrip = false;
        let shared = crate::shared::SharedUi::new(snapshot);

        // Idle window: the widget menu's change reaches the checkbox.
        let mut idle = screen();
        idle.sync_external_settings(&shared);
        assert!(!idle.draft.ShowTaskbarStrip);
        assert_eq!(idle.draft, idle.saved);

        // A local edit wins over the external value.
        let mut edited = screen();
        edited.draft.HighContrast = !edited.saved.HighContrast;
        edited.sync_external_settings(&shared);
        assert_ne!(edited.draft.HighContrast, edited.saved.HighContrast);
    }

    #[test]
    fn save_emits_the_stepped_adjustments() {
        let mut valid = screen();
        valid.step_adjustment(PrayerName::Fajr, 5);
        let actions = valid.save();
        assert_eq!(actions.len(), 1);
        match &actions[0] {
            UiAction::SaveSettings(settings) => {
                assert_eq!(settings.Adjustments.get(PrayerName::Fajr), 5)
            }
            other => panic!("expected a save action, got {other:?}"),
        }
        // The baseline is updated so the automatic save does not repeat it.
        assert_eq!(valid.saved, valid.draft);
    }

    #[test]
    fn wheel_burst_is_counted_once_per_notch_and_clamped() {
        let shared = crate::shared::SharedUi::new(crate::shared::Snapshot::default());
        let mut screen = screen();
        screen.viewport_height = 400.0;
        screen.content_height = 1000.0;
        for _ in 0..3 {
            screen.event(
                &UiEvent::Wheel {
                    x: 0.0,
                    y: 0.0,
                    delta: -1.0,
                },
                &shared,
            );
        }
        // Exactly three notches at 48 px, not the 1+2+3 double count of the old code.
        assert_eq!(screen.scroll, 3.0 * 48.0);
        for _ in 0..20 {
            screen.event(
                &UiEvent::Wheel {
                    x: 0.0,
                    y: 0.0,
                    delta: -1.0,
                },
                &shared,
            );
        }
        assert_eq!(screen.scroll, 600.0);
    }

    #[test]
    fn any_press_outside_an_open_dropdown_dismisses_it() {
        let shared = crate::shared::SharedUi::new(crate::shared::Snapshot::default());
        let mut screen = screen();
        let open = |screen: &mut SettingsScreen| {
            screen.dropdown = Some(Dropdown {
                target: Target::Language,
                list: DropdownList {
                    field: Rect::new(10.0, 10.0, 200.0, 34.0),
                    surface: Rect::new(10.0, 44.0, 200.0, 124.0),
                    options: vec!["English".into(), "Arabic".into()],
                    selected: 0,
                    scroll: 0.0,
                    reveal_selected: false,
                },
            });
        };

        // Presses on the field (toggle) and on the list (selection) keep it open.
        open(&mut screen);
        screen.event(&UiEvent::LeftDown { x: 20.0, y: 20.0 }, &shared);
        assert!(screen.dropdown.is_some());
        screen.event(&UiEvent::LeftDown { x: 20.0, y: 60.0 }, &shared);
        assert!(screen.dropdown.is_some());

        // Empty space has no clickable id, yet it must still dismiss the list.
        screen.event(&UiEvent::LeftDown { x: 400.0, y: 400.0 }, &shared);
        assert!(screen.dropdown.is_none());

        // A right click outside dismisses it as well.
        open(&mut screen);
        screen.event(&UiEvent::RightUp { x: 400.0, y: 400.0 }, &shared);
        assert!(screen.dropdown.is_none());

        // And a right click inside the list keeps it.
        open(&mut screen);
        screen.event(&UiEvent::RightUp { x: 20.0, y: 60.0 }, &shared);
        assert!(screen.dropdown.is_some());
    }

    fn long_dropdown(surface: Rect, selected: usize) -> Dropdown {
        Dropdown {
            target: Target::Method,
            list: DropdownList {
                field: Rect::new(10.0, 200.0, 200.0, 34.0),
                surface,
                options: (0..19).map(|index| format!("Option {index}")).collect(),
                selected,
                scroll: 0.0,
                reveal_selected: false,
            },
        }
    }

    #[test]
    fn long_dropdown_stays_inside_bounds_and_opens_toward_the_roomier_side() {
        let bounds = Rect::new(0.0, 50.0, 400.0, 400.0);
        let content = 19.0 * dropdown::ITEM_HEIGHT;

        // More room below than above: opens below and is capped at the bottom edge.
        let field = Rect::new(20.0, 100.0, 200.0, 34.0);
        let surface = dropdown::surface(field, content, bounds);
        assert_eq!(surface.y, field.bottom() + 4.0);
        assert_eq!(surface.bottom(), bounds.bottom());
        assert!(surface.height < content);

        // More room above than below: opens upward and is capped at the top edge.
        let field = Rect::new(20.0, 400.0, 200.0, 34.0);
        let surface = dropdown::surface(field, content, bounds);
        assert_eq!(surface.bottom(), field.y - 4.0);
        assert_eq!(surface.y, bounds.y);

        // A short list opens below at its full height.
        let field = Rect::new(20.0, 100.0, 200.0, 34.0);
        let surface = dropdown::surface(field, 2.0 * dropdown::ITEM_HEIGHT, bounds);
        assert_eq!(surface.y, field.bottom() + 4.0);
        assert_eq!(surface.height, 2.0 * dropdown::ITEM_HEIGHT);
    }

    #[test]
    fn wheel_scrolls_an_open_dropdown_instead_of_the_page() {
        let shared = crate::shared::SharedUi::new(crate::shared::Snapshot::default());
        let mut screen = screen();
        screen.viewport_height = 400.0;
        screen.content_height = 1000.0;
        screen.dropdown = Some(long_dropdown(Rect::new(10.0, 100.0, 200.0, 120.0), 0));

        screen.event(
            &UiEvent::Wheel {
                x: 50.0,
                y: 150.0,
                delta: -1.0,
            },
            &shared,
        );
        let dropdown = screen.dropdown.as_ref().expect("list stays open");
        assert_eq!(dropdown.list.scroll, dropdown::WHEEL_STEP);
        assert_eq!(
            screen.scroll, 0.0,
            "the page must not scroll under the list"
        );

        for _ in 0..30 {
            screen.event(
                &UiEvent::Wheel {
                    x: 50.0,
                    y: 150.0,
                    delta: -1.0,
                },
                &shared,
            );
        }
        let max = screen.dropdown.as_ref().unwrap().list.max_scroll();
        assert_eq!(screen.dropdown.as_ref().unwrap().list.scroll, max);

        screen.event(
            &UiEvent::Wheel {
                x: 50.0,
                y: 150.0,
                delta: 1.0,
            },
            &shared,
        );
        assert_eq!(
            screen.dropdown.as_ref().unwrap().list.scroll,
            max - dropdown::WHEEL_STEP
        );

        // A wheel anywhere while the list is open (including over the field that opened it)
        // scrolls the list and keeps it open.
        screen.event(
            &UiEvent::Wheel {
                x: 350.0,
                y: 350.0,
                delta: 1.0,
            },
            &shared,
        );
        assert!(screen.dropdown.is_some());
        assert_eq!(
            screen.dropdown.as_ref().unwrap().list.scroll,
            max - 2.0 * dropdown::WHEEL_STEP
        );
        assert_eq!(screen.scroll, 0.0);

        // Once the list is closed, the wheel scrolls the page again.
        screen.event(&UiEvent::KeyDown { vk: 0x1B }, &shared);
        assert!(screen.dropdown.is_none());
        screen.event(
            &UiEvent::Wheel {
                x: 350.0,
                y: 350.0,
                delta: -1.0,
            },
            &shared,
        );
        assert_eq!(screen.scroll, 48.0);
    }

    #[test]
    fn imported_sound_is_adopted_into_the_draft_so_saving_keeps_it() {
        let mut screen = screen();
        let mut snapshot = crate::shared::Snapshot::default();
        let mut shared = crate::shared::SharedUi::new(snapshot.clone());
        // The first observation only records the counter and leaves the draft alone.
        screen.sync_imported_sound(&shared);
        assert_eq!(screen.sound_imports, Some(0));

        // Importing a sound persists it in the controller and bumps the counter. The draft must
        // follow, otherwise the debounced auto-save writes the old built-in choice back.
        snapshot.settings.CustomSoundFile = Some("adhan-1a2b3c4d.mp3".into());
        snapshot.settings.SoundChoice = SoundChoice::Custom;
        snapshot.sound_imports = 1;
        shared.update(snapshot);
        screen.sync_imported_sound(&shared);
        assert_eq!(
            screen.draft.CustomSoundFile.as_deref(),
            Some("adhan-1a2b3c4d.mp3")
        );
        assert_eq!(screen.draft.SoundChoice, SoundChoice::Custom);
    }

    #[test]
    fn opening_a_long_dropdown_reveals_the_selected_option() {
        let mut list = long_dropdown(Rect::new(10.0, 100.0, 200.0, 124.0), 17).list;
        list.reveal_selected = true;
        list.reveal_selected();
        let top = 17.0 * dropdown::ITEM_HEIGHT;
        assert!(top >= list.scroll);
        assert!(top + dropdown::ITEM_HEIGHT <= list.scroll + list.inner_height() + 0.01);
        assert!(list.scroll <= list.max_scroll());
    }
}
