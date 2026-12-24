//! First-run onboarding: language, location, calculation, preferences, sample schedule.
//! Ported from `OnboardingWindow.xaml` / `.xaml.cs`.
//!
//! The selectors use the same scrollable dropdown widget as Settings, and the sample schedule
//! is calculated from the onboarding draft (location, method, school and high-latitude rule) so
//! it previews exactly what finishing setup will produce.

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate, Utc};
use prayer_engine::{
    AsrSchool, CalculationMethod, DailySchedule, HighLatitudeRule, Lang, LocationSelection,
    PrayerName, ScheduleOrigin, SoundChoice,
};
use settings::{AppSettings, PrayerAdjustments};

use crate::dropdown::DropdownList;
use crate::geometry::{Column, HAlign, Insets, Rect, VAlign, split_columns};
use crate::painter::{Painter, TextStyle};
use crate::shared::{SharedUi, UiAction};
use crate::theme::Theme;
use crate::ui::{self, ButtonKind, Id, Interaction};
use crate::window::{CloseBehavior, Screen, UiEvent};

use super::location::LocationDraft;

/// Card chrome of the Location section: the section title and the card's inner padding.
const LOCATION_TITLE: f32 = 24.0;
const CARD_INSET: f32 = 14.0;
/// Breathing room under the panel, so the last row never touches the card border (the panel's
/// own height is an exact multiple of its row heights).
const CARD_SLACK: f32 = 6.0;
/// Calculation card: title plus three label/field rows matching the Settings combo rows.
const CALCULATION_CARD: f32 = 250.0;
/// Sample schedule card: title plus six prayer rows.
const SAMPLE_CARD: f32 = 210.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectTarget {
    Method,
    Asr,
    HighLatitude,
}

struct Dropdown {
    target: SelectTarget,
    list: DropdownList,
}

/// Inputs that determine the previewed schedule; the preview is only recalculated when one of
/// them changes (or the refresh button is clicked).
#[derive(Clone, PartialEq)]
struct PreviewKey {
    date: NaiveDate,
    latitude: f64,
    longitude: f64,
    timezone: String,
    method: CalculationMethod,
    asr: AsrSchool,
    high_latitude: HighLatitudeRule,
    adjustments: PrayerAdjustments,
    refresh: u64,
}

/// Calculates today's prayer times for the onboarding draft. Mirrors the offline provider plus
/// the adjustment and high-latitude rollover handling used by the main schedule.
fn preview_schedule(
    settings: &AppSettings,
    location: &LocationSelection,
    date: NaiveDate,
) -> Option<DailySchedule> {
    let tz = prayer_engine::find_timezone(&location.timezone)?;
    let timings = prayer_engine::calculate_timings(
        date,
        location.latitude,
        location.longitude,
        tz,
        settings.Method,
        settings.AsrSchool,
        settings.HighLatitudeRule,
    )?;
    let mut times = BTreeMap::new();
    for prayer in PrayerName::ALL {
        let mut local = date.and_time(timings.get(prayer));
        if prayer != PrayerName::Sunrise {
            local += Duration::minutes(i64::from(settings.Adjustments.get(prayer)));
        }
        times.insert(prayer, local);
    }
    if let (Some(isha), Some(maghrib)) = (
        times.get(&PrayerName::Isha).copied(),
        times.get(&PrayerName::Maghrib).copied(),
    ) && isha <= maghrib
    {
        times.insert(PrayerName::Isha, isha + Duration::days(1));
    }
    Some(DailySchedule::new(
        date,
        location.timezone.clone(),
        times,
        ScheduleOrigin::OfflineCalculation,
        false,
        Utc::now(),
    ))
}

pub struct OnboardingScreen {
    interaction: Interaction,
    draft: AppSettings,
    location: LocationDraft,
    scroll: f32,
    content_height: f32,
    /// Height of the scrolling viewport, measured on the last paint (the wheel handler needs the
    /// real value, not a fixed 660 px: the window is resizable down to 760 x 540).
    viewport_height: f32,
    dropdown: Option<Dropdown>,
    /// Area an open dropdown must stay inside (the scrolling viewport, so it never covers the
    /// header, the footer or the Finish button).
    dropdown_bounds: Rect,
    status: Option<String>,
    preview_key: Option<PreviewKey>,
    preview: Option<DailySchedule>,
    refresh_tick: u64,
    /// Last observed custom-sound import counter; a new import is folded into the draft.
    sound_imports: Option<u32>,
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
            viewport_height: 660.0,
            dropdown: None,
            dropdown_bounds: Rect::default(),
            status: None,
            preview_key: None,
            preview: None,
            refresh_tick: 0,
            sound_imports: None,
        }
    }

    fn apply_dropdown(&mut self, target: SelectTarget, index: usize) {
        match target {
            SelectTarget::Method => {
                self.draft.Method =
                    CalculationMethod::ALL[index.min(CalculationMethod::ALL.len() - 1)];
            }
            SelectTarget::Asr => {
                self.draft.AsrSchool = AsrSchool::ALL[index.min(AsrSchool::ALL.len() - 1)];
            }
            SelectTarget::HighLatitude => {
                self.draft.HighLatitudeRule =
                    HighLatitudeRule::ALL[index.min(HighLatitudeRule::ALL.len() - 1)];
            }
        }
        self.status = None;
    }

    /// The location the user configured, using the same `LocationRequired` message as Settings
    /// when nothing has been chosen yet.
    fn resolved_location(&self) -> Result<LocationSelection, String> {
        if !self.location.has_location() {
            return Err("LocationRequired".to_string());
        }
        self.location.resolved()
    }

    /// Adopts a custom sound file picked through the native file dialog while setup is open.
    fn sync_imported_sound(&mut self, shared: &SharedUi) {
        let imports = shared.snapshot.sound_imports;
        match self.sound_imports {
            None => self.sound_imports = Some(imports),
            Some(seen) if seen != imports => {
                self.sound_imports = Some(imports);
                self.draft.SoundChoice = SoundChoice::Custom;
                self.draft.CustomSoundFile = shared.snapshot.settings.CustomSoundFile.clone();
            }
            _ => {}
        }
    }

    /// Recomputes the sample schedule when the draft inputs changed since the last paint.
    fn refresh_preview(&mut self, shared: &SharedUi) {
        let date = shared.snapshot.now.date();
        let Ok(location) = self.resolved_location() else {
            self.preview_key = None;
            self.preview = None;
            return;
        };
        // Any earlier "location required" error is resolved once the fields become valid.
        self.status = None;
        let key = PreviewKey {
            date,
            latitude: location.latitude,
            longitude: location.longitude,
            timezone: location.timezone.clone(),
            method: self.draft.Method,
            asr: self.draft.AsrSchool,
            high_latitude: self.draft.HighLatitudeRule,
            adjustments: self.draft.Adjustments.clone(),
            refresh: self.refresh_tick,
        };
        if self.preview_key.as_ref() == Some(&key) {
            return;
        }
        self.preview = preview_schedule(&self.draft, &location, date);
        self.preview_key = Some(key);
    }

    fn field_label(&self, p: &mut Painter, theme: &Theme, rect: Rect, text: &str, rtl: bool) {
        let style = TextStyle::new(12.5, theme.palette.text_secondary)
            .align(HAlign::Start)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(text, rect, &style);
    }

    /// Label + combo field + dropdown state, matching the Settings `combo_row` metrics.
    #[allow(clippy::too_many_arguments)]
    fn selector(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        column: &mut Column,
        id: Id,
        target: SelectTarget,
        label: &str,
        value: &str,
        options: Vec<String>,
        selected: usize,
        rtl: bool,
    ) {
        let label_rect = column.row(20.0);
        self.field_label(p, theme, label_rect, label, rtl);
        let field = column.row_gap(2.0, 34.0);
        let open = self.dropdown.as_ref().is_some_and(|d| d.target == target);
        ui::combo(p, theme, &mut self.interaction, id, field, value, open, rtl);
        if self.interaction.was_clicked(id) {
            if open {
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

    /// Visible, draggable scrollbar for the scrolling page, matching Settings.
    fn paint_scrollbar(&mut self, p: &mut Painter, theme: &Theme, viewport: Rect, rtl: bool) {
        let max_scroll = (self.content_height - viewport.height).max(0.0);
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
        let id = Id::new("onboarding-scrollbar");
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
}

impl Screen for OnboardingScreen {
    fn paint(&mut self, p: &mut Painter, shared: &SharedUi) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let rtl = shared.rtl();
        let theme = shared.snapshot.theme();
        let full = Rect::from_size(p.size());
        p.clear(theme.palette.window);
        ui::app_background(p, &theme, full);
        self.interaction.begin_frame();
        let chars = std::mem::take(&mut self.interaction.chars);
        let keys = std::mem::take(&mut self.interaction.keys);
        self.location.edit(&self.interaction, &chars, &keys);
        self.sync_imported_sound(shared);

        let footer_height = 56.0;
        let header_height = 92.0;
        let viewport = Rect::new(
            full.x + 24.0,
            full.y + header_height,
            full.width - 48.0,
            full.height - header_height - footer_height - 12.0,
        );
        self.viewport_height = viewport.height;
        // Dropdown lists are clipped to the scrolling viewport so they never cover the header or
        // the footer with the Finish button.
        self.dropdown_bounds = viewport;

        // Header with the accent bar.
        let accent_bar = Rect::new(full.x + 24.0, full.y + 20.0, 4.0, 54.0);
        p.fill_round_rect(accent_bar, 2.0, theme.gold);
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
        // Two columns like the rest of the app: setup inputs on the reading-start side,
        // options and the sample schedule on the other.
        let (left_area, right_area) = split_columns(area, 14.0, rtl);
        let mut column = Column::new(left_area, rtl);

        // -------- Language --------
        let language_card = column.row(112.0);
        ui::card(
            p,
            &theme,
            language_card,
            theme.palette.card,
            theme.palette.border,
        );
        let inner = language_card.inset(Insets::all(CARD_INSET));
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
            let selected = self.draft.Language == code;
            ui::button(
                p,
                &theme,
                &mut self.interaction,
                id,
                rect,
                label,
                if selected {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Secondary
                },
                rtl,
            );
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
        // The card is exactly as tall as the panel needs. It used to be a fixed 320 px, which the
        // panel overflows as soon as search results or the advanced fields are shown — spilling
        // over the Calculation card below (and leaving invisible result rows on top of it).
        let location_height = LOCATION_TITLE
            + CARD_INSET * 2.0
            + CARD_SLACK
            + self
                .location
                .required_height(&shared.snapshot, &self.interaction);
        let location_card = column.row_gap(14.0, location_height);
        ui::card(
            p,
            &theme,
            location_card,
            theme.palette.card,
            theme.palette.border,
        );
        let inner = location_card.inset(Insets::all(CARD_INSET));
        let mut c = Column::new(inner, rtl);
        let title = c.row(LOCATION_TITLE);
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
        let calculation_card = column.row_gap(14.0, CALCULATION_CARD);
        ui::card(
            p,
            &theme,
            calculation_card,
            theme.palette.card,
            theme.palette.border,
        );
        let inner = calculation_card.inset(Insets::all(CARD_INSET));
        let mut c = Column::new(inner, rtl);
        let title = c.row(24.0);
        ui::section_header(p, &theme, title, &shared.text("CalculationSection"), rtl);
        let methods: Vec<String> = CalculationMethod::ALL
            .iter()
            .map(|m| shared.text(&m.localization_key()))
            .collect();
        let method_index = self.draft.Method.index();
        let method_value = methods[method_index].clone();
        self.selector(
            p,
            &theme,
            &mut c,
            Id::new("calc_method"),
            SelectTarget::Method,
            &shared.text("MethodLabel"),
            &method_value,
            methods,
            method_index,
            rtl,
        );
        let schools = vec![shared.text("AsrStandard"), shared.text("AsrHanafi")];
        let asr_index = AsrSchool::ALL
            .iter()
            .position(|s| *s == self.draft.AsrSchool)
            .unwrap_or(0);
        let asr_value = schools[asr_index].clone();
        self.selector(
            p,
            &theme,
            &mut c,
            Id::new("calc_asr"),
            SelectTarget::Asr,
            &shared.text("AsrSchoolLabel"),
            &asr_value,
            schools,
            asr_index,
            rtl,
        );
        let rules: Vec<String> = HighLatitudeRule::ALL
            .iter()
            .map(|r| shared.text(&r.localization_key()))
            .collect();
        let rule_index = HighLatitudeRule::ALL
            .iter()
            .position(|r| *r == self.draft.HighLatitudeRule)
            .unwrap_or(0);
        let rule_value = rules[rule_index].clone();
        self.selector(
            p,
            &theme,
            &mut c,
            Id::new("calc_highlat"),
            SelectTarget::HighLatitude,
            &shared.text("HighLatitudeLabel"),
            &rule_value,
            rules,
            rule_index,
            rtl,
        );

        // -------- Preferences --------
        let mut column = Column::new(right_area, rtl);
        let hint_style = TextStyle::new(12.0, theme.palette.text_muted).rtl(rtl);
        let inner_width = (right_area.width - CARD_INSET * 2.0).max(1.0);
        let file_text = match &self.draft.CustomSoundFile {
            Some(name) => shared.format("CustomSoundFile", &[name]),
            None => shared.text("NoCustomSound"),
        };
        let note_text = shared.text("SoundOnboardingNote");
        let file_height = p
            .measure(&file_text, &hint_style, inner_width)
            .height
            .max(16.0);
        let note_height = p
            .measure(&note_text, &hint_style, inner_width)
            .height
            .max(16.0);
        let preferences_height = CARD_INSET * 2.0
            + 24.0
            + 28.0 * 2.0
            + 6.0
            + 18.0
            + 2.0
            + 28.0
            + 26.0 * 2.0
            + 6.0
            + file_height
            + 6.0
            + 30.0
            + 8.0
            + note_height;
        let preferences_card = column.row_gap(14.0, preferences_height);
        ui::card(
            p,
            &theme,
            preferences_card,
            theme.palette.card,
            theme.palette.border,
        );
        let inner = preferences_card.inset(Insets::all(CARD_INSET));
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

        let sound_label = c.row_gap(6.0, 18.0);
        self.field_label(p, &theme, sound_label, &shared.text("SoundLabel"), rtl);
        let sound_row = c.row_gap(2.0, 28.0);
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
        for (index, key) in ["Sound_BuiltInChime", "Sound_Custom"]
            .into_iter()
            .enumerate()
        {
            let row = c.row(26.0);
            let id = Id::index("sound_choice", index);
            let selected = (index == 1) == (self.draft.SoundChoice == SoundChoice::Custom);
            ui::radio(
                p,
                &theme,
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
            }
        }
        let file_row = c.row_gap(6.0, file_height);
        p.text(&file_text, file_row, &hint_style);
        let browse_row = c.row_gap(6.0, 30.0);
        let browse_width = 130.0;
        let browse_rect = Rect::new(
            if rtl {
                browse_row.right() - browse_width
            } else {
                browse_row.x
            },
            browse_row.y,
            browse_width,
            browse_row.height,
        );
        ui::button(
            p,
            &theme,
            &mut self.interaction,
            Id::new("sound_browse"),
            browse_rect,
            &shared.text("Browse"),
            ButtonKind::Secondary,
            rtl,
        );
        if self.interaction.was_clicked(Id::new("sound_browse")) {
            actions.push(UiAction::BrowseSound);
        }
        let note_row = c.row_gap(8.0, note_height);
        p.text(&note_text, note_row, &hint_style);

        // -------- Sample schedule --------
        let sample_card = column.row_gap(14.0, SAMPLE_CARD);
        ui::card(
            p,
            &theme,
            sample_card,
            theme.palette.card,
            theme.palette.border,
        );
        let inner = sample_card.inset(Insets::all(CARD_INSET));
        let mut c = Column::new(inner, rtl);
        let title_row = c.row(24.0);
        let refresh_width = 96.0;
        let refresh_rect = Rect::new(
            if rtl {
                title_row.x
            } else {
                title_row.right() - refresh_width
            },
            title_row.y,
            refresh_width,
            title_row.height,
        );
        let title_width = (title_row.width - refresh_width - 8.0).max(0.0);
        let title_rect = Rect::new(
            if rtl {
                title_row.x + refresh_width + 8.0
            } else {
                title_row.x
            },
            title_row.y,
            title_width,
            title_row.height,
        );
        ui::section_header(p, &theme, title_rect, &shared.text("SampleSchedule"), rtl);
        ui::button(
            p,
            &theme,
            &mut self.interaction,
            Id::new("sample_refresh"),
            refresh_rect,
            &shared.text("Refresh"),
            ButtonKind::Secondary,
            rtl,
        );
        if self.interaction.was_clicked(Id::new("sample_refresh")) {
            self.refresh_tick = self.refresh_tick.wrapping_add(1);
            self.preview_key = None;
        }
        self.refresh_preview(shared);
        if let Some(schedule) = &self.preview {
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
        } else {
            let row = c.row(24.0);
            let style = TextStyle::new(12.5, theme.palette.text_muted).rtl(rtl);
            p.text(&shared.text("SampleScheduleHint"), row, &style);
        }

        let left_height = 112.0 + 14.0 + location_height + 14.0 + CALCULATION_CARD;
        let right_height = preferences_height + 14.0 + SAMPLE_CARD;
        self.content_height = left_height.max(right_height);
        // A resized window changes how far the page can scroll.
        self.scroll = ui::scroll_offset(self.scroll, self.content_height, self.viewport_height);
        p.pop_clip();
        self.paint_scrollbar(p, &theme, viewport, rtl);

        // -------- Footer --------
        let footer = Rect::new(
            full.x + 24.0,
            full.bottom() - footer_height,
            full.width - 48.0,
            40.0,
        );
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
        if let Some(status) = &self.status {
            let text_width = (footer.width - finish_width - 16.0).max(0.0);
            let text_rect = Rect::new(
                if rtl {
                    footer.right() - text_width
                } else {
                    footer.x
                },
                footer.y,
                text_width,
                finish.height,
            );
            p.text(
                status,
                text_rect,
                &TextStyle::new(11.5, theme.danger)
                    .valign(VAlign::Center)
                    .rtl(rtl)
                    .wrap(false),
            );
        }
        if self.interaction.was_clicked(Id::new("finish")) {
            match self.resolved_location() {
                Ok(selection) => {
                    self.draft.Country = selection.country;
                    self.draft.City = selection.city;
                    self.draft.Latitude = Some(selection.latitude);
                    self.draft.Longitude = Some(selection.longitude);
                    self.draft.Timezone = selection.timezone;
                    self.status = None;
                    actions.push(UiAction::FinishOnboarding(Box::new(self.draft.clone())));
                }
                Err(key) => self.status = Some(shared.text(&key)),
            }
        }

        self.paint_dropdown(p, &theme, rtl);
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
                // Consume the delta so a burst of wheel events is never double-counted.
                let delta = self.interaction.take_wheel();
                if let Some(dropdown) = self.dropdown.as_mut() {
                    // While a list is open the wheel belongs to it, wherever the pointer is.
                    dropdown.list.scroll_wheel(delta);
                    return Vec::new();
                }
                self.scroll = ui::scroll_offset(
                    self.scroll - delta * 48.0,
                    self.content_height,
                    self.viewport_height,
                );
            }
            UiEvent::KeyDown { vk } if *vk == 0x1B => {
                if self.dropdown.is_some() {
                    self.dropdown = None;
                    return Vec::new();
                }
                return vec![UiAction::CancelOnboarding];
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dropdown;
    use crate::geometry::Rect;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
    }

    fn cairo_settings() -> AppSettings {
        AppSettings {
            Country: "Egypt".into(),
            City: "Cairo".into(),
            Latitude: Some(30.0444),
            Longitude: Some(31.2357),
            Timezone: "Africa/Cairo".into(),
            ..AppSettings::default()
        }
    }

    #[test]
    fn preview_schedule_uses_the_onboarding_draft() {
        let mut settings = cairo_settings();
        let location = LocationSelection {
            country: settings.Country.clone(),
            city: settings.City.clone(),
            latitude: settings.Latitude.unwrap(),
            longitude: settings.Longitude.unwrap(),
            timezone: settings.Timezone.clone(),
        };
        let today = date(2026, 6, 21);
        let mwl = preview_schedule(&settings, &location, today).expect("cairo schedule");

        // Every prayer is present and times follow the requested school/method.
        for prayer in PrayerName::ALL {
            assert!(mwl.get(prayer).is_some(), "missing {prayer:?}");
        }
        settings.AsrSchool = AsrSchool::Hanafi;
        let hanafi = preview_schedule(&settings, &location, today).expect("hanafi schedule");
        assert_ne!(mwl.get(PrayerName::Asr), hanafi.get(PrayerName::Asr));
        assert_eq!(mwl.get(PrayerName::Fajr), hanafi.get(PrayerName::Fajr));

        settings.Method = CalculationMethod::UmmAlQura;
        let umm = preview_schedule(&settings, &location, today).expect("umm schedule");
        assert_ne!(hanafi.get(PrayerName::Fajr), umm.get(PrayerName::Fajr));

        // Adjustments apply like the main schedule and leave Sunrise untouched.
        let base_sunrise = umm.get(PrayerName::Sunrise);
        settings.Adjustments.set(PrayerName::Fajr, 5);
        let adjusted = preview_schedule(&settings, &location, today).expect("adjusted schedule");
        assert_eq!(
            adjusted.get(PrayerName::Fajr),
            umm.get(PrayerName::Fajr).map(|t| t + Duration::minutes(5))
        );
        assert_eq!(adjusted.get(PrayerName::Sunrise), base_sunrise);

        // An invalid timezone cannot produce a preview.
        let mut broken = location.clone();
        broken.timezone = "Not/AZone".into();
        assert!(preview_schedule(&settings, &broken, today).is_none());
    }

    #[test]
    fn finish_requires_a_location_like_settings() {
        let empty = OnboardingScreen::new(AppSettings::default());
        assert_eq!(empty.resolved_location().unwrap_err(), "LocationRequired");

        let configured = OnboardingScreen::new(cairo_settings());
        let resolved = configured.resolved_location().expect("saved location");
        assert_eq!(resolved.city, "Cairo");
        assert_eq!(resolved.timezone, "Africa/Cairo");
    }

    #[test]
    fn dropdown_selection_updates_the_draft() {
        let mut screen = OnboardingScreen::new(AppSettings::default());
        screen.apply_dropdown(SelectTarget::Method, 4);
        assert_eq!(screen.draft.Method, CalculationMethod::ALL[4]);
        screen.apply_dropdown(SelectTarget::Asr, 1);
        assert_eq!(screen.draft.AsrSchool, AsrSchool::Hanafi);
        screen.apply_dropdown(SelectTarget::HighLatitude, 2);
        assert_eq!(screen.draft.HighLatitudeRule, HighLatitudeRule::ALL[2]);
    }

    #[test]
    fn long_method_dropdown_stays_inside_the_viewport_and_wheel_scrolls_it() {
        let shared = SharedUi::new(crate::shared::Snapshot::default());
        let mut screen = OnboardingScreen::new(AppSettings::default());
        screen.viewport_height = 400.0;
        screen.content_height = 1000.0;
        let bounds = Rect::new(24.0, 92.0, 652.0, 400.0);
        let field = Rect::new(40.0, 360.0, 400.0, 34.0);
        let options: Vec<String> = (0..CalculationMethod::ALL.len())
            .map(|index| format!("Method {index}"))
            .collect();
        screen.dropdown = Some(Dropdown {
            target: SelectTarget::Method,
            list: DropdownList::new(field, options, 17),
        });
        let list = &mut screen.dropdown.as_mut().unwrap().list;
        list.layout(bounds);
        // Long list is capped to the viewport and never reaches the footer/header.
        assert!(list.surface.y >= bounds.y);
        assert!(list.surface.bottom() <= bounds.bottom());
        assert!(list.surface.height < list.content_height());
        // The selected option is revealed when the list opens.
        let top = 17.0 * dropdown::ITEM_HEIGHT;
        assert!(top >= list.scroll);
        assert!(top + dropdown::ITEM_HEIGHT <= list.scroll + list.inner_height() + 0.01);
        let max = list.max_scroll();

        // Wheel over the list scrolls it instead of the page.
        screen.event(
            &UiEvent::Wheel {
                x: 100.0,
                y: 200.0,
                delta: -1.0,
            },
            &shared,
        );
        let list = &screen.dropdown.as_ref().unwrap().list;
        assert_eq!(list.scroll, max);
        assert_eq!(screen.scroll, 0.0);

        // Wheel anywhere while open still scrolls the list and keeps it open.
        screen.event(
            &UiEvent::Wheel {
                x: 600.0,
                y: 150.0,
                delta: 1.0,
            },
            &shared,
        );
        assert!(screen.dropdown.is_some());
        assert_eq!(screen.scroll, 0.0);

        // Escape closes the list first; a second Escape cancels onboarding.
        assert!(
            screen
                .event(&UiEvent::KeyDown { vk: 0x1B }, &shared)
                .is_empty()
        );
        assert!(screen.dropdown.is_none());
        assert_eq!(
            screen.event(&UiEvent::KeyDown { vk: 0x1B }, &shared),
            vec![UiAction::CancelOnboarding]
        );
    }

    #[test]
    fn click_outside_dismisses_the_dropdown_but_click_inside_keeps_it() {
        let shared = SharedUi::new(crate::shared::Snapshot::default());
        let mut screen = OnboardingScreen::new(AppSettings::default());
        let open = |screen: &mut OnboardingScreen| {
            screen.dropdown = Some(Dropdown {
                target: SelectTarget::Method,
                list: DropdownList {
                    field: Rect::new(10.0, 10.0, 200.0, 34.0),
                    surface: Rect::new(10.0, 44.0, 200.0, 124.0),
                    options: vec!["A".into(), "B".into()],
                    selected: 0,
                    scroll: 0.0,
                    reveal_selected: false,
                },
            });
        };

        open(&mut screen);
        screen.event(&UiEvent::LeftDown { x: 20.0, y: 20.0 }, &shared);
        assert!(screen.dropdown.is_some());
        screen.event(&UiEvent::LeftDown { x: 20.0, y: 60.0 }, &shared);
        assert!(screen.dropdown.is_some());
        screen.event(&UiEvent::LeftDown { x: 400.0, y: 400.0 }, &shared);
        assert!(screen.dropdown.is_none());
    }

    #[test]
    fn imported_custom_sound_is_adopted_into_the_draft() {
        let mut screen = OnboardingScreen::new(AppSettings::default());
        let mut snapshot = crate::shared::Snapshot::default();
        let mut shared = SharedUi::new(snapshot.clone());
        screen.sync_imported_sound(&shared);
        assert_eq!(screen.draft.SoundChoice, SoundChoice::BuiltInChime);

        snapshot.settings.CustomSoundFile = Some("adhan.mp3".into());
        snapshot.settings.SoundChoice = SoundChoice::Custom;
        snapshot.sound_imports = 1;
        shared.update(snapshot);
        screen.sync_imported_sound(&shared);
        assert_eq!(screen.draft.SoundChoice, SoundChoice::Custom);
        assert_eq!(screen.draft.CustomSoundFile.as_deref(), Some("adhan.mp3"));
    }
}
