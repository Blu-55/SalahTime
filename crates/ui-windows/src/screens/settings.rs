//! Settings window: sidebar navigation with General, Prayer Times, Notifications, Appearance and
//! About pages. Ported from `SettingsWindow.xaml` / `.xaml.cs`.

use prayer_engine::{
    AsrSchool, CalculationMethod, HighLatitudeRule, NextPrayerDisplay, PrayerName, SoundChoice,
    TaskbarSide, TimeFormatPreference,
};
use settings::{AppSettings, PrayerAdjustments};

use crate::geometry::{Column, HAlign, Insets, Rect, VAlign};
use crate::painter::{Painter, TextStyle};
use crate::shared::{SharedUi, UiAction};
use crate::theme::{self, Theme};
use crate::ui::{self, ButtonKind, Id, Interaction};
use crate::window::{CloseBehavior, Screen, UiEvent};

const SIDEBAR_WIDTH: f32 = 216.0;
const PADDING: f32 = 26.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    General,
    PrayerTimes,
    Notifications,
    Appearance,
    About,
}

impl Page {
    const ALL: [Page; 5] = [
        Page::General,
        Page::PrayerTimes,
        Page::Notifications,
        Page::Appearance,
        Page::About,
    ];

    fn label_key(self) -> &'static str {
        match self {
            Page::General => "NavGeneral",
            Page::PrayerTimes => "NavPrayerTimes",
            Page::Notifications => "NavNotifications",
            Page::Appearance => "NavAppearance",
            Page::About => "NavAbout",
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
}

struct Dropdown {
    target: Target,
    field: Rect,
    options: Vec<String>,
    selected: usize,
}

#[derive(Clone, Default)]
struct TextInput {
    text: String,
}

impl TextInput {
    fn new(value: i32) -> Self {
        Self {
            text: value.to_string(),
        }
    }

    fn parse(&self) -> Option<i32> {
        self.text.trim().parse().ok()
    }

    fn edit(&mut self, focused: bool, chars: &[char], keys: &[u32]) {
        if !focused {
            return;
        }
        for ch in chars {
            if !ch.is_control() {
                self.text.push(*ch);
            }
        }
        for key in keys {
            match *key {
                0x08 => {
                    self.text.pop();
                }
                0x2E => self.text.clear(),
                _ => {}
            }
        }
    }
}

pub struct SettingsScreen {
    interaction: Interaction,
    draft: AppSettings,
    page: Page,
    dropdown: Option<Dropdown>,
    scroll: f32,
    content_height: f32,
    status: Option<(String, bool)>,
    adjustments: [TextInput; 5],
    credits_open: bool,
    /// Location picked in the modal Location dialog but not saved yet.
    pending_location: Option<prayer_engine::LocationSelection>,
}

impl SettingsScreen {
    pub fn new(settings: AppSettings) -> Self {
        let adjustments = std::array::from_fn(|index| {
            TextInput::new(
                settings
                    .Adjustments
                    .get(PrayerAdjustments::ADJUSTABLE_PRAYERS[index]),
            )
        });
        Self {
            interaction: Interaction::default(),
            draft: settings,
            page: Page::General,
            dropdown: None,
            scroll: 0.0,
            content_height: 0.0,
            status: None,
            adjustments,
            credits_open: false,
            pending_location: None,
        }
    }

    fn theme(&self) -> Theme {
        Theme::from_settings(
            &self.draft.Theme,
            &self.draft.AccentColor,
            self.draft.RoundedCorners,
        )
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
                    field,
                    options,
                    selected,
                });
            }
        }
        column.row_gap(0.0, 10.0);
    }

    fn paint_dropdown(&mut self, p: &mut Painter, theme: &Theme, rtl: bool) {
        let Some(dropdown) = self.dropdown.take() else {
            return;
        };
        let item_height = 30.0;
        let list_height = item_height * dropdown.options.len() as f32 + 4.0;
        let mut field = dropdown.field;
        // Open upwards when there is not enough room below.
        if field.bottom() + list_height > p.size().height - 8.0 {
            field.y = (field.y - list_height - 4.0).max(8.0);
        }
        let surface = Rect::new(field.x, field.bottom() + 4.0, field.width, list_height);
        p.fill_round_rect(surface, theme.radius_control, theme.palette.card);
        p.stroke_round_rect(surface, theme.radius_control, theme.palette.border, 1.0);

        let mut item_rect = Rect::new(
            surface.x + 2.0,
            surface.y + 2.0,
            surface.width - 4.0,
            item_height,
        );
        let mut chosen = None;
        for (index, option) in dropdown.options.iter().enumerate() {
            if ui::combo_item(
                p,
                theme,
                &mut self.interaction,
                Id::index("dropdown-item", index),
                item_rect,
                option,
                index == dropdown.selected,
                rtl,
            ) {
                chosen = Some(index);
            }
            item_rect.y += item_height;
        }
        match chosen {
            Some(index) => self.apply_dropdown(dropdown.target, index),
            None => {
                // A click outside the field dismisses the list (a click on the field itself is
                // the toggle handled in `combo_row`).
                let (mx, my) = self.interaction.mouse;
                let clicked_outside =
                    self.interaction.clicked.is_some() && !dropdown.field.contains(mx, my);
                if !clicked_outside {
                    self.dropdown = Some(dropdown);
                }
            }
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

    fn hint(&self, p: &mut Painter, theme: &Theme, rect: Rect, text: &str, rtl: bool) -> f32 {
        let style = TextStyle::new(12.0, theme.palette.text_muted).rtl(rtl);
        p.text(text, rect, &style).height.max(16.0)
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
        let mut column = Column::new(area, rtl);
        // -------- General --------
        let card = column.row(334.0);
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
        let card = column.row_gap(14.0, 330.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionTaskbar"), rtl);
        let row = c.row(28.0);
        let label = shared.text("ShowTaskbarStrip");
        let mut value = self.draft.ShowTaskbarStrip;
        self.check(
            p,
            theme,
            row,
            Id::new("show_strip"),
            &label,
            &mut value,
            rtl,
        );
        self.draft.ShowTaskbarStrip = value;
        let hint = c.row(38.0);
        self.hint(p, theme, hint, &shared.text("WidgetPlacementNote"), rtl);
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
        let hint = c.row(20.0);
        self.hint(p, theme, hint, &shared.text("TaskbarSideHint"), rtl);
        let hint = c.row(38.0);
        self.hint(p, theme, hint, &shared.text("TaskbarStripHint"), rtl);
        if !shared.snapshot.taskbar_supported {
            let warning = c.row(58.0);
            let style = TextStyle::new(12.0, theme.danger).rtl(rtl);
            p.text(&shared.text("TaskbarWidgetUnavailable"), warning, &style);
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
        let mut column = Column::new(area, rtl);

        // -------- Location --------
        let card = column.row(150.0);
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
                &format!("{}, {}", location.latitude, location.longitude),
                c.row(18.0),
                &style,
            );
            p.text(&location.timezone, c.row(18.0), &style);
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
        let card = column.row_gap(14.0, 250.0);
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
        let card = column.row_gap(14.0, 190.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionAdjustmentsCard"), rtl);
        let hint = c.row(18.0);
        self.hint(p, theme, hint, &shared.text("AdjustmentsHint"), rtl);
        let fields_row = c.row_gap(6.0, 58.0);
        let field_width = (fields_row.width - 4.0 * 8.0) / 5.0;
        let mut x = fields_row.x;
        for (index, prayer) in PrayerName::OBLIGATORY.into_iter().enumerate() {
            let field = Rect::new(x, fields_row.y, field_width.max(40.0), fields_row.height);
            let label_rect = Rect::new(field.x, field.y, field.width, 18.0);
            self.field_label(p, theme, label_rect, &shared.prayer_name(prayer), rtl);
            let input_rect = Rect::new(field.x, field.y + 20.0, field.width, 32.0);
            let id = Id::index("adjustment", index);
            let focused = self.interaction.focus == Some(id);
            ui::text_field(
                p,
                theme,
                &mut self.interaction,
                id,
                input_rect,
                &self.adjustments[index].text,
                "0",
                focused,
                false,
            );
            x += field_width + 8.0;
        }

        // -------- Data --------
        let card = column.row_gap(14.0, 120.0);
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
        let attribution = c.row(18.0);
        self.hint(
            p,
            theme,
            attribution,
            &shared.text("ProviderAttribution"),
            rtl,
        );
        let offline = c.row(18.0);
        self.hint(
            p,
            theme,
            offline,
            &shared.text("Source_OfflineCalculation"),
            rtl,
        );
    }

    fn paint_notifications(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
    ) {
        let snapshot = &shared.snapshot;
        let mut column = Column::new(area, rtl);

        // -------- Alerts --------
        let card = column.row(368.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionAlertsCard"), rtl);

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
        let hint = c.row(32.0);
        self.hint(p, theme, hint, &shared.text("NotificationsHint"), rtl);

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

        // Prayer-time notification: exactly when the prayer time starts.
        let row = c.row(28.0);
        let label = shared.text("PrayerTimeNotificationEnabled");
        let mut value = self.draft.PrayerTimeNotificationEnabled;
        self.check(
            p,
            theme,
            row,
            Id::new("prayer_time_notification"),
            &label,
            &mut value,
            rtl,
        );
        self.draft.PrayerTimeNotificationEnabled = value;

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

        // "Send test notification": fires one native Windows notification immediately.
        let button_row = c.row_gap(10.0, 30.0);
        let label = shared.text("TestNotification");
        let width = (ui::measure_line(p, &label, 13.0, 400).width + 24.0).max(96.0);
        let rect = if rtl {
            Rect::new(
                (button_row.right() - width).max(button_row.x),
                button_row.y,
                width,
                button_row.height,
            )
        } else {
            Rect::new(button_row.x, button_row.y, width, button_row.height)
        };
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
        let card = column.row_gap(14.0, 430.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionSoundCard"), rtl);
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
            self.interaction.register(id, row);
            let center = (
                if rtl { row.right() - 9.0 } else { row.x + 9.0 },
                row.y + row.height / 2.0,
            );
            let selected = (index == 1) == (self.draft.SoundChoice == SoundChoice::Custom);
            p.stroke_ellipse(
                center,
                8.0,
                8.0,
                if selected {
                    theme.accent.normal
                } else {
                    theme.palette.border
                },
                1.2,
            );
            if selected {
                p.fill_ellipse(center, 4.0, 4.0, theme.accent.normal);
            }
            let style = TextStyle::new(13.0, theme.palette.text_primary)
                .align(HAlign::Start)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false);
            let text_rect = if rtl {
                Rect::new(row.x, row.y, row.width - 26.0, row.height)
            } else {
                Rect::new(row.x + 26.0, row.y, row.width - 26.0, row.height)
            };
            p.text(&shared.text(key), text_rect, &style);
            if self.interaction.was_clicked(id) {
                self.draft.SoundChoice = if index == 1 {
                    SoundChoice::Custom
                } else {
                    SoundChoice::BuiltInChime
                };
            }
        }

        let file_text = match &self.draft.CustomSoundFile {
            Some(name) => shared.format("CustomSoundFile", &[name]),
            None => shared.text("NoCustomSound"),
        };
        let file_row = c.row(20.0);
        self.hint(p, theme, file_row, &file_text, rtl);

        let mut entries: Vec<(Id, String, f32)> = [
            ("browse", "Browse"),
            ("test", "TestSound"),
            ("stop", "Stop"),
            ("restore", "RestoreBuiltIn"),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (_, key))| {
            let label = shared.text(key);
            let width = (ui::measure_line(p, &label, 13.0, 400).width + 24.0).max(96.0);
            (Id::index("sound_button", index), label, width)
        })
        .collect();
        // WPF mirrors a horizontal StackPanel in RTL: the first button sits on the right.
        if rtl {
            entries.reverse();
        }
        let buttons = c.row_gap(4.0, 30.0);
        let total: f32 = entries.iter().map(|(_, _, width)| width + 8.0).sum::<f32>() - 8.0;
        let mut x = if rtl {
            (buttons.right() - total).max(buttons.x)
        } else {
            buttons.x
        };
        for (id, label, width) in entries {
            let rect = Rect::new(x, buttons.y, width, buttons.height);
            ui::button(
                p,
                theme,
                &mut self.interaction,
                id,
                rect,
                &label,
                ButtonKind::Secondary,
                rtl,
            );
            x += width + 8.0;
        }

        let volume_label = c.row_gap(8.0, 18.0);
        self.field_label(p, theme, volume_label, &shared.text("VolumeLabel"), rtl);
        let slider_row = c.row(24.0);
        let percent = format!("{}%", (self.draft.Volume * 100.0).round() as i32);
        let percent_width = 44.0;
        let percent_gap = 12.0;
        let track_width = (slider_row.width - percent_width - percent_gap).max(80.0);
        // Mirrors the WPF grid (slider *, 12, percent 44) in RTL.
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

        let licenses = c.row_gap(10.0, 80.0);
        let style = TextStyle::new(11.5, theme.palette.text_muted).rtl(rtl);
        p.text(&shared.text("AudioLicenses"), licenses, &style);

        let _ = snapshot;
    }

    fn paint_appearance(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
    ) {
        let mut column = Column::new(area, rtl);

        // -------- Theme --------
        let card = column.row(250.0);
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
        let swatches = c.row(34.0);
        let item_width = swatches.width / theme::ACCENTS.len() as f32;
        // WPF mirrors a horizontal StackPanel in RTL: Emerald sits on the right.
        let order: Vec<usize> = if rtl {
            (0..theme::ACCENTS.len()).rev().collect()
        } else {
            (0..theme::ACCENTS.len()).collect()
        };
        for (index, name) in order.into_iter().map(|i| (i, &theme::ACCENTS[i])) {
            let slot = if rtl {
                (theme::ACCENTS.len() - 1 - index) as f32
            } else {
                index as f32
            };
            let item = Rect::new(
                swatches.x + slot * item_width,
                swatches.y,
                item_width,
                swatches.height,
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
        let hint = c.row(36.0);
        self.hint(p, theme, hint, &shared.text("AppearanceHint"), rtl);

        // -------- Preview --------
        let card = column.row_gap(14.0, 300.0);
        self.card_begin(p, theme, card);
        let inner = card.inset(Insets::xy(16.0, 14.0, 16.0, 14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, theme, title, &shared.text("SectionPreviewCard"), rtl);
        let preview = c.row(150.0);
        let hero_width = preview.width * 0.55;
        let hero = Rect::new(preview.x, preview.y, hero_width, preview.height);
        p.fill_round_rect(hero, theme.radius_card, theme.palette.card);
        p.stroke_round_rect(hero, theme.radius_card, theme.gold, 1.0);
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

    fn paint_about(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
    ) -> Vec<UiAction> {
        crate::screens::about::paint_about_content(
            p,
            theme,
            shared,
            area,
            rtl,
            Some(&mut self.interaction),
        )
    }
}

impl Screen for SettingsScreen {
    fn paint(&mut self, p: &mut Painter, shared: &SharedUi) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let rtl = shared.rtl();
        let theme = self.theme();
        let full = Rect::from_size(p.size());
        p.clear(theme.palette.window);
        self.interaction.begin_frame();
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
        let chars = std::mem::take(&mut self.interaction.chars);
        let keys = std::mem::take(&mut self.interaction.keys);

        for (index, input) in self.adjustments.iter_mut().enumerate() {
            let focused = self.interaction.focus == Some(Id::index("adjustment", index));
            input.edit(focused, &chars, &keys);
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
                p.fill_round_rect(item, theme.radius_control, theme.accent.deep);
                p.fill_round_rect(
                    Rect::new(
                        if rtl { item.right() - 3.0 } else { item.x },
                        item.y + 6.0,
                        3.0,
                        item.height - 12.0,
                    ),
                    1.5,
                    theme.accent.normal,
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
            let style = TextStyle::new(
                12.0,
                if *is_error {
                    theme.danger
                } else {
                    theme.accent.normal
                },
            )
            .rtl(rtl);
            p.text(
                text,
                Rect::new(footer.x, footer.y, footer.width, 30.0),
                &style,
            );
        }
        let save = Rect::new(footer.x, footer.bottom() - 78.0, footer.width, 36.0);
        ui::button(
            p,
            &theme,
            &mut self.interaction,
            Id::new("save"),
            save,
            &shared.text("Save"),
            ButtonKind::Primary,
            rtl,
        );
        let cancel = Rect::new(footer.x, footer.bottom() - 36.0, footer.width, 32.0);
        ui::button(
            p,
            &theme,
            &mut self.interaction,
            Id::new("cancel"),
            cancel,
            &shared.text("Cancel"),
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
            Page::Notifications => self.paint_notifications(p, &theme, shared, area, rtl),
            Page::Appearance => self.paint_appearance(p, &theme, shared, area, rtl),
            Page::About => actions.extend(self.paint_about(p, &theme, shared, area, rtl)),
        }
        p.pop_clip();

        // Content height for scrolling: the last card bottom is tracked by the page helpers via
        // the fixed card heights; recompute from the current page's tallest layout.
        self.content_height = match self.page {
            Page::General => 334.0 + 14.0 + 330.0,
            Page::PrayerTimes => 150.0 + 14.0 + 250.0 + 14.0 + 190.0 + 14.0 + 120.0,
            Page::Notifications => 368.0 + 14.0 + 430.0,
            Page::Appearance => 250.0 + 14.0 + 300.0,
            Page::About => 520.0,
        };

        self.paint_dropdown(p, &theme, rtl);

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

        if self.interaction.was_clicked(Id::new("save")) {
            actions.extend(self.save());
        }
        if self.interaction.was_clicked(Id::new("cancel")) {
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
        for (index, key) in ["browse", "test", "stop", "restore"]
            .into_iter()
            .enumerate()
        {
            if self
                .interaction
                .was_clicked(Id::index("sound_button", index))
            {
                actions.push(match key {
                    "browse" => UiAction::BrowseSound,
                    "test" => UiAction::TestSound,
                    "stop" => UiAction::StopSound,
                    _ => UiAction::RestoreBuiltIn,
                });
            }
        }
        actions
    }

    fn event(&mut self, event: &UiEvent, _shared: &SharedUi) -> Vec<UiAction> {
        self.interaction.on_event(event);
        match event {
            UiEvent::Wheel { .. } => {
                let delta = self.interaction.wheel;
                let viewport = 600.0f32;
                self.scroll =
                    ui::scroll_offset(self.scroll - delta * 60.0, self.content_height, viewport);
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
                0x1B => return vec![UiAction::CancelSettings],
                0x0D if self.interaction.focus.is_none() => return self.save(),
                _ => {}
            },
            UiEvent::Message { msg, .. } if *msg == 0x0010 => {
                return vec![UiAction::CancelSettings];
            }
            _ => {}
        }
        Vec::new()
    }

    fn close_behavior(&self) -> CloseBehavior {
        CloseBehavior::Destroy
    }
}

impl SettingsScreen {
    fn save(&mut self) -> Vec<UiAction> {
        let mut adjustments = PrayerAdjustments::default();
        for (index, prayer) in PrayerName::OBLIGATORY.into_iter().enumerate() {
            let Some(value) = self.adjustments[index].parse() else {
                self.status = Some((self.status_text("InvalidAdjustment"), true));
                return Vec::new();
            };
            if !(-30..=30).contains(&value) {
                self.status = Some((self.status_text("InvalidAdjustment"), true));
                return Vec::new();
            }
            adjustments.set(prayer, value);
        }
        self.draft.Adjustments = adjustments;
        // A location chosen in the Location dialog lives in the shared snapshot until saved.
        if let Some(location) = self.pending_location.take() {
            self.draft.Country = location.country;
            self.draft.City = location.city;
            self.draft.Latitude = Some(location.latitude);
            self.draft.Longitude = Some(location.longitude);
            self.draft.Timezone = location.timezone;
        }
        self.status = Some((self.status_text("SettingsSaved"), false));
        vec![UiAction::SaveSettings(Box::new(self.draft.clone()))]
    }

    /// Localized status text from the embedded English catalog (the shared localizer is not
    /// available inside `save`, which may also run from a key event).
    fn status_text(&self, key: &str) -> String {
        localization::Localizer::new(self.draft.language()).text(key)
    }
}
