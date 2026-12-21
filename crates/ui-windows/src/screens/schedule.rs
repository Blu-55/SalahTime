//! Schedule window: next prayer hero on one side, today's prayer rows on the other, source and
//! action footer. Ported from `ScheduleWindow.xaml` / `ScheduleWindow.xaml.cs`.

use crate::geometry::{Column, HAlign, Insets, Rect, VAlign};
use crate::icons::Glyph;
use crate::painter::{Painter, TextStyle};
use crate::shared::{SharedUi, UiAction, WindowKind};
use crate::theme::Theme;
use crate::ui::{self, ButtonKind, Id, Interaction};
use crate::window::{Screen, UiEvent};

pub struct ScheduleScreen {
    interaction: Interaction,
}

impl Default for ScheduleScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl ScheduleScreen {
    pub fn new() -> Self {
        Self {
            interaction: Interaction::default(),
        }
    }
}

/// Text shown in the footer's source/updated lines.
pub fn source_lines(shared: &SharedUi) -> (String, String, Option<String>) {
    let snapshot = &shared.snapshot;
    let source = match snapshot.source_key() {
        Some(key) => {
            let text = shared.text(key);
            if snapshot.from_cache {
                shared.format("SourceFromCache", &[&text])
            } else {
                text
            }
        }
        None => shared.text("NoSchedule"),
    };
    let source = shared.format("SourceLabel", &[&source]);
    let updated = match snapshot.retrieved_utc {
        Some(utc) => {
            let local = utc.with_timezone(&chrono::Local);
            shared.format("UpdatedAt", &[&local.format("%Y-%m-%d %H:%M").to_string()])
        }
        None => shared.format("UpdatedAt", &[&shared.text("Never")]),
    };
    let error = snapshot.error_key.as_ref().map(|key| shared.text(key));
    (source, updated, error)
}

impl Screen for ScheduleScreen {
    fn paint(&mut self, p: &mut Painter, shared: &SharedUi) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let theme = shared.snapshot.theme();
        let rtl = shared.rtl();
        let size = p.size();
        let full = Rect::from_size(size);
        p.clear(theme.palette.window);
        self.interaction.begin_frame();

        let content = full.inset(Insets::all(16.0));
        let footer_height = 38.0;
        let gap = 14.0;
        let main_height = (content.height - footer_height - gap).max(0.0);
        let left_width = 270.0f32.min((content.width * 0.45).max(0.0));
        let column_gap = 14.0;
        let right_width = (content.width - left_width - column_gap).max(0.0);
        let left_rect = if rtl {
            Rect::new(
                content.right() - left_width,
                content.y,
                left_width,
                main_height,
            )
        } else {
            Rect::new(content.x, content.y, left_width, main_height)
        };
        let right_rect = if rtl {
            Rect::new(content.x, content.y, right_width, main_height)
        } else {
            Rect::new(
                content.x + left_width + column_gap,
                content.y,
                right_width,
                main_height,
            )
        };

        self.paint_hero(p, &theme, shared, left_rect, rtl);
        self.paint_rows(p, &theme, shared, right_rect, rtl);

        let footer = Rect::new(
            content.x,
            content.y + main_height + gap,
            content.width,
            footer_height,
        );
        actions.extend(self.paint_footer(p, &theme, shared, footer, rtl));
        actions
    }

    fn event(&mut self, event: &UiEvent, _shared: &SharedUi) -> Vec<UiAction> {
        self.interaction.on_event(event);
        let mut actions = Vec::new();
        if let UiEvent::KeyDown { vk } = event {
            match *vk {
                0x1B => actions.push(UiAction::Close(WindowKind::Schedule)),
                0x74 => actions.push(UiAction::Refresh),
                _ => {}
            }
        }
        actions
    }

    fn close_behavior(&self) -> crate::window::CloseBehavior {
        crate::window::CloseBehavior::Hide
    }

    fn timer_ms(&self) -> Option<u32> {
        Some(1000)
    }
}

impl ScheduleScreen {
    fn paint_hero(&self, p: &mut Painter, theme: &Theme, shared: &SharedUi, rect: Rect, rtl: bool) {
        let snapshot = &shared.snapshot;
        ui::card(p, theme, rect, theme.palette.card, theme.gold);
        let pattern = rect.inset(Insets::all(2.0));
        ui::pattern_background(p, theme, pattern, 56.0, 0.10);

        let next = snapshot.next_prayer();
        let mut column = Column::new(rect.inset(Insets::symmetric(18.0, 12.0)), rtl);
        let header = column.row(20.0);
        let header_style = TextStyle::new(11.0, theme.gold)
            .weight(600)
            .align(HAlign::Center)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(&shared.text("NextPrayerHeader"), header, &header_style);

        // The star with the next prayer's glyph, vertically anchored in the free space.
        let star_size = 132.0f32.min(column.remaining().height * 0.55);
        let star = column.row_gap(4.0, star_size);
        let star_rect = ui::place_square(star, star_size, HAlign::Center);
        ui::prayer_star(
            p,
            theme,
            star_rect,
            next.map(|(prayer, _)| Glyph::for_prayer(prayer.as_str())),
        );

        let name = column.row_gap(8.0, 30.0);
        let name_text = next
            .map(|(prayer, _)| shared.prayer_name(prayer))
            .unwrap_or_default();
        let name_style = TextStyle::new(22.0, theme.palette.text_primary)
            .weight(600)
            .align(HAlign::Center)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(&name_text, name, &name_style);

        let value = column.row(46.0);
        let (value_text, hint_text) = match next {
            Some((_, time)) => {
                if snapshot.settings.NextPrayerDisplay
                    == prayer_engine::NextPrayerDisplay::Countdown
                {
                    (snapshot.compact_countdown(time), shared.text("Remaining"))
                } else {
                    (
                        snapshot.prayer_time(time),
                        format!(
                            "{} {}",
                            snapshot.compact_countdown(time),
                            shared.text("Remaining")
                        ),
                    )
                }
            }
            None => ("--".to_string(), shared.text("NoSchedule")),
        };
        let value_style = TextStyle::new(34.0, theme.gold)
            .weight(700)
            .align(HAlign::Center)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(&value_text, value, &value_style);

        let hint = column.row(20.0);
        let hint_style = TextStyle::new(12.0, theme.palette.text_muted)
            .align(HAlign::Center)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(&hint_text, hint, &hint_style);

        let divider = column.row_gap(14.0, 12.0);
        ui::diamond_divider(p, theme, divider);
    }

    fn paint_rows(&self, p: &mut Painter, theme: &Theme, shared: &SharedUi, rect: Rect, rtl: bool) {
        let snapshot = &shared.snapshot;
        ui::card(p, theme, rect, theme.palette.card, theme.palette.border);
        let inner = rect.inset(Insets::xy(10.0, 10.0, 10.0, 4.0));
        let sunrise_height = 24.0;
        let rows_area = Rect::new(
            inner.x,
            inner.y,
            inner.width,
            (inner.height - sunrise_height).max(0.0),
        );

        let row_height = 46.0;
        let count = prayer_engine::PrayerName::OBLIGATORY.len() as f32;
        let total = row_height * count + 4.0 * count;
        let mut y = rows_area.y + ((rows_area.height - total) / 2.0).max(0.0);
        let next = snapshot.next_prayer();

        for prayer in prayer_engine::PrayerName::OBLIGATORY {
            let Some(time) = snapshot.today.as_ref().and_then(|s| s.get(prayer)) else {
                continue;
            };
            let is_next = next.is_some_and(|(name, _)| name == prayer);
            let cell = Rect::new(rows_area.x, y, rows_area.width, row_height);
            let content = cell.inset(Insets::xy(16.0, 10.0, 16.0, 10.0));
            if is_next {
                p.fill_round_rect(cell, theme.radius_control, theme.accent.deep);
                p.stroke_round_rect(cell, theme.radius_control, theme.gold, 1.0);
            }
            let glyph = Glyph::for_prayer(prayer.as_str());
            let icon_size = 26.0;
            let icon_x = if rtl {
                content.right() - icon_size
            } else {
                content.x
            };
            ui::draw_glyph(
                p,
                glyph,
                (icon_x + icon_size / 2.0, content.y + content.height / 2.0),
                icon_size,
            );
            // [icon 26][14][name …][70 time] in LTR, mirrored in RTL; the name is aligned to
            // its reading start edge, so it always sits next to the icon.
            let name_rect = Rect::new(
                if rtl {
                    content.x + 70.0
                } else {
                    icon_x + icon_size + 14.0
                },
                content.y,
                (content.width - icon_size - 14.0 - 70.0).max(0.0),
                content.height,
            );
            let name_style = TextStyle::new(16.0, theme.palette.text_primary)
                .weight(if is_next { 700 } else { 400 })
                .align(HAlign::Start)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false);
            p.text(&shared.prayer_name(prayer), name_rect, &name_style);

            let time_rect = Rect::new(
                if rtl {
                    content.x
                } else {
                    content.right() - 70.0
                },
                content.y,
                70.0,
                content.height,
            );
            let time_style = TextStyle::new(
                16.0,
                if is_next {
                    theme.bright_gold
                } else {
                    theme.palette.text_primary
                },
            )
            .weight(if is_next { 700 } else { 600 })
            .align(HAlign::End)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
            p.text(&snapshot.prayer_time(time), time_rect, &time_style);

            y += row_height + 4.0;
        }

        let sunrise_rect = Rect::new(
            inner.x + 12.0,
            rows_area.bottom(),
            inner.width - 24.0,
            sunrise_height,
        );
        if let Some(sunrise) = snapshot
            .today
            .as_ref()
            .and_then(|s| s.get(prayer_engine::PrayerName::Sunrise))
        {
            let style = TextStyle::new(12.0, theme.palette.text_muted)
                .align(HAlign::Center)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false);
            let text = shared.format("SunriseLine", &[&snapshot.prayer_time(sunrise)]);
            p.text(&text, sunrise_rect, &style);
        }
    }

    fn paint_footer(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        rect: Rect,
        rtl: bool,
    ) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let (source, updated, error) = source_lines(shared);
        let buttons_height = 34.0;
        let button_y = rect.y + (rect.height - buttons_height) / 2.0;

        // Buttons, measured from their labels.
        let refresh_label = shared.text("RefreshPrayerTimes");
        let settings_label = shared.text("SettingsButton");
        let close_label = shared.text("Close");
        let refresh_width = ui::measure_line(p, &refresh_label, 13.0, 400).width + 32.0;
        let settings_width =
            (ui::measure_line(p, &settings_label, 13.0, 400).width + 52.0).max(110.0);
        let close_width = (ui::measure_line(p, &close_label, 13.0, 400).width + 52.0).max(100.0);
        let total = refresh_width + settings_width + close_width + 16.0;
        let mut x = if rtl { rect.x } else { rect.right() - total };
        let mut buttons = vec![
            (
                Id::new("refresh"),
                refresh_width,
                refresh_label,
                ButtonKind::Secondary,
            ),
            (
                Id::new("settings"),
                settings_width,
                settings_label,
                ButtonKind::Secondary,
            ),
            (
                Id::new("close"),
                close_width,
                close_label,
                ButtonKind::Secondary,
            ),
        ];
        // WPF mirrors a horizontal StackPanel in RTL: the first button sits on the right.
        if rtl {
            buttons.reverse();
        }
        for (id, width, label, kind) in buttons {
            let button_rect = Rect::new(x, button_y, width, buttons_height);
            ui::button(
                p,
                theme,
                &mut self.interaction,
                id,
                button_rect,
                &label,
                kind,
                rtl,
            );
            if self.interaction.was_clicked(id) {
                actions.push(match id.name {
                    "refresh" => UiAction::Refresh,
                    "settings" => UiAction::OpenSettings,
                    _ => UiAction::Close(WindowKind::Schedule),
                });
            }
            x += width + 8.0;
        }

        let text_width = (rect.width - total - 12.0).max(0.0);
        let text_x = if rtl {
            rect.right() - text_width
        } else {
            rect.x
        };
        let mut column = Column::new(Rect::new(text_x, rect.y, text_width, rect.height), rtl);
        let source_rect = column.row(16.0);
        let hint = TextStyle::new(12.0, theme.palette.text_muted)
            .align(HAlign::Start)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        p.text(&source, source_rect, &hint);
        let updated_rect = column.row(16.0);
        p.text(&updated, updated_rect, &hint);
        if let Some(error) = error {
            let error_rect = Rect::new(text_x, updated_rect.bottom(), text_width, 32.0);
            let style = TextStyle::new(12.0, theme.danger)
                .align(HAlign::Start)
                .rtl(rtl)
                .wrap(true);
            p.text(&error, error_rect, &style);
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::Snapshot;

    fn shared() -> SharedUi {
        SharedUi::new(Snapshot::default())
    }

    #[test]
    fn footer_without_schedule_shows_unavailable_and_never() {
        let shared = shared();
        let (source, updated, error) = source_lines(&shared);
        assert!(source.contains("Source:"));
        assert!(source.contains("Prayer times are not available."));
        assert!(updated.contains("Never"));
        assert!(error.is_none());
    }

    #[test]
    fn footer_reports_error_key() {
        let mut shared = shared();
        shared.snapshot.error_key = Some("ErrMissingCoordinates".into());
        let (_, _, error) = source_lines(&shared);
        assert_eq!(
            error.as_deref(),
            Some("Prayer times need a location. Set your city or coordinates in Settings.")
        );
    }
}
