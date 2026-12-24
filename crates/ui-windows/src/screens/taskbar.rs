//! Taskbar widget (196×48) and its popup, in the Windows 11 style.
//!
//! The widget is a flat taskbar button with the prayer icon and a two-line text block: the
//! countdown (or time) on top — larger, bold and white — and the prayer name underneath in a
//! smaller, softer light gray; the popup shows the next prayer and the six daily entries as
//! tiles with the upcoming one highlighted. Colours follow the Windows light/dark mode and
//! accent colour.
//!
//! At rest the widget paints no visible background: only the prayer glyph and the text sit on
//! the taskbar — exactly the same flat look for every prayer and in both English and Arabic.
//! Two full-window layers make the whole widget rectangle behave like a taskbar button:
//!
//! * a nearly invisible base fill (alpha 1 of 255) keeps **the entire widget area** hoverable
//!   and clickable — a layered window passes mouse messages through pixels whose alpha is zero,
//!   so without this base the mouse would only reach the drawn glyph and text;
//! * while the mouse is over the widget a Windows 11 style rounded highlight rectangle is
//!   drawn (a slightly darker shade while the button is pressed).

use prayer_engine::{NextPrayerDisplay, PrayerName, TaskbarClickAction, TaskbarTemplate};
use settings::AppSettings;

use crate::color::Color;
use crate::geometry::{HAlign, Rect};
use crate::icons::Glyph;
use crate::painter::{Painter, TextStyle};
use crate::shared::{SharedUi, Snapshot, UiAction};
use crate::ui::{self, Id, Interaction};
use crate::window::{Screen, UiEvent};

pub const WIDGET_WIDTH: f32 = 196.0;
pub const WIDGET_HEIGHT: f32 = 48.0;
pub const WIN11_POPUP_SIZE: (f32, f32) = (540.0, 190.0);

/// Popup size in device-independent pixels.
pub fn popup_size() -> (f32, f32) {
    WIN11_POPUP_SIZE
}

/// Icon + name + value strings shown by the widget for the current snapshot.
pub fn widget_texts(shared: &SharedUi) -> (Option<Glyph>, String, Option<String>) {
    let snapshot = &shared.snapshot;
    match snapshot.next_prayer() {
        None => (None, shared.text("NoSchedule"), None),
        Some((prayer, time)) => {
            let value = if snapshot.settings.NextPrayerDisplay == NextPrayerDisplay::Countdown {
                snapshot.compact_countdown(time)
            } else {
                snapshot.prayer_time(time)
            };
            let glyph = Glyph::for_prayer(prayer.as_str());
            let name = shared.prayer_name(prayer);
            // The template controls which parts are shown; the value itself always comes from
            // the real schedule and display preference.
            match snapshot.settings.TaskbarTemplate {
                TaskbarTemplate::Full => (Some(glyph), name, Some(value)),
                TaskbarTemplate::Compact => (Some(glyph), String::new(), Some(value)),
                TaskbarTemplate::TextOnly => (None, name, Some(value)),
            }
        }
    }
}

/// UiAction produced by a primary click on the widget, from the user's click-action preference.
pub fn widget_click_action(settings: &AppSettings) -> UiAction {
    match settings.TaskbarClickAction {
        TaskbarClickAction::Popup => UiAction::TogglePopup,
        TaskbarClickAction::Schedule => UiAction::OpenSchedule,
        TaskbarClickAction::Refresh => UiAction::Refresh,
    }
}

/// Compact taskbar widget.
pub struct WidgetScreen {
    interaction: Interaction,
}

impl Default for WidgetScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl WidgetScreen {
    pub fn new() -> Self {
        Self {
            interaction: Interaction::default(),
        }
    }
}

impl Screen for WidgetScreen {
    fn paint(&mut self, p: &mut Painter, shared: &SharedUi) -> Vec<UiAction> {
        let snapshot = &shared.snapshot;
        let rtl = shared.rtl();
        let size = p.size();
        p.clear(Color::TRANSPARENT);
        self.interaction.begin_frame();

        let full = Rect::from_size(size);
        self.interaction.register(Id::new("widget"), full);

        let id = Id::new("widget");
        let hovered = self.interaction.hovered(id);
        let pressed = self.interaction.pressed(id);
        paint_win11_widget(p, shared, full, snapshot, rtl, hovered, pressed);

        let mut actions = Vec::new();
        if self.interaction.was_clicked(Id::new("widget")) {
            actions.push(widget_click_action(&snapshot.settings));
        }
        if self.interaction.right_clicked == Some(Id::new("widget")) {
            actions.push(UiAction::WidgetMenu);
        }
        actions
    }

    fn event(&mut self, event: &UiEvent, _shared: &SharedUi) -> Vec<UiAction> {
        self.interaction.on_event(event);
        Vec::new()
    }

    fn close_behavior(&self) -> crate::window::CloseBehavior {
        crate::window::CloseBehavior::Hide
    }

    fn cursor(&self) -> crate::window::Cursor {
        crate::window::Cursor::Hand
    }
}

fn paint_win11_widget(
    p: &mut Painter,
    shared: &SharedUi,
    full: Rect,
    snapshot: &Snapshot,
    rtl: bool,
    hovered: bool,
    pressed: bool,
) {
    let palette = snapshot.win11();
    let button = Rect::new(
        full.x + 4.0,
        full.y + 4.0,
        full.width - 8.0,
        full.height - 8.0,
    );
    // Hit-test base: a layered window forwards the mouse only where the alpha is not zero, so
    // this nearly invisible fill (1 of 255) makes the whole widget rectangle — not just the
    // glyph and the text — hoverable and clickable. It is far below any visible tint.
    p.fill_rect(full, Color::argb(0x01000000));
    // Windows 11 style highlight rectangle, shown only while the mouse is over the widget.
    if pressed {
        p.fill_round_rect(button, 6.0, palette.pressed);
    } else if hovered {
        p.fill_round_rect(button, 6.0, palette.hover);
    }
    let (glyph, name, value) = widget_texts(shared);
    let content = button.inset(crate::geometry::Insets::symmetric(10.0, 0.0));
    // A larger prayer glyph (was 22) so the sun / moon / star reads clearly on the taskbar.
    // `draw_glyph` scales every prayer icon the same way.
    let icon_size = 30.0;
    let center_y = button.y + button.height / 2.0;
    let Some(value) = value else {
        // No schedule yet: the availability text alone, centred in the widget.
        let style = TextStyle::new(13.5, palette.text)
            .weight(600)
            .wrap(false)
            .rtl(rtl);
        let size = p.measure(&name, &style, 10_000.0);
        let x = content.x + (content.width - size.width) / 2.0;
        let rect = mirror_if(
            Rect::new(x, button.y, size.width.max(4.0), button.height),
            full.width,
            rtl,
        );
        p.text(&name, rect, &style.align(HAlign::Start));
        return;
    };
    // Reference style: the countdown (or time) sits on top — larger and white — and the prayer
    // name underneath in a smaller, softer light gray. There is no divider between the two
    // lines. Every measurement uses the real text widths, so English and Arabic both stay
    // centred without overlapping for every prayer.
    let value_style = TextStyle::new(14.5, palette.text).wrap(false).rtl(rtl);
    let name_style = TextStyle::new(11.5, palette.text_secondary)
        .weight(500)
        .wrap(false)
        .rtl(rtl);
    let value_size = p.measure(&value, &value_style, 10_000.0);
    // The Compact template shows the value alone (no name); it is centred vertically in the
    // same way the two-line layout is.
    let show_name = !name.is_empty();
    let name_size = if show_name {
        p.measure(&name, &name_style, 10_000.0)
    } else {
        crate::geometry::Size::default()
    };
    let line_gap = 1.0;
    let text_width = value_size.width.max(name_size.width);
    let text_height = value_size.height
        + if show_name {
            line_gap + name_size.height
        } else {
            0.0
        };
    let icon_space = if glyph.is_some() {
        icon_size + 10.0
    } else {
        0.0
    };
    let total = icon_space + text_width;
    let x = content.x + (content.width - total) / 2.0;

    if let Some(glyph) = glyph {
        let cx = if rtl {
            full.width - (x + icon_size / 2.0)
        } else {
            x + icon_size / 2.0
        };
        ui::draw_glyph(p, glyph, (cx, center_y), icon_size);
    }
    let text_x = x + icon_space;
    let text_top = center_y - text_height / 2.0;
    let value_rect = mirror_if(
        Rect::new(
            text_x,
            text_top,
            text_width.max(4.0),
            value_size.height + 2.0,
        ),
        full.width,
        rtl,
    );
    p.text(&value, value_rect, &value_style.align(HAlign::Start));
    if show_name {
        let name_rect = mirror_if(
            Rect::new(
                text_x,
                text_top + value_size.height + line_gap,
                text_width.max(4.0),
                name_size.height + 2.0,
            ),
            full.width,
            rtl,
        );
        p.text(&name, name_rect, &name_style.align(HAlign::Start));
    }
}

/// Popup below/above the widget with today's prayers.
pub struct PopupScreen {
    interaction: Interaction,
}

impl Default for PopupScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl PopupScreen {
    pub fn new() -> Self {
        Self {
            interaction: Interaction::default(),
        }
    }
}

impl Screen for PopupScreen {
    fn paint(&mut self, p: &mut Painter, shared: &SharedUi) -> Vec<UiAction> {
        let snapshot = &shared.snapshot;
        let rtl = shared.rtl();
        let full = Rect::from_size(p.size());
        p.clear(Color::TRANSPARENT);
        self.interaction.begin_frame();

        paint_app_popup(p, shared, full, snapshot, rtl, &mut self.interaction);
        Vec::new()
    }

    fn event(&mut self, event: &UiEvent, _shared: &SharedUi) -> Vec<UiAction> {
        let mut actions = Vec::new();
        match event {
            UiEvent::KeyDown { vk } if *vk == 0x1B => actions.push(UiAction::ClosePopup),
            UiEvent::FocusLost => actions.push(UiAction::ClosePopup),
            _ => {}
        }
        self.interaction.on_event(event);
        actions
    }

    fn close_behavior(&self) -> crate::window::CloseBehavior {
        crate::window::CloseBehavior::Destroy
    }
}

/// Popup drawn with the application's own theme, so it follows the background, accent and
/// high-contrast choices made in Settings -> Appearance (not the Windows taskbar palette).
fn paint_app_popup(
    p: &mut Painter,
    shared: &SharedUi,
    full: Rect,
    snapshot: &Snapshot,
    rtl: bool,
    interaction: &mut Interaction,
) {
    let theme = snapshot.theme();
    // Solid flyout: the background covers the whole popup window with fully opaque colours, so
    // nothing behind it (taskbar, desktop) shows through.
    let surface = full;
    p.fill_round_rect_gradient(surface, 12.0, theme.palette.card, theme.palette.window);
    let inner = surface.inset(crate::geometry::Insets::all(12.0));
    ui::pattern_background(p, &theme, inner, 48.0, 0.05);
    p.stroke_round_rect(surface, 12.0, theme.palette.border, 1.0);

    let next = snapshot.next_prayer();
    let header_height = 52.0;
    let glyph_size = 26.0;
    if let Some((prayer, _)) = next {
        let glyph_x = if rtl {
            inner.right() - glyph_size
        } else {
            inner.x
        };
        ui::draw_glyph_themed(
            p,
            &theme,
            Glyph::for_prayer(prayer.as_str()),
            (glyph_x + glyph_size / 2.0, inner.y + header_height / 2.0),
            glyph_size,
        );
    }
    let countdown_width = if next.is_some() { 110.0 } else { 0.0 };
    let countdown_gap = if next.is_some() { 8.0 } else { 0.0 };
    let titles_x = if rtl {
        inner.x + countdown_width + countdown_gap
    } else {
        inner.x + glyph_size + 12.0
    };
    let titles_width =
        (inner.width - glyph_size - 12.0 - countdown_width - countdown_gap).max(40.0);
    let titles = Rect::new(titles_x, inner.y, titles_width, header_height);
    let title_style = TextStyle::new(12.5, theme.palette.text_secondary)
        .align(HAlign::Start)
        .wrap(false)
        .rtl(rtl);
    p.text(
        &shared.text("NextPrayer"),
        Rect::new(titles.x, titles.y + 4.0, titles.width, 18.0),
        &title_style,
    );
    let name_style = TextStyle::new(23.0, theme.palette.text_primary)
        .weight(600)
        .align(HAlign::Start)
        .wrap(false)
        .rtl(rtl);
    p.text(
        &next
            .map(|(prayer, _)| shared.prayer_name(prayer))
            .unwrap_or_else(|| shared.text("NoSchedule")),
        Rect::new(titles.x, titles.y + 20.0, titles.width, 30.0),
        &name_style,
    );
    if let Some((_, time)) = next {
        let countdown_x = if rtl {
            inner.x
        } else {
            inner.right() - countdown_width
        };
        let countdown_style = TextStyle::new(26.0, theme.gold)
            .weight(600)
            .align(HAlign::End)
            .wrap(false)
            .rtl(rtl);
        p.text(
            &snapshot.compact_countdown(time),
            Rect::new(countdown_x, inner.y + 2.0, countdown_width, 30.0),
            &countdown_style,
        );
        let remaining = TextStyle::new(12.0, theme.palette.text_muted)
            .align(HAlign::End)
            .wrap(false)
            .rtl(rtl);
        p.text(
            &shared.text("Remaining"),
            Rect::new(countdown_x, inner.y + 30.0, countdown_width, 16.0),
            &remaining,
        );
    }
    p.fill_rect(
        Rect::new(inner.x, inner.y + header_height + 10.0, inner.width, 1.0),
        theme.palette.border,
    );

    let tiles_y = inner.y + header_height + 21.0;
    let tile_height = (inner.bottom() - tiles_y).max(40.0);
    let gap = 6.0;
    let count = PrayerName::ALL.len() as f32;
    let tile_width = ((inner.width - gap * (count - 1.0)) / count).max(40.0);
    let mut tile_index = 0usize;
    for prayer in PrayerName::ALL {
        let Some(time) = snapshot.today.as_ref().and_then(|s| s.get(prayer)) else {
            continue;
        };
        let is_next = next.is_some_and(|(name, _)| name == prayer);
        let step = tile_index as f32 * (tile_width + gap);
        let x = if rtl {
            inner.right() - tile_width - step
        } else {
            inner.x + step
        };
        tile_index += 1;
        let tile = Rect::new(x, tiles_y, tile_width, tile_height);
        interaction.register(Id::index("win11-tile", prayer.index()), tile);
        let hovered = interaction.hovered(Id::index("win11-tile", prayer.index()));
        if is_next {
            p.fill_round_rect(tile, 8.0, theme.selected_fill);
            p.stroke_round_rect(tile, 8.0, theme.gold, 1.5);
        } else {
            p.fill_round_rect(
                tile,
                8.0,
                if hovered {
                    theme.palette.card_hover
                } else {
                    theme.palette.secondary
                },
            );
            p.stroke_round_rect(tile, 8.0, theme.palette.border, 1.0);
        }
        let icon_size = 28.0;
        ui::draw_glyph_themed(
            p,
            &theme,
            Glyph::for_prayer(prayer.as_str()),
            (tile.x + tile.width / 2.0, tile.y + 10.0 + icon_size / 2.0),
            icon_size,
        );
        let name_color = if is_next {
            theme.bright_gold
        } else {
            theme.palette.text_primary
        };
        let name_style = TextStyle::new(12.5, name_color)
            .weight(if is_next { 600 } else { 400 })
            .align(HAlign::Center)
            .wrap(false)
            .rtl(rtl);
        p.text(
            &shared.prayer_name(prayer),
            Rect::new(tile.x, tile.y + 44.0, tile.width, 16.0),
            &name_style,
        );
        let time_style = TextStyle::new(12.5, name_color)
            .weight(if is_next { 600 } else { 400 })
            .align(HAlign::Center)
            .wrap(false)
            .rtl(rtl);
        p.text(
            &snapshot.prayer_time(time),
            Rect::new(tile.x, tile.y + 61.0, tile.width, 16.0),
            &time_style,
        );
    }
}

/// Helper used by callers that mirror a widget rectangle in RTL contexts.
pub fn mirror_if(rect: Rect, parent_width: f32, rtl: bool) -> Rect {
    if rtl {
        rect.mirrored_in(parent_width)
    } else {
        rect
    }
}

/// Value shown by the widget for one settings object (used by tests and the tray tooltip).
pub fn widget_value(
    settings: &AppSettings,
    snapshot: &Snapshot,
    time: chrono::NaiveDateTime,
) -> String {
    if settings.NextPrayerDisplay == NextPrayerDisplay::Countdown {
        snapshot.compact_countdown(time)
    } else {
        prayer_engine::localize_digits(
            &prayer_engine::format_time(
                time.time(),
                settings.TimeFormat,
                settings.language(),
                snapshot.system_24h,
            ),
            settings.NumeralStyle,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_has_the_windows_11_size() {
        assert_eq!(popup_size(), WIN11_POPUP_SIZE);
    }

    #[test]
    fn widget_without_schedule_shows_unavailable() {
        let shared = SharedUi::new(Snapshot::default());
        let (glyph, name, value) = widget_texts(&shared);
        assert!(glyph.is_none());
        assert!(value.is_none());
        assert_eq!(name, "Prayer times are not available.");
    }

    #[test]
    fn mirror_only_in_rtl() {
        let rect = Rect::new(10.0, 0.0, 100.0, 20.0);
        assert_eq!(mirror_if(rect, 300.0, false), rect);
        assert_eq!(mirror_if(rect, 300.0, true).x, 190.0);
    }

    #[test]
    fn widget_texts_follow_the_selected_template() {
        use chrono::{Duration, NaiveDate, Utc};
        use prayer_engine::{DailySchedule, ScheduleOrigin};
        use std::collections::BTreeMap;

        let date = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let fajr = date.and_hms_opt(6, 0, 0).unwrap();
        let mut times = BTreeMap::new();
        times.insert(PrayerName::Fajr, fajr);
        let schedule = DailySchedule::new(
            date,
            "UTC",
            times,
            ScheduleOrigin::OfflineCalculation,
            false,
            Utc::now(),
        );
        let mut snapshot = Snapshot {
            now: fajr - Duration::minutes(83),
            today: Some(schedule),
            ..Snapshot::default()
        };
        snapshot.settings.NextPrayerDisplay = NextPrayerDisplay::Countdown;

        snapshot.settings.TaskbarTemplate = TaskbarTemplate::Full;
        let shared = SharedUi::new(snapshot.clone());
        let (glyph, name, value) = widget_texts(&shared);
        assert!(glyph.is_some());
        assert_eq!(name, "Fajr");
        assert_eq!(value.as_deref(), Some("1h 23m"));

        snapshot.settings.TaskbarTemplate = TaskbarTemplate::Compact;
        let shared = SharedUi::new(snapshot.clone());
        let (glyph, name, value) = widget_texts(&shared);
        assert!(glyph.is_some());
        assert!(name.is_empty());
        assert_eq!(value.as_deref(), Some("1h 23m"));

        snapshot.settings.TaskbarTemplate = TaskbarTemplate::TextOnly;
        let shared = SharedUi::new(snapshot.clone());
        let (glyph, name, value) = widget_texts(&shared);
        assert!(glyph.is_none());
        assert_eq!(name, "Fajr");
        assert_eq!(value.as_deref(), Some("1h 23m"));

        // Eastern Arabic numerals apply to the widget value too.
        snapshot.settings.TaskbarTemplate = TaskbarTemplate::Full;
        snapshot.settings.NumeralStyle = prayer_engine::NumeralStyle::EasternArabic;
        let shared = SharedUi::new(snapshot);
        let (_, _, value) = widget_texts(&shared);
        assert_eq!(value.as_deref(), Some("\u{0661}h \u{0662}\u{0663}m"));
    }

    #[test]
    fn widget_click_action_maps_every_configured_action() {
        let mut settings = AppSettings::default();
        assert_eq!(widget_click_action(&settings), UiAction::TogglePopup);
        settings.TaskbarClickAction = TaskbarClickAction::Schedule;
        assert_eq!(widget_click_action(&settings), UiAction::OpenSchedule);
        settings.TaskbarClickAction = TaskbarClickAction::Refresh;
        assert_eq!(widget_click_action(&settings), UiAction::Refresh);
    }

    #[test]
    fn widget_value_switches_between_countdown_and_time() {
        let snapshot = Snapshot {
            now: chrono::NaiveDate::from_ymd_opt(2026, 1, 1)
                .unwrap()
                .and_hms_opt(6, 0, 0)
                .unwrap(),
            ..Snapshot::default()
        };
        let time = snapshot.now + chrono::Duration::minutes(83);
        let mut settings = AppSettings {
            NextPrayerDisplay: NextPrayerDisplay::Countdown,
            ..AppSettings::default()
        };
        assert_eq!(widget_value(&settings, &snapshot, time), "1h 23m");
        settings.NextPrayerDisplay = NextPrayerDisplay::PrayerTime;
        settings.TimeFormat = prayer_engine::TimeFormatPreference::TwentyFourHour;
        assert_eq!(widget_value(&settings, &snapshot, time), "07:23");
    }
}
