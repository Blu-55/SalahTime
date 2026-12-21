//! First-run onboarding: language, location, calculation, preferences, sample schedule.
//! Ported from `OnboardingWindow.xaml` / `.xaml.cs`.
//!
//! Dropdowns are drawn as cycling selectors (click advances to the next choice) to keep the
//! first-run window free of overlay popups; all values and labels match the original.

use prayer_engine::{AsrSchool, CalculationMethod, HighLatitudeRule, Lang, PrayerName};
use settings::AppSettings;

use crate::geometry::{Column, HAlign, Insets, Rect, VAlign};
use crate::painter::{Painter, TextStyle};
use crate::shared::{SharedUi, UiAction};
use crate::theme::Theme;
use crate::ui::{self, ButtonKind, Id, Interaction};
use crate::window::{CloseBehavior, Screen, UiEvent};

use super::location::LocationDraft;

pub struct OnboardingScreen {
    interaction: Interaction,
    draft: AppSettings,
    location: LocationDraft,
    scroll: f32,
    content_height: f32,
    status: Option<String>,
}

impl OnboardingScreen {
    pub fn new(settings: AppSettings) -> Self {
        let location = LocationDraft::from_settings(&settings);
        Self {
            interaction: Interaction::default(),
            draft: settings,
            location,
            scroll: 0.0,
            content_height: 0.0,
            status: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn selector(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        column: &mut Column,
        id: Id,
        label: &str,
        value: &str,
        rtl: bool,
    ) -> bool {
        let label_rect = column.row(18.0);
        let style = TextStyle::new(12.5, theme.palette.text_secondary)
            .align(HAlign::Start)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(label, label_rect, &style);
        let field = column.row(32.0);
        ui::combo(
            p,
            theme,
            &mut self.interaction,
            id,
            field,
            value,
            false,
            rtl,
        );
        column.row(8.0);
        let _ = shared;
        self.interaction.was_clicked(id)
    }
}

impl Screen for OnboardingScreen {
    fn paint(&mut self, p: &mut Painter, shared: &SharedUi) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let rtl = shared.rtl();
        let theme = shared.snapshot.theme();
        let full = Rect::from_size(p.size());
        p.clear(theme.palette.window);
        self.interaction.begin_frame();
        let chars = std::mem::take(&mut self.interaction.chars);
        let keys = std::mem::take(&mut self.interaction.keys);
        self.location.edit(&self.interaction, &chars, &keys);

        let footer_height = 56.0;
        let header_height = 92.0;
        let viewport = Rect::new(
            full.x + 24.0,
            full.y + header_height,
            full.width - 48.0,
            full.height - header_height - footer_height - 12.0,
        );

        // Header with the accent bar.
        let accent_bar = Rect::new(full.x + 24.0, full.y + 20.0, 4.0, 54.0);
        p.fill_round_rect(accent_bar, 2.0, theme.accent.normal);
        let title_style = TextStyle::new(28.0, theme.gold)
            .weight(700)
            .align(HAlign::Start)
            .rtl(rtl)
            .wrap(false);
        p.text(
            &shared.text("OnboardingTitle"),
            Rect::new(full.x + 38.0, full.y + 18.0, full.width - 62.0, 36.0),
            &title_style,
        );
        let intro_style = TextStyle::new(13.0, theme.palette.text_muted).rtl(rtl);
        p.text(
            &shared.text("OnboardingIntro"),
            Rect::new(full.x + 38.0, full.y + 54.0, full.width - 62.0, 34.0),
            &intro_style,
        );

        p.push_clip(viewport);
        let area = Rect::new(
            viewport.x,
            viewport.y - self.scroll,
            viewport.width,
            viewport.height,
        );
        let mut column = Column::new(area, rtl);

        // -------- Language --------
        let language_card = column.row(112.0);
        ui::card(
            p,
            &theme,
            language_card,
            theme.palette.card,
            theme.palette.border,
        );
        let inner = language_card.inset(Insets::all(14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, &theme, title, &shared.text("LanguageLabel"), rtl);
        let segmented = c.row(36.0);
        let half = (segmented.width - 8.0) / 2.0;
        for (index, (code, label)) in [("en", "English"), ("ar", "العربية")]
            .into_iter()
            .enumerate()
        {
            let x = if rtl {
                segmented.right() - half - index as f32 * (half + 8.0)
            } else {
                segmented.x + index as f32 * (half + 8.0)
            };
            let rect = Rect::new(x, segmented.y, half, segmented.height);
            let id = Id::index("language", index);
            self.interaction.register(id, rect);
            let selected = self.draft.Language == code;
            p.fill_round_rect(
                rect,
                theme.radius_control,
                if selected {
                    theme.accent.deep
                } else {
                    theme.palette.secondary
                },
            );
            if selected {
                p.stroke_round_rect(rect, theme.radius_control, theme.accent.normal, 1.0);
            }
            let style = TextStyle::new(13.0, theme.palette.text_primary)
                .align(HAlign::Center)
                .valign(VAlign::Center)
                .wrap(false);
            p.text(label, rect, &style);
            if self.interaction.was_clicked(id) {
                self.draft.Language = code.to_string();
                actions.push(UiAction::SetLanguage(if code == "ar" {
                    Lang::Ar
                } else {
                    Lang::En
                }));
            }
        }

        // -------- Location --------
        let location_card = column.row_gap(14.0, 320.0);
        ui::card(
            p,
            &theme,
            location_card,
            theme.palette.card,
            theme.palette.border,
        );
        let inner = location_card.inset(Insets::all(14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, &theme, title, &shared.text("LocationSection"), rtl);
        actions.extend(self.location.paint(
            p,
            &theme,
            shared,
            &mut self.interaction,
            c.remaining(),
            rtl,
        ));

        // -------- Calculation --------
        let calculation_card = column.row_gap(14.0, 220.0);
        ui::card(
            p,
            &theme,
            calculation_card,
            theme.palette.card,
            theme.palette.border,
        );
        let inner = calculation_card.inset(Insets::all(14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, &theme, title, &shared.text("CalculationSection"), rtl);
        let methods: Vec<String> = CalculationMethod::ALL
            .iter()
            .map(|m| shared.text(&m.localization_key()))
            .collect();
        let method_index = self.draft.Method.index();
        if self.selector(
            p,
            &theme,
            shared,
            &mut c,
            Id::new("calc_method"),
            &shared.text("MethodLabel"),
            &methods[method_index],
            rtl,
        ) {
            self.draft.Method = CalculationMethod::ALL[(method_index + 1) % methods.len()];
        }
        let schools = [shared.text("AsrStandard"), shared.text("AsrHanafi")];
        let asr_index = AsrSchool::ALL
            .iter()
            .position(|s| *s == self.draft.AsrSchool)
            .unwrap_or(0);
        if self.selector(
            p,
            &theme,
            shared,
            &mut c,
            Id::new("calc_asr"),
            &shared.text("AsrSchoolLabel"),
            &schools[asr_index],
            rtl,
        ) {
            self.draft.AsrSchool = AsrSchool::ALL[(asr_index + 1) % schools.len()];
        }
        let rules: Vec<String> = HighLatitudeRule::ALL
            .iter()
            .map(|r| shared.text(&r.localization_key()))
            .collect();
        let rule_index = HighLatitudeRule::ALL
            .iter()
            .position(|r| *r == self.draft.HighLatitudeRule)
            .unwrap_or(0);
        if self.selector(
            p,
            &theme,
            shared,
            &mut c,
            Id::new("calc_highlat"),
            &shared.text("HighLatitudeLabel"),
            &rules[rule_index],
            rtl,
        ) {
            self.draft.HighLatitudeRule = HighLatitudeRule::ALL[(rule_index + 1) % rules.len()];
        }

        // -------- Preferences --------
        let preferences_card = column.row_gap(14.0, 230.0);
        ui::card(
            p,
            &theme,
            preferences_card,
            theme.palette.card,
            theme.palette.border,
        );
        let inner = preferences_card.inset(Insets::all(14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, &theme, title, &shared.text("PreferencesSection"), rtl);

        for (index, key) in ["StartWithWindows", "NotificationsEnabled"]
            .into_iter()
            .enumerate()
        {
            let row = c.row(28.0);
            let id = Id::index("preference", index);
            let mut value = if index == 0 {
                self.draft.StartWithWindows
            } else {
                self.draft.NotificationsEnabled
            };
            ui::checkbox(
                p,
                &theme,
                &mut self.interaction,
                id,
                row,
                value,
                &shared.text(key),
                rtl,
            );
            if self.interaction.was_clicked(id) {
                value = !value;
            }
            if index == 0 {
                self.draft.StartWithWindows = value;
            } else {
                self.draft.NotificationsEnabled = value;
            }
        }
        let sound_row = c.row(28.0);
        let mut sound_checked = self.draft.SoundEnabled;
        ui::checkbox(
            p,
            &theme,
            &mut self.interaction,
            Id::new("pref_sound"),
            sound_row,
            sound_checked,
            &shared.text("SoundEnabled"),
            rtl,
        );
        if self.interaction.was_clicked(Id::new("pref_sound")) {
            sound_checked = !sound_checked;
            self.draft.SoundEnabled = sound_checked;
        }
        let note = c.row(46.0);
        let style = TextStyle::new(12.0, theme.palette.text_muted).rtl(rtl);
        p.text(&shared.text("SoundOnboardingNote"), note, &style);

        // -------- Sample schedule --------
        let sample_card = column.row_gap(14.0, 210.0);
        ui::card(
            p,
            &theme,
            sample_card,
            theme.palette.card,
            theme.palette.border,
        );
        let inner = sample_card.inset(Insets::all(14.0));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, &theme, title, &shared.text("SampleSchedule"), rtl);
        match &shared.snapshot.today {
            Some(schedule) => {
                for prayer in PrayerName::ALL {
                    let Some(time) = schedule.get(prayer) else {
                        continue;
                    };
                    let row = c.row(24.0);
                    let style = TextStyle::new(12.5, theme.palette.text_primary)
                        .align(HAlign::Start)
                        .valign(VAlign::Center)
                        .rtl(rtl)
                        .wrap(false);
                    p.text(
                        &format!(
                            "{}  {}",
                            shared.prayer_name(prayer),
                            shared.snapshot.prayer_time(time)
                        ),
                        row,
                        &style,
                    );
                }
            }
            None => {
                let row = c.row(24.0);
                let style = TextStyle::new(12.5, theme.palette.text_muted).rtl(rtl);
                p.text(&shared.text("SampleScheduleHint"), row, &style);
            }
        }

        p.pop_clip();

        // -------- Footer --------
        let footer = Rect::new(
            full.x + 24.0,
            full.bottom() - footer_height,
            full.width - 48.0,
            40.0,
        );
        if let Some(status) = &self.status {
            let style = TextStyle::new(12.5, theme.danger).rtl(rtl);
            p.text(
                status,
                Rect::new(footer.x, footer.y - 22.0, footer.width, 20.0),
                &style,
            );
        }
        let finish_width = 170.0;
        let finish = Rect::new(
            if rtl {
                footer.x
            } else {
                footer.right() - finish_width
            },
            footer.y,
            finish_width,
            38.0,
        );
        ui::button(
            p,
            &theme,
            &mut self.interaction,
            Id::new("finish"),
            finish,
            &shared.text("FinishSetup"),
            ButtonKind::Primary,
            rtl,
        );
        if self.interaction.was_clicked(Id::new("finish")) {
            match self.location.resolved() {
                Ok(selection) => {
                    self.draft.Country = selection.country;
                    self.draft.City = selection.city;
                    self.draft.Latitude = Some(selection.latitude);
                    self.draft.Longitude = Some(selection.longitude);
                    self.draft.Timezone = selection.timezone;
                    actions.push(UiAction::FinishOnboarding(Box::new(self.draft.clone())));
                }
                Err(key) => self.status = Some(shared.text(&key)),
            }
        }

        self.content_height = 112.0 + 14.0 + 320.0 + 14.0 + 220.0 + 14.0 + 230.0 + 14.0 + 210.0;
        actions
    }
    fn event(&mut self, event: &UiEvent, _shared: &SharedUi) -> Vec<UiAction> {
        self.interaction.on_event(event);
        match event {
            UiEvent::Wheel { .. } => {
                let delta = self.interaction.wheel;
                self.scroll =
                    ui::scroll_offset(self.scroll - delta * 60.0, self.content_height, 660.0);
            }
            UiEvent::KeyDown { vk } if *vk == 0x1B => return vec![UiAction::CancelOnboarding],
            UiEvent::Message { msg, .. } if *msg == 0x0010 => {
                return vec![UiAction::CancelOnboarding];
            }
            _ => {}
        }
        Vec::new()
    }

    fn close_behavior(&self) -> CloseBehavior {
        CloseBehavior::Destroy
    }
}
