//! Schedule window: next prayer hero on one side, today's prayer rows on the other, source and
//! action footer. Ported from `ScheduleWindow.xaml` / `ScheduleWindow.xaml.cs`.

use crate::geometry::{Column, HAlign, Insets, Rect, VAlign};
use crate::icons::Glyph;
use crate::painter::{Painter, TextStyle};
use crate::shared::{SharedUi, ToolsView, UiAction, WindowKind};
use crate::theme::Theme;
use crate::ui::{self, ButtonKind, Id, Interaction};
use crate::window::{Screen, UiEvent};

/// Width of the main-window navigation sidebar (logical pixels).
const SIDEBAR_WIDTH: f32 = 172.0;

/// Entries of the main sidebar menu: label key plus what a click opens. The first entry is the
/// home page (today's schedule) and therefore has no action.
pub fn main_nav() -> [(&'static str, UiAction); 5] {
    [
        ("CalendarToday", UiAction::Nothing),
        ("ToolsTabCalendar", UiAction::OpenTools(ToolsView::Calendar)),
        ("ToolsTabPrivacy", UiAction::OpenTools(ToolsView::Privacy)),
        ("ToolsTitle", UiAction::OpenTools(ToolsView::Doctor)),
        ("SettingsButton", UiAction::OpenSettings),
    ]
}

pub struct ScheduleScreen {
    interaction: Interaction,
    receipt_open: bool,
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
            receipt_open: false,
        }
    }
}

/// Text shown in the footer's source/updated lines.
pub fn source_lines(shared: &SharedUi) -> (String, String, Option<String>, Option<String>) {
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
    // The timestamp is returned separately: it is drawn as its own LTR run, because inside a
    // right-to-left sentence the bidi algorithm reorders "2026-12-23 07:40".
    let (updated, stamp) = match snapshot.retrieved_utc {
        Some(utc) => {
            let local = utc.with_timezone(&chrono::Local);
            (
                shared.text("UpdatedAtLabel"),
                Some(local.format("%Y-%m-%d %H:%M").to_string()),
            )
        }
        None => (shared.format("UpdatedAt", &[&shared.text("Never")]), None),
    };
    let error = snapshot.error_key.as_ref().map(|key| shared.text(key));
    (source, updated, stamp, error)
}

impl Screen for ScheduleScreen {
    fn paint(&mut self, p: &mut Painter, shared: &SharedUi) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let theme = shared.snapshot.theme();
        let rtl = shared.rtl();
        let size = p.size();
        let full = Rect::from_size(size);
        p.clear(theme.palette.window);
        ui::app_background(p, &theme, full);
        self.interaction.begin_frame();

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
        let body = if rtl {
            Rect::new(full.x, full.y, full.width - SIDEBAR_WIDTH, full.height)
        } else {
            Rect::new(
                full.x + SIDEBAR_WIDTH,
                full.y,
                full.width - SIDEBAR_WIDTH,
                full.height,
            )
        };
        actions.extend(self.paint_sidebar(p, &theme, shared, sidebar, rtl));

        let content = body.inset(Insets::all(16.0));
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
        if self.receipt_open {
            if self.interaction.was_clicked(Id::new("receipt_dismiss")) {
                self.receipt_open = false;
            } else {
                paint_receipt_modal(p, &theme, shared, full, rtl, &mut self.interaction);
                return Vec::new();
            }
        }
        actions
    }

    fn event(&mut self, event: &UiEvent, _shared: &SharedUi) -> Vec<UiAction> {
        self.interaction.on_event(event);
        if self.receipt_open {
            if let UiEvent::KeyDown { vk } = event
                && (*vk == 0x1B || *vk == 0x0D)
            {
                self.receipt_open = false;
            }
            return Vec::new();
        }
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
    /// Main navigation sidebar: brand on top, then Today, Calendar, Privacy, Tools and Settings.
    /// Today is the home page; the other entries open their existing windows.
    fn paint_sidebar(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        sidebar: Rect,
        rtl: bool,
    ) -> Vec<UiAction> {
        let mut actions = Vec::new();
        p.fill_rect(sidebar, theme.palette.sidebar);
        ui::pattern_background(p, theme, sidebar, 64.0, 0.05);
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
            sidebar.x + 16.0,
            sidebar.y + 16.0,
            sidebar.width - 32.0,
            32.0,
        );
        let star = Rect::new(brand.x, brand.y + 6.0, 20.0, 20.0);
        let star_points = crate::icons::star_points(star.center().0, star.center().1, 9.0, 0.0);
        p.fill_polygon(&star_points, theme.gold);
        p.text(
            &shared.text("AppTitle"),
            Rect::new(brand.x + 28.0, brand.y, brand.width - 28.0, brand.height),
            &TextStyle::new(16.0, theme.palette.text_primary)
                .weight(600)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );

        let nav_top = sidebar.y + 70.0;
        for (index, (label_key, action)) in main_nav().into_iter().enumerate() {
            let item = Rect::new(
                sidebar.x + 12.0,
                nav_top + index as f32 * 42.0,
                sidebar.width - 24.0,
                36.0,
            );
            let id = Id::index("main-nav", index);
            self.interaction.register(id, item);
            let selected = index == 0;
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
            p.text(
                &shared.text(label_key),
                Rect::new(item.x + 12.0, item.y, item.width - 24.0, item.height),
                &TextStyle::new(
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
                .wrap(false),
            );
            if self.interaction.was_clicked(id) && action != UiAction::Nothing {
                actions.push(action);
            }
        }
        actions
    }

    fn paint_hero(&self, p: &mut Painter, theme: &Theme, shared: &SharedUi, rect: Rect, rtl: bool) {
        let snapshot = &shared.snapshot;
        if ui::card(p, theme, rect, theme.palette.card, theme.gold) {
            let pattern = rect.inset(Insets::all(2.0));
            ui::pattern_background(p, theme, pattern, 56.0, 0.10);
        }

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
                p.fill_round_rect(cell, theme.radius_control, theme.selected_fill);
                p.stroke_round_rect(cell, theme.radius_control, theme.gold, 1.0);
            }
            let glyph = Glyph::for_prayer(prayer.as_str());
            let icon_size = 26.0;
            let icon_x = if rtl {
                content.right() - icon_size
            } else {
                content.x
            };
            ui::draw_glyph_themed(
                p,
                theme,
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
        let (source, updated, stamp, error) = source_lines(shared);
        let buttons_height = 34.0;
        let button_y = rect.y + (rect.height - buttons_height) / 2.0;

        // Buttons, measured from their labels.
        let why_label = shared.text("WhyThisTime");
        let refresh_label = shared.text("RefreshPrayerTimes");
        let close_label = shared.text("Close");
        let why_width = (ui::measure_line(p, &why_label, 13.0, 400).width + 36.0).max(130.0);
        let refresh_width = ui::measure_line(p, &refresh_label, 13.0, 400).width + 32.0;
        let close_width = (ui::measure_line(p, &close_label, 13.0, 400).width + 52.0).max(100.0);
        let total = why_width + refresh_width + close_width + 16.0;
        let mut x = if rtl { rect.x } else { rect.right() - total };
        let mut buttons = vec![
            (Id::new("why"), why_width, why_label, ButtonKind::Secondary),
            (
                Id::new("refresh"),
                refresh_width,
                refresh_label,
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
                    "why" => {
                        self.receipt_open = true;
                        UiAction::Nothing
                    }
                    "refresh" => UiAction::Refresh,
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
        match stamp {
            // The timestamp keeps its own left-to-right run so Arabic never reorders it.
            Some(stamp) => {
                let stamp_style = TextStyle::new(12.0, theme.palette.text_muted)
                    .valign(VAlign::Center)
                    .rtl(false)
                    .wrap(false);
                let label_width = p
                    .measure(&updated, &hint, updated_rect.width)
                    .width
                    .min(updated_rect.width);
                let stamp_width = p.measure(&stamp, &stamp_style, updated_rect.width).width;
                let (label_rect, stamp_rect) = if rtl {
                    (
                        Rect::new(
                            updated_rect.right() - label_width,
                            updated_rect.y,
                            label_width,
                            updated_rect.height,
                        ),
                        Rect::new(
                            (updated_rect.right() - label_width - 6.0 - stamp_width)
                                .max(updated_rect.x),
                            updated_rect.y,
                            stamp_width,
                            updated_rect.height,
                        ),
                    )
                } else {
                    (
                        Rect::new(
                            updated_rect.x,
                            updated_rect.y,
                            label_width,
                            updated_rect.height,
                        ),
                        Rect::new(
                            updated_rect.x + label_width + 6.0,
                            updated_rect.y,
                            stamp_width,
                            updated_rect.height,
                        ),
                    )
                };
                p.text(&updated, label_rect, &hint);
                p.text(&stamp, stamp_rect, &stamp_style);
            }
            None => {
                p.text(&updated, updated_rect, &hint);
            }
        }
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

/// Paints the "Why this time?" receipt dialog (dim backdrop + centred card) over `full` and
/// registers a full-window dismiss hit region. Lines come only from the active schedule receipt.
pub fn paint_receipt_modal(
    p: &mut Painter,
    theme: &Theme,
    shared: &SharedUi,
    full: Rect,
    rtl: bool,
    interaction: &mut Interaction,
) {
    p.fill_rect(full, crate::color::Color::new(0, 0, 0, 150));
    let lines = crate::shared::receipt_lines(shared);
    let width = (full.width - 48.0).clamp(300.0, 660.0);
    let inner_width = width - 44.0;
    let line_style = TextStyle::new(11.5, theme.palette.text_secondary)
        .align(HAlign::Start)
        .rtl(rtl);
    let measured: Vec<f32> = lines
        .iter()
        .map(|line| {
            if line.is_empty() {
                8.0
            } else {
                p.measure(line, &line_style, inner_width).height.max(14.0)
            }
        })
        .collect();
    let needed: f32 = measured.iter().sum::<f32>() + 3.0 * lines.len() as f32;
    let max_height = full.height - 32.0;
    let height = (76.0 + needed + 14.0).min(max_height).max(160.0);
    let panel = Rect::new(
        full.x + (full.width - width) / 2.0,
        full.y + ((full.height - height) / 2.0).max(16.0),
        width,
        height,
    );
    p.fill_round_rect(panel, theme.radius_card, theme.palette.card);
    p.stroke_round_rect(panel, theme.radius_card, theme.gold, 1.0);
    let title_style = TextStyle::new(16.0, theme.gold)
        .weight(600)
        .align(HAlign::Start)
        .rtl(rtl)
        .wrap(false);
    p.text(
        &shared.text("ReceiptTitle"),
        Rect::new(panel.x + 22.0, panel.y + 16.0, panel.width - 44.0, 24.0),
        &title_style,
    );
    p.fill_rect(
        Rect::new(panel.x + 22.0, panel.y + 46.0, panel.width - 44.0, 1.0),
        theme.palette.border,
    );
    let mut y = panel.y + 58.0;
    let bottom = panel.bottom() - 12.0;
    for (line, line_height) in lines.iter().zip(measured) {
        if y + line_height > bottom {
            break;
        }
        if !line.is_empty() {
            p.text(
                line,
                Rect::new(panel.x + 22.0, y, inner_width, line_height),
                &line_style,
            );
        }
        y += line_height + 3.0;
    }
    interaction.register(Id::new("receipt_dismiss"), full);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;

    #[test]
    fn main_nav_entries_are_distinct_and_open_the_expected_windows() {
        let entries = main_nav();
        let mut labels: Vec<&str> = entries.iter().map(|(label, _)| *label).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), entries.len());
        assert_eq!(entries[0].1, UiAction::Nothing);
        assert_eq!(entries[1].1, UiAction::OpenTools(ToolsView::Calendar));
        assert_eq!(entries[2].1, UiAction::OpenTools(ToolsView::Privacy));
        assert_eq!(entries[3].1, UiAction::OpenTools(ToolsView::Doctor));
        assert_eq!(entries[4].1, UiAction::OpenSettings);
    }
    use crate::shared::Snapshot;

    fn shared() -> SharedUi {
        SharedUi::new(Snapshot::default())
    }

    #[test]
    fn footer_without_schedule_shows_unavailable_and_never() {
        let shared = shared();
        let (source, updated, stamp, error) = source_lines(&shared);
        assert!(source.contains("Source:"));
        assert!(source.contains("Prayer times are not available."));
        assert!(updated.contains("Never"));
        assert!(stamp.is_none());
        assert!(error.is_none());
    }

    #[test]
    fn footer_reports_error_key() {
        let mut shared = shared();
        shared.snapshot.error_key = Some("ErrMissingCoordinates".into());
        let (_, _, _, error) = source_lines(&shared);
        assert_eq!(
            error.as_deref(),
            Some("Prayer times need a location. Set your city or coordinates in Settings.")
        );
    }

    #[test]
    fn receipt_lines_list_prayer_summaries_and_technical_details() {
        let mut ui = shared();
        let mut settings = settings::AppSettings::default();
        settings.City = "London".into();
        settings.Latitude = Some(51.5074);
        settings.Longitude = Some(-0.1278);
        settings.Timezone = "Europe/London".into();
        let now = chrono::Utc::now();
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let mut times = std::collections::BTreeMap::new();
        times.insert(
            prayer_engine::PrayerName::Fajr,
            date.and_hms_opt(6, 0, 0).unwrap(),
        );
        let schedule = prayer_engine::DailySchedule::new(
            date,
            "Europe/London",
            times,
            prayer_engine::ScheduleOrigin::OfflineCalculation,
            false,
            now,
        );
        ui.snapshot.receipt = Some(app_core::trust::ScheduleReceipt::from_display_schedule(
            &settings, &schedule, now,
        ));
        ui.snapshot.today = Some(schedule);
        ui.snapshot.settings = settings;
        let lines = crate::shared::receipt_lines(&ui);
        assert!(
            lines
                .iter()
                .any(|l| l.contains("calculated on this device"))
        );
        assert!(lines.iter().any(|l| l.starts_with("Calculation method:")));
        assert!(
            lines
                .iter()
                .any(|l| l == "Coordinates: Hidden by privacy setting")
        );
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("Freshness: Calculated on device"))
        );

        // Without a receipt the dialog still says so instead of inventing details.
        let empty = self::tests::shared();
        assert_eq!(
            crate::shared::receipt_lines(&empty),
            vec!["No receipt is available for this schedule.".to_string()]
        );
    }
}
