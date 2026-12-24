//! Location panel (shared by the Location dialog and Onboarding) and the Location dialog.
//! Ported from `LocationPanel.xaml` / `LocationWindow.xaml`.

use prayer_engine::LocationSelection;
use settings::AppSettings;

use crate::geometry::{Column, HAlign, Insets, Rect, VAlign};
use crate::painter::{Painter, TextStyle};
use crate::shared::{SharedUi, Snapshot, UiAction, WindowKind};
use crate::theme::Theme;
use crate::ui::{self, ButtonKind, Id, Interaction};
use crate::window::{CloseBehavior, Screen, UiEvent};

/// Row metrics of the panel. `required_height` and `paint` both use these, so the height the
/// caller reserves is exactly the height the panel draws.
const HINT_ROW: f32 = 18.0;
const FIELDS_ROW: f32 = 56.0;
const FIND_ROW: f32 = 32.0;
const STATUS_ROW: f32 = 34.0;
const RESULT_ROW: f32 = 26.0;
const MAX_RESULTS: usize = 5;
const SELECTED_ROW: f32 = 20.0;
const ADVANCED_ROW: f32 = 26.0;
const ADVANCED_FIELD_LABEL: f32 = 18.0;
const ADVANCED_FIELD_BOX: f32 = 32.0;
const ERROR_ROW: f32 = 32.0;

#[derive(Clone, Default)]
struct Field {
    text: String,
}

impl Field {
    fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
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

/// Editable location fields with city search and manual coordinates.
pub struct LocationDraft {
    country: Field,
    city: Field,
    latitude: Field,
    longitude: Field,
    timezone: Field,
    advanced: bool,
    selected: Option<LocationSelection>,
    error: Option<String>,
}

impl LocationDraft {
    pub fn from_settings(settings: &AppSettings) -> Self {
        Self {
            country: Field::new(settings.Country.clone()),
            city: Field::new(settings.City.clone()),
            latitude: Field::new(settings.Latitude.map(format_coordinate).unwrap_or_default()),
            longitude: Field::new(
                settings
                    .Longitude
                    .map(format_coordinate)
                    .unwrap_or_default(),
            ),
            timezone: Field::new(settings.Timezone.clone()),
            advanced: false,
            selected: None,
            error: None,
        }
    }

    /// Applies typed characters to the focused field.
    pub fn edit(&mut self, interaction: &Interaction, chars: &[char], keys: &[u32]) {
        let typing = !chars.is_empty() || !keys.is_empty();
        self.country.edit(
            interaction.focus == Some(Id::new("loc_country")),
            chars,
            keys,
        );
        self.city
            .edit(interaction.focus == Some(Id::new("loc_city")), chars, keys);
        self.latitude
            .edit(interaction.focus == Some(Id::new("loc_lat")), chars, keys);
        self.longitude
            .edit(interaction.focus == Some(Id::new("loc_lon")), chars, keys);
        self.timezone
            .edit(interaction.focus == Some(Id::new("loc_tz")), chars, keys);
        // A picked search result wins over the manual fields (see `resolved`), so editing the
        // text has to drop it: otherwise the location the user just corrected keeps being
        // ignored in favour of the old selection.
        if typing && self.selected.is_some() {
            self.selected = None;
            self.error = None;
        }
    }

    /// Height the panel needs for the state it will be in *after* this frame's clicks, so the
    /// caller can size its card instead of guessing: with search results, a picked result or the
    /// advanced coordinate fields open the panel is much taller than the empty form.
    ///
    /// The clicks are taken into account here because the panel applies them while painting,
    /// after the card has already been laid out; without this the card would be one frame behind
    /// and the panel would spill over the section below it until the next repaint.
    pub fn required_height(&self, snapshot: &Snapshot, interaction: &Interaction) -> f32 {
        let advanced = self.advanced != interaction.was_clicked(Id::new("advanced"));
        let picked = (0..result_rows(snapshot))
            .any(|index| interaction.was_clicked(Id::index("location-result", index)));
        let selected = self.selected.is_some() || picked;

        let mut height = HINT_ROW + 4.0 + FIELDS_ROW + 6.0 + FIND_ROW;
        if snapshot.location_searching {
            height += 4.0 + SELECTED_ROW;
        } else if snapshot.location_error.is_some() {
            height += 4.0 + STATUS_ROW;
        } else if !snapshot.location_results.is_empty() {
            height += 4.0 + result_rows(snapshot) as f32 * RESULT_ROW;
        }
        if selected {
            height += 6.0 + SELECTED_ROW;
        }
        height += 8.0 + ADVANCED_ROW;
        if advanced {
            height += 3.0 * (ADVANCED_FIELD_LABEL + ADVANCED_FIELD_BOX);
        }
        if self.error.is_some() {
            height += 6.0 + ERROR_ROW;
        }
        height
    }

    /// True when a search result is chosen or manual coordinates have been entered. Used to tell
    /// "no location yet" (`LocationRequired`) apart from a malformed coordinate/timezone entry.
    pub fn has_location(&self) -> bool {
        self.selected.is_some()
            || (!self.latitude.text.trim().is_empty() && !self.longitude.text.trim().is_empty())
    }

    /// A chosen search result takes precedence over the manual fields.
    pub fn resolved(&self) -> Result<LocationSelection, String> {
        if let Some(selected) = &self.selected {
            return Ok(selected.clone());
        }
        let manual = app_core::location::validate_manual(
            &self.latitude.text,
            &self.longitude.text,
            &self.timezone.text,
        )?;
        Ok(LocationSelection {
            country: self.country.text.trim().to_string(),
            city: self.city.text.trim().to_string(),
            latitude: manual.latitude,
            longitude: manual.longitude,
            timezone: self.timezone.text.trim().to_string(),
        })
    }

    /// Draws the panel and returns requested actions.
    pub fn paint(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        interaction: &mut Interaction,
        area: Rect,
        rtl: bool,
    ) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let snapshot = &shared.snapshot;
        let mut column = Column::new(area, rtl);
        let label_style = TextStyle::new(12.5, theme.palette.text_secondary)
            .align(HAlign::Start)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);

        let hint = column.row(HINT_ROW);
        p.text(&shared.text("CitySearchHint"), hint, &label_style);

        let row = column.row_gap(4.0, FIELDS_ROW);
        let half = ((row.width - 12.0) / 2.0).max(60.0);
        for (index, (id, key)) in [
            (Id::new("loc_country"), "CountryLabel"),
            (Id::new("loc_city"), "CityLabel"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = if rtl {
                row.right() - half - index as f32 * (half + 12.0)
            } else {
                row.x + index as f32 * (half + 12.0)
            };
            let label_rect = Rect::new(x, row.y, half, 18.0);
            p.text(&shared.text(key), label_rect, &label_style);
            let field_rect = Rect::new(x, row.y + 20.0, half, 34.0);
            let field = if index == 0 {
                &mut self.country
            } else {
                &mut self.city
            };
            ui::text_field(
                p,
                theme,
                interaction,
                id,
                field_rect,
                &field.text,
                "",
                interaction.focus == Some(id),
                rtl,
            );
        }

        let find_row = column.row_gap(6.0, FIND_ROW);
        let find_width = 130.0;
        let find_rect = Rect::new(
            if rtl {
                find_row.right() - find_width
            } else {
                find_row.x
            },
            find_row.y,
            find_width,
            find_row.height,
        );
        ui::button(
            p,
            theme,
            interaction,
            Id::new("find_city"),
            find_rect,
            &shared.text("FindCity"),
            ButtonKind::Secondary,
            rtl,
        );
        if interaction.was_clicked(Id::new("find_city")) {
            actions.push(UiAction::SearchCity {
                country: self.country.text.clone(),
                city: self.city.text.clone(),
            });
        }

        if snapshot.location_searching {
            let row = column.row_gap(4.0, SELECTED_ROW);
            let style = TextStyle::new(12.5, theme.palette.text_muted).rtl(rtl);
            p.text(&shared.text("SearchingCity"), row, &style);
        } else if let Some(error) = &snapshot.location_error {
            let row = column.row_gap(4.0, STATUS_ROW);
            let style = TextStyle::new(12.5, theme.danger).rtl(rtl);
            p.text(&shared.text(error), row, &style);
        } else if !snapshot.location_results.is_empty() {
            // Only rows that fit in the panel are drawn *and registered*: a row drawn past the
            // bottom of the panel is invisible but still clickable, and it used to swallow clicks
            // meant for the cards below.
            let available = (area.bottom() - column.cursor() - 4.0).max(0.0);
            let rows = result_rows(snapshot).min((available / RESULT_ROW).floor() as usize);
            if rows > 0 {
                let list = column.row_gap(4.0, rows as f32 * RESULT_ROW);
                p.fill_round_rect(list, theme.radius_small, theme.palette.field);
                p.stroke_round_rect(list, theme.radius_small, theme.palette.border, 1.0);
                for (index, result) in snapshot.location_results.iter().take(rows).enumerate() {
                    let item = Rect::new(
                        list.x + 1.0,
                        list.y + 1.0 + index as f32 * RESULT_ROW,
                        list.width - 2.0,
                        RESULT_ROW - 1.0,
                    );
                    let id = Id::index("location-result", index);
                    interaction.register(id, item);
                    let selected = self.selected.as_ref().is_some_and(|s| {
                        s.latitude == result.latitude && s.longitude == result.longitude
                    });
                    if selected || interaction.hovered(id) {
                        p.fill_round_rect(
                            item,
                            theme.radius_small,
                            if selected {
                                theme.selected_fill
                            } else {
                                theme.palette.secondary_hover
                            },
                        );
                    }
                    let text = format!(
                        "{} — {}",
                        [result.city.as_str(), result.country.as_str()]
                            .into_iter()
                            .filter(|part| !part.trim().is_empty())
                            .collect::<Vec<_>>()
                            .join(", "),
                        result.timezone
                    );
                    let style = TextStyle::new(12.5, theme.palette.text_primary)
                        .rtl(rtl)
                        .wrap(false);
                    p.text(
                        &text,
                        Rect::new(item.x + 8.0, item.y, item.width - 16.0, item.height),
                        &style,
                    );
                    if interaction.was_clicked(id) {
                        self.selected = Some(result.clone());
                        self.city.text = result.city.clone();
                        self.country.text = result.country.clone();
                        self.latitude.text = format_coordinate(result.latitude);
                        self.longitude.text = format_coordinate(result.longitude);
                        self.timezone.text = result.timezone.clone();
                        self.error = None;
                    }
                }
            }
        }

        if let Some(selected) = &self.selected {
            let row = column.row_gap(6.0, SELECTED_ROW);
            let style = TextStyle::new(12.5, theme.gold).rtl(rtl).wrap(false);
            let text = shared.format(
                "SelectedLocation",
                &[&format!(
                    "{} — {}",
                    [selected.city.as_str(), selected.country.as_str()]
                        .into_iter()
                        .filter(|part| !part.trim().is_empty())
                        .collect::<Vec<_>>()
                        .join(", "),
                    ui::isolate_ltr(&selected.timezone)
                )],
            );
            p.text(&text, row, &style);
        }

        let advanced_row = column.row_gap(8.0, ADVANCED_ROW);
        ui::checkbox(
            p,
            theme,
            interaction,
            Id::new("advanced"),
            advanced_row,
            self.advanced,
            &shared.text("AdvancedLocation"),
            rtl,
        );
        if interaction.was_clicked(Id::new("advanced")) {
            self.advanced = !self.advanced;
        }

        if self.advanced {
            for (index, (id, key)) in [
                (Id::new("loc_lat"), "LatitudeLabel"),
                (Id::new("loc_lon"), "LongitudeLabel"),
                (Id::new("loc_tz"), "TimezoneLabel"),
            ]
            .into_iter()
            .enumerate()
            {
                let label = column.row(ADVANCED_FIELD_LABEL);
                p.text(&shared.text(key), label, &label_style);
                let field_rect = column.row(ADVANCED_FIELD_BOX);
                let field = match index {
                    0 => &mut self.latitude,
                    1 => &mut self.longitude,
                    _ => &mut self.timezone,
                };
                ui::text_field(
                    p,
                    theme,
                    interaction,
                    id,
                    field_rect,
                    &field.text,
                    "",
                    interaction.focus == Some(id),
                    rtl,
                );
            }
        }

        if let Some(error) = &self.error {
            let row = column.row_gap(6.0, ERROR_ROW);
            let style = TextStyle::new(12.5, theme.danger).rtl(rtl);
            p.text(&shared.text(error), row, &style);
        }
        actions
    }
}

/// Search results the panel shows: at most [`MAX_RESULTS`].
fn result_rows(snapshot: &Snapshot) -> usize {
    snapshot.location_results.len().min(MAX_RESULTS)
}

fn format_coordinate(value: f64) -> String {
    let text = format!("{value:.5}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Modal location editor opened from Settings.
pub struct LocationScreen {
    interaction: Interaction,
    draft: LocationDraft,
}

impl LocationScreen {
    pub fn new(settings: AppSettings) -> Self {
        Self {
            interaction: Interaction::default(),
            draft: LocationDraft::from_settings(&settings),
        }
    }
}

impl Screen for LocationScreen {
    fn paint(&mut self, p: &mut Painter, shared: &SharedUi) -> Vec<UiAction> {
        let theme = shared.snapshot.theme();
        let rtl = shared.rtl();
        let full = Rect::from_size(p.size());
        p.clear(theme.palette.window);
        ui::app_background(p, &theme, full);
        self.interaction.begin_frame();
        let chars = std::mem::take(&mut self.interaction.chars);
        let keys = std::mem::take(&mut self.interaction.keys);
        self.draft.edit(&self.interaction, &chars, &keys);

        let outer = full.inset(Insets::all(16.0));
        ui::card(p, &theme, outer, theme.palette.card, theme.palette.border);
        let inner = outer.inset(Insets::all(18.0));
        let footer_height = 40.0;
        let panel_area = Rect::new(
            inner.x,
            inner.y,
            inner.width,
            (inner.height - footer_height - 12.0).max(0.0),
        );
        let mut actions =
            self.draft
                .paint(p, &theme, shared, &mut self.interaction, panel_area, rtl);

        let footer = Rect::new(
            inner.x,
            inner.bottom() - footer_height,
            inner.width,
            footer_height,
        );
        let ok_width = 100.0;
        let cancel_width = 100.0;
        let ok_rect = Rect::new(
            if rtl {
                footer.x
            } else {
                footer.right() - ok_width
            },
            footer.y,
            ok_width,
            footer.height,
        );
        let cancel_rect = Rect::new(
            if rtl {
                ok_rect.right() + 8.0
            } else {
                ok_rect.x - cancel_width - 8.0
            },
            footer.y,
            cancel_width,
            footer.height,
        );
        ui::button(
            p,
            &theme,
            &mut self.interaction,
            Id::new("location_ok"),
            ok_rect,
            &shared.text("Ok"),
            ButtonKind::Primary,
            rtl,
        );
        ui::button(
            p,
            &theme,
            &mut self.interaction,
            Id::new("location_cancel"),
            cancel_rect,
            &shared.text("Cancel"),
            ButtonKind::Secondary,
            rtl,
        );

        if self.interaction.was_clicked(Id::new("location_cancel")) {
            actions.push(UiAction::Close(WindowKind::Location));
        }
        if self.interaction.was_clicked(Id::new("location_ok")) {
            match self.draft.resolved() {
                Ok(selection) => actions.push(UiAction::LocationChosen(selection)),
                Err(key) => self.draft.error = Some(key),
            }
        }
        actions
    }

    fn event(&mut self, event: &UiEvent, _shared: &SharedUi) -> Vec<UiAction> {
        self.interaction.on_event(event);
        match event {
            UiEvent::KeyDown { vk } if *vk == 0x1B => vec![UiAction::Close(WindowKind::Location)],
            UiEvent::Message { msg, .. } if *msg == 0x0010 => {
                vec![UiAction::Close(WindowKind::Location)]
            }
            _ => Vec::new(),
        }
    }

    fn close_behavior(&self) -> CloseBehavior {
        CloseBehavior::Destroy
    }
}
