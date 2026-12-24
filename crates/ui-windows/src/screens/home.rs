//! Unified main window: one navigation sidebar plus the dashboard, calendar, settings and
//! about pages rendered inside the same window (no separate Tools/Settings/About windows).
//!
//! The dashboard follows the reference design: the Next Prayer card and the prayer-time list
//! stacked on the main column, with a month calendar card beside them.

use std::path::PathBuf;

use app_core::hijri;
use chrono::{Datelike, Local, NaiveDate};
use prayer_engine::PrayerName;
use settings::AppSettings;

use crate::color::Color;
use crate::geometry::{Column, HAlign, Insets, Rect, VAlign};
use crate::icons::Glyph;
use crate::painter::{Painter, TextStyle};
use crate::screens::about;
use crate::screens::settings::SettingsScreen;
use crate::screens::tools::{ToolsScreen, month_grid, shift_month};
use crate::shared::{SharedUi, ToolsView, UiAction, WindowKind};
use crate::theme::Theme;
use crate::ui::{self, ButtonKind, Id, Interaction};
use crate::window::{Screen, UiEvent};

/// Width of the navigation sidebar in logical pixels.
pub const SIDEBAR_WIDTH: f32 = 190.0;
/// Message used by the controller to switch the main window's page: the low byte is a
/// [`HomePage`] index, the next byte an optional [`ToolsView`] index.
pub const WM_APP_NAVIGATE: u32 = 0x8000 + 42;

/// Pages of the main window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomePage {
    PrayerTimes,
    Calendar,
    Settings,
    About,
}

impl HomePage {
    pub const ALL: [Self; 4] = [
        Self::PrayerTimes,
        Self::Calendar,
        Self::Settings,
        Self::About,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::PrayerTimes => 0,
            Self::Calendar => 1,
            Self::Settings => 2,
            Self::About => 3,
        }
    }

    pub const fn from_index(index: usize) -> Self {
        match index % 4 {
            1 => Self::Calendar,
            2 => Self::Settings,
            3 => Self::About,
            _ => Self::PrayerTimes,
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::PrayerTimes => "NavPrayerTimes",
            Self::Calendar => "ToolsTabCalendar",
            Self::Settings => "SettingsButton",
            Self::About => "TrayAbout",
        }
    }
}

/// `wparam` for [`WM_APP_NAVIGATE`].
pub fn nav_wparam(page: HomePage, tools_view: Option<ToolsView>) -> usize {
    let view = tools_view
        .and_then(|view| {
            ToolsView::ALL
                .iter()
                .position(|candidate| *candidate == view)
        })
        .unwrap_or(0);
    page.index() | (view << 8)
}

/// Main application screen.
pub struct HomeScreen {
    interaction: Interaction,
    page: HomePage,
    /// Month shown by the dashboard calendar card (first day).
    month: NaiveDate,
    /// Date selected in the dashboard calendar card.
    selected: NaiveDate,
    tools: ToolsScreen,
    settings: SettingsScreen,
    about_credits_open: bool,
    receipt_open: bool,
}

impl HomeScreen {
    pub fn new(settings: AppSettings, data_dir: PathBuf) -> Self {
        let today = Local::now().date_naive();
        let month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
        Self {
            interaction: Interaction::default(),
            page: HomePage::PrayerTimes,
            month,
            selected: today,
            tools: ToolsScreen::new(data_dir, ToolsView::Calendar),
            settings: SettingsScreen::new(settings),
            about_credits_open: false,
            receipt_open: false,
        }
    }

    pub fn page(&self) -> HomePage {
        self.page
    }

    fn paint_sidebar(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        sidebar: Rect,
        rtl: bool,
    ) {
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
        for (index, page) in HomePage::ALL.into_iter().enumerate() {
            let item = Rect::new(
                sidebar.x + 12.0,
                nav_top + index as f32 * 46.0,
                sidebar.width - 24.0,
                40.0,
            );
            let id = Id::index("home-nav", index);
            self.interaction.register(id, item);
            let selected = self.page == page;
            if selected {
                p.fill_round_rect(item, theme.radius_control, theme.gold);
            } else if self.interaction.hovered(id) {
                p.fill_round_rect(item, theme.radius_control, theme.palette.secondary);
            }
            let text_color = if selected {
                theme.on_accent
            } else {
                theme.palette.text_secondary
            };
            let icon = Rect::new(item.x + 12.0, item.y + 11.0, 18.0, 18.0);
            paint_nav_icon(p, page, icon, text_color);
            p.text(
                &shared.text(page.label_key()),
                Rect::new(item.x + 40.0, item.y, item.width - 52.0, item.height),
                &TextStyle::new(13.5, text_color)
                    .weight(if selected { 600 } else { 400 })
                    .align(HAlign::Start)
                    .valign(VAlign::Center)
                    .rtl(rtl)
                    .wrap(false),
            );
            if self.interaction.was_clicked(id) && self.page != page {
                self.page = page;
                self.settings.dismiss_overlays();
                if page == HomePage::Calendar {
                    self.tools.set_view(ToolsView::Calendar);
                }
            }
        }

        let version = Rect::new(
            sidebar.x + 16.0,
            sidebar.bottom() - 30.0,
            sidebar.width - 32.0,
            18.0,
        );
        p.text(
            &shared.format("VersionLabel", &[about::APP_VERSION]),
            version,
            &TextStyle::new(11.0, theme.palette.text_muted)
                .rtl(rtl)
                .wrap(false),
        );
    }

    // ------------------------------------------------------------------
    // Dashboard
    // ------------------------------------------------------------------

    fn paint_dashboard(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
    ) -> Vec<UiAction> {
        let gap = 16.0;
        let footer_height = 32.0;
        let panels_height = (area.height - footer_height - 8.0).max(0.0);
        let calendar_width = 300.0f32.min(area.width * 0.42).max(210.0);
        let main_width = (area.width - calendar_width - gap).max(0.0);
        let main = if rtl {
            Rect::new(
                area.x + calendar_width + gap,
                area.y,
                main_width,
                panels_height,
            )
        } else {
            Rect::new(area.x, area.y, main_width, panels_height)
        };
        let calendar = if rtl {
            Rect::new(area.x, area.y, calendar_width, panels_height)
        } else {
            Rect::new(
                area.right() - calendar_width,
                area.y,
                calendar_width,
                panels_height,
            )
        };
        let next_height = 224.0f32.min(main.height * 0.45).max(150.0);
        let next = Rect::new(main.x, main.y, main.width, next_height);
        let rows = Rect::new(
            main.x,
            next.bottom() + gap,
            main.width,
            (main.height - next_height - gap).max(0.0),
        );

        self.paint_next_prayer(p, theme, shared, next, rtl);
        self.paint_prayer_rows(p, theme, shared, rows, rtl);
        self.paint_dashboard_calendar(p, theme, shared, calendar, rtl);
        let footer = Rect::new(
            area.x,
            area.bottom() - footer_height,
            area.width,
            footer_height,
        );
        self.paint_dashboard_footer(p, theme, shared, footer, rtl)
    }

    /// Source/freshness line plus the receipt and refresh actions, kept from the original
    /// schedule window so every displayed time keeps its provenance.
    fn paint_dashboard_footer(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        rect: Rect,
        rtl: bool,
    ) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let (source, updated, stamp, error) = crate::screens::schedule::source_lines(shared);
        let buttons_height = 28.0;
        let y = rect.y + (rect.height - buttons_height) / 2.0;
        let why_label = shared.text("WhyThisTime");
        let refresh_label = shared.text("RefreshPrayerTimes");
        let why_width = (ui::measure_line(p, &why_label, 12.0, 400).width + 28.0).max(110.0);
        let refresh_width = ui::measure_line(p, &refresh_label, 12.0, 400).width + 26.0;
        let total = why_width + refresh_width + 8.0;
        let mut x = if rtl { rect.x } else { rect.right() - total };
        for (id, width, label) in [
            (Id::new("dash-why"), why_width, why_label),
            (Id::new("dash-refresh"), refresh_width, refresh_label),
        ] {
            ui::button(
                p,
                theme,
                &mut self.interaction,
                id,
                Rect::new(x, y, width, buttons_height),
                &label,
                ButtonKind::Secondary,
                rtl,
            );
            if self.interaction.was_clicked(id) {
                if id.name == "dash-why" {
                    self.receipt_open = true;
                } else {
                    actions.push(UiAction::Refresh);
                }
            }
            x += width + 8.0;
        }
        let text_width = (rect.width - total - 12.0).max(0.0);
        let text_x = if rtl {
            rect.right() - text_width
        } else {
            rect.x
        };
        p.text(
            &source,
            Rect::new(text_x, rect.y, text_width, 15.0),
            &TextStyle::new(11.0, theme.palette.text_muted)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );
        let (updated_text, updated_color) = match error {
            Some(error) => (error, theme.danger),
            None => (updated, theme.palette.text_muted),
        };
        let line = Rect::new(text_x, rect.y + 15.0, text_width, 15.0);
        let label_style = TextStyle::new(10.5, updated_color)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false);
        match stamp {
            // The timestamp keeps its own left-to-right run so Arabic never reorders it.
            Some(stamp) => {
                let stamp_style = TextStyle::new(10.5, updated_color)
                    .valign(VAlign::Center)
                    .rtl(false)
                    .wrap(false);
                let label_width = p
                    .measure(&updated_text, &label_style, line.width)
                    .width
                    .min(line.width);
                let stamp_width = p.measure(&stamp, &stamp_style, line.width).width;
                let (label_rect, stamp_rect) = if rtl {
                    (
                        Rect::new(line.right() - label_width, line.y, label_width, line.height),
                        Rect::new(
                            (line.right() - label_width - 6.0 - stamp_width).max(line.x),
                            line.y,
                            stamp_width,
                            line.height,
                        ),
                    )
                } else {
                    (
                        Rect::new(line.x, line.y, label_width, line.height),
                        Rect::new(line.x + label_width + 6.0, line.y, stamp_width, line.height),
                    )
                };
                p.text(&updated_text, label_rect, &label_style);
                p.text(&stamp, stamp_rect, &stamp_style);
            }
            None => {
                p.text(&updated_text, line, &label_style);
            }
        }
        actions
    }

    fn paint_next_prayer(
        &self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        rect: Rect,
        rtl: bool,
    ) {
        let snapshot = &shared.snapshot;
        if ui::card(p, theme, rect, theme.palette.card, theme.gold) {
            ui::pattern_background(p, theme, rect.inset(Insets::all(2.0)), 56.0, 0.10);
        }
        let inner = rect.inset(Insets::symmetric(20.0, 14.0));
        let mut column = Column::new(inner, rtl);
        let next = snapshot.next_prayer();

        let header = column.row(24.0);
        let icon_size = 22.0;
        let icon_x = if rtl {
            header.right() - icon_size
        } else {
            header.x
        };
        ui::draw_glyph_themed(
            p,
            theme,
            next.map(|(prayer, _)| Glyph::for_prayer(prayer.as_str()))
                .unwrap_or(Glyph::Sunrise),
            (icon_x + icon_size / 2.0, header.y + header.height / 2.0),
            icon_size,
        );
        let header_rect = Rect::new(
            if rtl {
                header.x
            } else {
                header.x + icon_size + 8.0
            },
            header.y,
            header.width - icon_size - 8.0,
            header.height,
        );
        p.text(
            &shared.text("DashboardNextPrayer"),
            header_rect,
            &TextStyle::new(14.0, theme.gold)
                .weight(600)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );

        let name = column.row_gap(4.0, 46.0);
        p.text(
            &next
                .map(|(prayer, _)| shared.prayer_name(prayer))
                .unwrap_or_else(|| "--".into()),
            name,
            &TextStyle::new(38.0, theme.palette.text_primary)
                .weight(700)
                .align(HAlign::Center)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );

        let value = column.row(58.0);
        let value_text = match next {
            Some((_, time)) => {
                if snapshot.settings.NextPrayerDisplay
                    == prayer_engine::NextPrayerDisplay::Countdown
                {
                    snapshot.compact_countdown(time)
                } else {
                    snapshot.prayer_time(time)
                }
            }
            None => "--".into(),
        };
        p.text(
            &value_text,
            value,
            &TextStyle::new(44.0, theme.gold)
                .weight(700)
                .align(HAlign::Center)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );

        let spacer = column.remaining().height - 30.0;
        if spacer > 0.0 {
            column.row(spacer);
        }
        let divider = column.row_gap(8.0, 12.0);
        ui::diamond_divider(p, theme, divider);
        let hint = column.row(18.0);
        p.text(
            &shared.text("DashboardStayOnTime"),
            hint,
            &TextStyle::new(12.5, theme.palette.text_muted)
                .align(HAlign::Center)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );
    }

    fn paint_prayer_rows(
        &self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        rect: Rect,
        rtl: bool,
    ) {
        let snapshot = &shared.snapshot;
        ui::card(p, theme, rect, theme.palette.card, theme.palette.border);
        let inner = rect.inset(Insets::xy(12.0, 10.0, 12.0, 12.0));
        let mut column = Column::new(inner, rtl);
        let header = column.row(26.0);
        let icon_size = 20.0;
        let icon_x = if rtl {
            header.right() - icon_size
        } else {
            header.x
        };
        p.stroke_ellipse(
            (icon_x + icon_size / 2.0, header.y + header.height / 2.0),
            icon_size / 2.0 - 1.0,
            icon_size / 2.0 - 1.0,
            theme.gold,
            1.4,
        );
        p.line(
            (icon_x + icon_size / 2.0, header.y + header.height / 2.0),
            (icon_x + icon_size / 2.0, header.y + 4.0),
            theme.gold,
            1.4,
        );
        p.line(
            (icon_x + icon_size / 2.0, header.y + header.height / 2.0),
            (
                icon_x + icon_size - 4.0,
                header.y + header.height / 2.0 + 3.0,
            ),
            theme.gold,
            1.4,
        );
        p.text(
            &shared.text("NavPrayerTimes"),
            Rect::new(
                if rtl {
                    header.x
                } else {
                    header.x + icon_size + 8.0
                },
                header.y,
                header.width - icon_size - 8.0,
                header.height,
            ),
            &TextStyle::new(15.0, theme.palette.text_primary)
                .weight(600)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );

        let next = snapshot.next_prayer();
        // Leave a little air between the card header and the first prayer row.
        let rows = column.remaining();
        let rows_area = Rect::new(
            rows.x,
            rows.y + 8.0,
            rows.width,
            (rows.height - 8.0).max(0.0),
        );
        let gap = 6.0;
        let count = PrayerName::OBLIGATORY.len() as f32;
        let row_height = ((rows_area.height - (count - 1.0) * gap) / count).clamp(34.0, 60.0);
        let mut y = rows_area.y;
        for prayer in PrayerName::OBLIGATORY {
            let cell = Rect::new(rows_area.x, y, rows_area.width, row_height);
            let is_next = next.is_some_and(|(name, _)| name == prayer);
            if is_next {
                p.fill_round_rect(cell, theme.radius_control, theme.selected_fill);
                p.stroke_round_rect(cell, theme.radius_control, theme.gold, 1.0);
            }
            let content = cell.inset(Insets::xy(14.0, 6.0, 14.0, 6.0));
            let glyph_size = 24.0f32.min(content.height - 4.0).max(14.0);
            let glyph_x = if rtl {
                content.right() - glyph_size
            } else {
                content.x
            };
            ui::draw_glyph_themed(
                p,
                theme,
                Glyph::for_prayer(prayer.as_str()),
                (glyph_x + glyph_size / 2.0, content.y + content.height / 2.0),
                glyph_size,
            );
            let time_width = 88.0;
            let name_rect = Rect::new(
                if rtl {
                    content.x + time_width
                } else {
                    glyph_x + glyph_size + 12.0
                },
                content.y,
                (content.width - glyph_size - 12.0 - time_width).max(0.0),
                content.height,
            );
            p.text(
                &shared.prayer_name(prayer),
                name_rect,
                &TextStyle::new(16.0, theme.palette.text_primary)
                    .weight(if is_next { 700 } else { 400 })
                    .align(HAlign::Start)
                    .valign(VAlign::Center)
                    .rtl(rtl)
                    .wrap(false),
            );
            let time = snapshot
                .today
                .as_ref()
                .and_then(|schedule| schedule.get(prayer))
                .map(|time| snapshot.prayer_time(time))
                .unwrap_or_else(|| "--".into());
            p.text(
                &time,
                Rect::new(
                    if rtl {
                        content.x
                    } else {
                        content.right() - time_width
                    },
                    content.y,
                    time_width,
                    content.height,
                ),
                &TextStyle::new(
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
                .wrap(false),
            );
            y += row_height + gap;
        }
    }

    fn paint_dashboard_calendar(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        rect: Rect,
        rtl: bool,
    ) {
        ui::card(p, theme, rect, theme.palette.card, theme.palette.border);
        let inner = rect.inset(Insets::all(14.0));
        let mut column = Column::new(inner, rtl);

        let header = column.row(28.0);
        let icon_size = 18.0;
        let icon_x = if rtl {
            header.right() - icon_size
        } else {
            header.x
        };
        p.stroke_round_rect(
            Rect::new(icon_x, header.y + 3.0, icon_size, icon_size - 4.0),
            3.0,
            theme.gold,
            1.4,
        );
        p.line(
            (icon_x, header.y + 8.0),
            (icon_x + icon_size, header.y + 8.0),
            theme.gold,
            1.4,
        );
        p.text(
            &shared.text("ToolsTabCalendar"),
            Rect::new(
                if rtl {
                    header.x
                } else {
                    header.x + icon_size + 8.0
                },
                header.y,
                header.width - icon_size - 100.0,
                header.height,
            ),
            &TextStyle::new(14.0, theme.palette.text_primary)
                .weight(600)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );
        let button_width = 26.0;
        for (index, (id, label, delta)) in [
            (Id::new("dash-cal-prev"), "<", -1i32),
            (Id::new("dash-cal-next"), ">", 1i32),
        ]
        .into_iter()
        .enumerate()
        {
            let x = if rtl {
                header.x + index as f32 * (button_width + 4.0)
            } else {
                header.right() - (2 - index) as f32 * (button_width + 4.0)
            };
            let button = Rect::new(x, header.y, button_width, header.height);
            ui::button(
                p,
                theme,
                &mut self.interaction,
                id,
                button,
                label,
                ButtonKind::Secondary,
                rtl,
            );
            if self.interaction.was_clicked(id) {
                self.month = shift_month(self.month, delta);
            }
        }

        let month_title = column.row(22.0);
        let month_name = shared.text(&format!("Month_{}", self.month.month()));
        p.text(
            &format!(
                "{} {}",
                month_name,
                digits(&self.month.year().to_string(), shared)
            ),
            month_title,
            &TextStyle::new(14.0, theme.gold)
                .weight(600)
                .align(HAlign::Center)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );

        let weekday = column.row_gap(2.0, 18.0);
        let cell_width = inner.width / 7.0;
        let starts_on = shared.snapshot.settings.WeekStartsOn;
        let first_weekday = starts_on.first_weekday();
        for index in 0..7 {
            let column_index = if rtl { 6 - index } else { index };
            p.text(
                &shared.text(&format!(
                    "CalendarWeekday_{}",
                    (first_weekday + index) % 7 + 1
                )),
                Rect::new(
                    weekday.x + column_index as f32 * cell_width,
                    weekday.y,
                    cell_width,
                    weekday.height,
                ),
                &TextStyle::new(11.0, theme.palette.text_muted)
                    .align(HAlign::Center)
                    .valign(VAlign::Center)
                    .rtl(rtl)
                    .wrap(false),
            );
        }

        let grid = month_grid(self.month, starts_on);
        let weeks = grid.len() / 7;
        let grid_area = column.row_gap(2.0, weeks as f32 * 30.0);
        let today = Local::now().date_naive();
        let mut clicked: Option<NaiveDate> = None;
        for (index, cell_date) in grid.iter().enumerate() {
            let Some(date) = cell_date else { continue };
            let row = index / 7;
            let column_index = index % 7;
            let visual = if rtl { 6 - column_index } else { column_index };
            let cell = Rect::new(
                grid_area.x + visual as f32 * cell_width,
                grid_area.y + row as f32 * 30.0,
                cell_width,
                30.0,
            );
            let id = Id::index("dash-cal-day", date.day() as usize);
            self.interaction.register(id, cell);
            let inner_cell = cell.inset(Insets::all(2.0));
            let selected = *date == self.selected;
            if selected {
                p.fill_round_rect(inner_cell, theme.radius_small, theme.gold);
            } else if *date == today {
                p.stroke_round_rect(inner_cell, theme.radius_small, theme.gold, 1.0);
            } else if self.interaction.hovered(id) {
                p.fill_round_rect(inner_cell, theme.radius_small, theme.palette.secondary);
            }
            p.text(
                &digits(&date.day().to_string(), shared),
                cell,
                &TextStyle::new(
                    13.0,
                    if selected {
                        theme.on_accent
                    } else if *date == today {
                        theme.gold
                    } else {
                        theme.palette.text_primary
                    },
                )
                .weight(if selected { 600 } else { 400 })
                .align(HAlign::Center)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
            );
            if self.interaction.was_clicked(id) {
                clicked = Some(*date);
            }
        }
        if let Some(date) = clicked {
            self.selected = date;
        }

        let divider = column.row_gap(8.0, 1.0);
        p.fill_rect(divider, theme.palette.border);

        let selected_month = shared.text(&format!("Month_{}", self.selected.month()));
        let date_text = format!(
            "{} {} {}",
            digits(&self.selected.day().to_string(), shared),
            selected_month,
            digits(&self.selected.year().to_string(), shared)
        );
        let selected_date = column.row_gap(6.0, 22.0);
        p.text(
            &date_text,
            selected_date,
            &TextStyle::new(14.0, theme.palette.text_primary)
                .weight(600)
                .valign(VAlign::Center)
                .rtl(rtl)
                .wrap(false),
        );
        let hijri_date = hijri::to_hijri(self.selected);
        let hijri_month = shared.text(&format!("HijriMonth_{}", hijri_date.month));
        p.text(
            &shared.format(
                "CalendarHijri",
                &[
                    &digits(&hijri_date.day.to_string(), shared),
                    &hijri_month,
                    &digits(&hijri_date.year.to_string(), shared),
                ],
            ),
            column.row(18.0),
            &TextStyle::new(11.5, theme.palette.text_muted)
                .rtl(rtl)
                .wrap(false),
        );
    }

    // ------------------------------------------------------------------
    // About
    // ------------------------------------------------------------------

    fn paint_about_page(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        shared: &SharedUi,
        area: Rect,
        rtl: bool,
        full: Rect,
    ) -> Vec<UiAction> {
        if ui::card(p, theme, area, theme.palette.card, theme.palette.border) {
            ui::pattern_background(p, theme, area, 56.0, 0.08);
        }
        let inner = area.inset(Insets::symmetric(30.0, 24.0));
        if self.about_credits_open {
            if self.interaction.was_clicked(Id::new("credits_dismiss")) {
                self.about_credits_open = false;
            } else {
                let _ = about::paint_about_content(p, theme, shared, inner, rtl, None);
                about::paint_credits_modal(p, theme, shared, full, rtl, &mut self.interaction);
                return Vec::new();
            }
        }
        let (mut actions, _) =
            about::paint_about_content(p, theme, shared, inner, rtl, Some(&mut self.interaction));
        if actions.contains(&UiAction::OpenCredits) {
            actions.retain(|action| *action != UiAction::OpenCredits);
            self.about_credits_open = true;
            about::paint_credits_modal(p, theme, shared, full, rtl, &mut self.interaction);
        }
        actions
    }
}

/// Applies the user's numeral style to display-only numbers.
fn digits(text: &str, shared: &SharedUi) -> String {
    prayer_engine::localize_digits(text, shared.snapshot.settings.NumeralStyle)
}

/// Small vector icons for the sidebar entries (the app ships no icon font).
fn paint_nav_icon(p: &mut Painter, page: HomePage, rect: Rect, color: Color) {
    let center = rect.center();
    let radius = rect.width.min(rect.height) / 2.0;
    match page {
        HomePage::PrayerTimes => {
            p.stroke_ellipse(center, radius * 0.8, radius * 0.8, color, 1.5);
            p.line(center, (center.0, center.1 - radius * 0.55), color, 1.5);
            p.line(
                center,
                (center.0 + radius * 0.42, center.1 + radius * 0.2),
                color,
                1.5,
            );
        }
        HomePage::Calendar => {
            let body = Rect::new(
                rect.x,
                rect.y + radius * 0.35,
                rect.width,
                rect.height - radius * 0.35,
            );
            p.stroke_round_rect(body, 3.0, color, 1.4);
            p.line(
                (rect.x, rect.y + radius * 0.8),
                (rect.right(), rect.y + radius * 0.8),
                color,
                1.4,
            );
            p.fill_ellipse(
                (center.0 - radius * 0.4, rect.y + radius * 0.2),
                1.3,
                1.3,
                color,
            );
            p.fill_ellipse(
                (center.0 + radius * 0.4, rect.y + radius * 0.2),
                1.3,
                1.3,
                color,
            );
        }
        HomePage::Settings => {
            p.stroke_ellipse(center, radius * 0.5, radius * 0.5, color, 1.5);
            for step in 0..6 {
                let angle = step as f32 * std::f32::consts::PI / 3.0;
                let (sin, cos) = angle.sin_cos();
                p.line(
                    (
                        center.0 + cos * radius * 0.52,
                        center.1 + sin * radius * 0.52,
                    ),
                    (
                        center.0 + cos * radius * 0.85,
                        center.1 + sin * radius * 0.85,
                    ),
                    color,
                    1.8,
                );
            }
        }
        HomePage::About => {
            p.stroke_ellipse(center, radius * 0.8, radius * 0.8, color, 1.5);
            p.fill_ellipse((center.0, center.1 - radius * 0.35), 1.3, 1.3, color);
            p.line(
                (center.0, center.1 - radius * 0.05),
                (center.0, center.1 + radius * 0.45),
                color,
                1.6,
            );
        }
    }
}

impl Screen for HomeScreen {
    fn paint(&mut self, p: &mut Painter, shared: &SharedUi) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let theme = shared.snapshot.theme();
        let rtl = shared.rtl();
        let full = Rect::from_size(p.size());
        p.clear(theme.palette.window);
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
        self.paint_sidebar(p, &theme, shared, sidebar, rtl);
        ui::app_background(p, &theme, body);
        let content = body.inset(Insets::all(18.0));
        match self.page {
            HomePage::PrayerTimes => {
                actions.extend(self.paint_dashboard(p, &theme, shared, content, rtl))
            }
            HomePage::Calendar => {
                actions.extend(self.tools.paint_embedded(p, shared, content, rtl))
            }
            HomePage::Settings => {
                actions.extend(self.settings.paint_embedded(p, shared, content, rtl))
            }
            HomePage::About => {
                actions.extend(self.paint_about_page(p, &theme, shared, content, rtl, full))
            }
        }
        if self.receipt_open {
            if self.interaction.was_clicked(Id::new("receipt_dismiss")) {
                self.receipt_open = false;
            } else {
                crate::screens::schedule::paint_receipt_modal(
                    p,
                    &theme,
                    shared,
                    full,
                    rtl,
                    &mut self.interaction,
                );
                return Vec::new();
            }
        }
        actions
    }

    fn event(&mut self, event: &UiEvent, shared: &SharedUi) -> Vec<UiAction> {
        self.interaction.on_event(event);
        if let UiEvent::Message { msg, wparam, .. } = event
            && *msg == WM_APP_NAVIGATE
        {
            let page = HomePage::from_index(*wparam & 0xFF);
            self.page = page;
            if page == HomePage::Calendar {
                let view = (*wparam >> 8) & 0xFF;
                if let Some(view) = ToolsView::ALL.get(view) {
                    self.tools.set_view(*view);
                }
            }
            return Vec::new();
        }
        if self.about_credits_open {
            if let UiEvent::KeyDown { vk } = event
                && (*vk == 0x1B || *vk == 0x0D)
            {
                self.about_credits_open = false;
            }
            return Vec::new();
        }
        if self.receipt_open {
            if let UiEvent::KeyDown { vk } = event
                && (*vk == 0x1B || *vk == 0x0D)
            {
                self.receipt_open = false;
            }
            return Vec::new();
        }
        if let UiEvent::KeyDown { vk } = event
            && *vk == 0x1B
        {
            if self.page != HomePage::PrayerTimes {
                self.page = HomePage::PrayerTimes;
                return Vec::new();
            }
            return vec![UiAction::Close(WindowKind::Schedule)];
        }
        if let UiEvent::Message { msg, .. } = event
            && *msg == 0x0010
        {
            return vec![UiAction::Close(WindowKind::Schedule)];
        }
        match self.page {
            HomePage::Calendar => self.tools.event(event, shared),
            HomePage::Settings => self.settings.event(event, shared),
            HomePage::PrayerTimes | HomePage::About => Vec::new(),
        }
    }

    fn close_behavior(&self) -> crate::window::CloseBehavior {
        crate::window::CloseBehavior::Hide
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_has_a_distinct_label_and_round_trips_through_its_index() {
        let mut labels: Vec<&str> = HomePage::ALL.iter().map(|page| page.label_key()).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), HomePage::ALL.len());
        for (index, page) in HomePage::ALL.into_iter().enumerate() {
            assert_eq!(page.index(), index);
            assert_eq!(HomePage::from_index(index), page);
        }
        assert_eq!(HomePage::from_index(99), HomePage::About);
    }

    #[test]
    fn navigation_message_encodes_page_and_tools_tab() {
        assert_eq!(nav_wparam(HomePage::PrayerTimes, None), 0);
        assert_eq!(nav_wparam(HomePage::Settings, None), 2);
        assert_eq!(
            nav_wparam(HomePage::Calendar, Some(ToolsView::Privacy)),
            1 | (3 << 8)
        );
        assert_eq!(nav_wparam(HomePage::Calendar, Some(ToolsView::Calendar)), 1);
        // Unknown views fall back to the first tab instead of overflowing the byte.
        assert_eq!(nav_wparam(HomePage::Calendar, None), 1);
    }
}
