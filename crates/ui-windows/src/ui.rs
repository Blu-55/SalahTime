//! Immediate-mode interaction state and reusable widgets on top of [`Painter`].
//!
//! Screens call [`Interaction::begin_frame`], register hit regions while laying out, then query
//! hover/press/click state. Nothing here touches Win32 directly.

use crate::geometry::{HAlign, Rect, Size, VAlign};
use crate::icons::{self, Chevron, Glyph, PathCommand};
use crate::painter::{Painter, TextStyle};
use crate::theme::Theme;
use crate::window::UiEvent;

/// Identity of an interactive element inside one screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Id {
    pub name: &'static str,
    pub index: usize,
}

impl Id {
    pub const fn new(name: &'static str) -> Self {
        Self { name, index: 0 }
    }

    pub const fn index(name: &'static str, index: usize) -> Self {
        Self { name, index }
    }
}

/// Mouse/keyboard state collected from window events and hit regions registered while drawing.
#[derive(Debug, Default)]
pub struct Interaction {
    hits: Vec<(Id, Rect)>,
    pub mouse: (f32, f32),
    pub hover: Option<Id>,
    pub pressed: Option<Id>,
    pub clicked: Option<Id>,
    pub right_clicked: Option<Id>,
    pub focus: Option<Id>,
    pub wheel: f32,
    pub chars: Vec<char>,
    pub keys: Vec<u32>,
    /// Paint-pass counter. Events arrive between passes and one-shot inputs stay visible for
    /// exactly the next pass (see [`Interaction::begin_frame`]).
    frame: u64,
    click_frame: u64,
    right_click_frame: u64,
    input_frame: u64,
}

impl Interaction {
    /// Starts a new paint pass: clears hit regions and drops one-shot inputs that were not
    /// produced for this pass by an event since the previous one.
    pub fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        self.hits.clear();
        self.hover = None;
        if self.click_frame != self.frame {
            self.clicked = None;
        }
        if self.right_click_frame != self.frame {
            self.right_clicked = None;
        }
        if self.input_frame != self.frame {
            self.wheel = 0.0;
            self.chars.clear();
            self.keys.clear();
        }
    }

    /// Registers a hit region and updates the hover target for the current mouse position.
    pub fn register(&mut self, id: Id, rect: Rect) {
        if rect.contains(self.mouse.0, self.mouse.1) {
            self.hover = Some(id);
        }
        self.hits.push((id, rect));
    }

    /// Drops pending keyboard/wheel input from an earlier pass before new input is recorded.
    fn prepare_input(&mut self) {
        if self.input_frame != self.frame.wrapping_add(1) {
            self.wheel = 0.0;
            self.chars.clear();
            self.keys.clear();
        }
    }

    pub fn hit_at(&self, x: f32, y: f32) -> Option<Id> {
        self.hits
            .iter()
            .rev()
            .find(|(_, rect)| rect.contains(x, y))
            .map(|(id, _)| *id)
    }

    pub fn hovered(&self, id: Id) -> bool {
        self.hover == Some(id)
    }

    pub fn pressed(&self, id: Id) -> bool {
        self.pressed == Some(id)
    }

    pub fn was_clicked(&self, id: Id) -> bool {
        self.clicked == Some(id)
    }

    pub fn focused(&self, id: Id) -> bool {
        self.focus == Some(id)
    }

    pub fn take_keys(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.keys)
    }

    pub fn take_chars(&mut self) -> Vec<char> {
        std::mem::take(&mut self.chars)
    }

    pub fn take_wheel(&mut self) -> f32 {
        std::mem::take(&mut self.wheel)
    }

    /// Updates the state from one window event. Returns true when a repaint is useful.
    pub fn on_event(&mut self, event: &UiEvent) -> bool {
        match *event {
            UiEvent::MouseMove { x, y } => {
                self.mouse = (x, y);
                self.hover = self.hit_at(x, y);
                true
            }
            UiEvent::MouseLeave => {
                self.hover = None;
                // Park the mouse point outside every rect (NaN fails every `contains` test);
                // otherwise the stale in-window coordinates would restore hover state on the
                // next repaint after the cursor has already left (stuck hover rectangle).
                self.mouse = (f32::NAN, f32::NAN);
                true
            }
            UiEvent::LeftDown { x, y } => {
                self.mouse = (x, y);
                self.pressed = self.hit_at(x, y);
                self.clicked = None;
                if let Some(id) = self.pressed {
                    self.focus = Some(id);
                }
                true
            }
            UiEvent::LeftUp { x, y } => {
                self.mouse = (x, y);
                let released = self.hit_at(x, y);
                self.clicked = None;
                if self.pressed.is_some() && self.pressed == released {
                    self.clicked = released;
                    self.click_frame = self.frame.wrapping_add(1);
                }
                self.pressed = None;
                true
            }
            UiEvent::DoubleClick { x, y } => {
                self.mouse = (x, y);
                self.clicked = self.hit_at(x, y);
                if self.clicked.is_some() {
                    self.click_frame = self.frame.wrapping_add(1);
                }
                true
            }
            UiEvent::RightUp { x, y } => {
                self.mouse = (x, y);
                self.right_clicked = self.hit_at(x, y);
                if self.right_clicked.is_some() {
                    self.right_click_frame = self.frame.wrapping_add(1);
                }
                true
            }
            UiEvent::Wheel { x, y, delta } => {
                self.mouse = (x, y);
                self.prepare_input();
                self.wheel += delta;
                self.input_frame = self.frame.wrapping_add(1);
                true
            }
            UiEvent::KeyDown { vk } => {
                self.prepare_input();
                self.keys.push(vk);
                self.input_frame = self.frame.wrapping_add(1);
                true
            }
            UiEvent::Char { ch } => {
                self.prepare_input();
                self.chars.push(ch);
                self.input_frame = self.frame.wrapping_add(1);
                true
            }
            UiEvent::FocusLost => {
                self.focus = None;
                true
            }
            _ => false,
        }
    }
}

/// Visual weight of a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Link,
}

/// Paints a button and registers its hit region. Returns true while hovered.
#[allow(clippy::too_many_arguments)]
pub fn button(
    p: &mut Painter,
    theme: &Theme,
    interaction: &mut Interaction,
    id: Id,
    rect: Rect,
    label: &str,
    kind: ButtonKind,
    rtl: bool,
) -> bool {
    interaction.register(id, rect);
    let hovered = interaction.hovered(id);
    let pressed = interaction.pressed(id);
    let radius = theme.radius_control;
    let (fill, border, text_color, weight) = match kind {
        ButtonKind::Primary => (
            if pressed {
                theme.accent.deep
            } else if hovered {
                theme.accent.hover
            } else {
                theme.accent.normal
            },
            theme.accent.normal,
            crate::color::Color::rgb(0x06120D),
            600,
        ),
        ButtonKind::Secondary => (
            if pressed {
                theme.palette.field
            } else if hovered {
                theme.palette.secondary_hover
            } else {
                theme.palette.secondary
            },
            theme.palette.border,
            theme.palette.text_primary,
            400,
        ),
        ButtonKind::Ghost => (
            if hovered {
                theme.palette.card_hover
            } else {
                crate::color::Color::TRANSPARENT
            },
            if hovered {
                theme.palette.border
            } else {
                crate::color::Color::TRANSPARENT
            },
            theme.palette.text_primary,
            400,
        ),
        ButtonKind::Link => (
            crate::color::Color::TRANSPARENT,
            crate::color::Color::TRANSPARENT,
            if hovered {
                theme.accent.hover
            } else {
                theme.accent.normal
            },
            400,
        ),
    };

    if fill.a > 0 {
        p.fill_round_rect(rect, radius, fill);
    }
    if border.a > 0 && kind != ButtonKind::Link {
        p.stroke_round_rect(rect, radius, border, 1.0);
    }
    let style = TextStyle::new(13.0, text_color)
        .weight(weight)
        .align(HAlign::Center)
        .valign(VAlign::Center)
        .rtl(rtl)
        .wrap(false);
    p.text(label, rect, &style);
    hovered
}

/// Paints a checkbox row (box + label) and registers the whole row as the hit region.
#[allow(clippy::too_many_arguments)]
pub fn checkbox(
    p: &mut Painter,
    theme: &Theme,
    interaction: &mut Interaction,
    id: Id,
    rect: Rect,
    checked: bool,
    label: &str,
    rtl: bool,
) -> bool {
    interaction.register(id, rect);
    let hovered = interaction.hovered(id);
    let box_size = 18.0;
    let box_x = if rtl { rect.right() - box_size } else { rect.x };
    let box_rect = Rect::new(
        box_x,
        rect.y + (rect.height - box_size) / 2.0,
        box_size,
        box_size,
    );
    let border = if checked || hovered {
        theme.accent.normal
    } else {
        theme.palette.border
    };
    if checked {
        p.fill_round_rect(box_rect, theme.radius_small, theme.accent.normal);
    } else {
        p.fill_round_rect(box_rect, theme.radius_small, theme.palette.field);
    }
    p.stroke_round_rect(box_rect, theme.radius_small, border, 1.2);
    if checked {
        let tick = [
            (box_rect.x + 3.5, box_rect.y + 9.0),
            (box_rect.x + 7.0, box_rect.y + 12.5),
            (box_rect.x + 14.0, box_rect.y + 4.5),
        ];
        p.polyline(&tick, crate::color::Color::rgb(0x06120D), 2.0);
    }
    let label_x = if rtl { rect.x } else { box_x + box_size + 9.0 };
    let label_rect = Rect::new(label_x, rect.y, rect.width - box_size - 9.0, rect.height);
    let style = TextStyle::new(13.0, theme.palette.text_primary)
        .align(HAlign::Start)
        .valign(VAlign::Center)
        .rtl(rtl)
        .wrap(false);
    p.text(label, label_rect, &style);
    hovered
}

/// Paints a combo box. Returns the chevron rectangle for the caller's dropdown.
#[allow(clippy::too_many_arguments)]
pub fn combo(
    p: &mut Painter,
    theme: &Theme,
    interaction: &mut Interaction,
    id: Id,
    rect: Rect,
    value: &str,
    open: bool,
    rtl: bool,
) -> Rect {
    interaction.register(id, rect);
    let hovered = interaction.hovered(id) || open;
    let radius = theme.radius_control;
    p.fill_round_rect(rect, radius, theme.palette.field);
    p.stroke_round_rect(
        rect,
        radius,
        if hovered {
            theme.accent.deep
        } else {
            theme.palette.border
        },
        1.0,
    );
    let chevron_size = 10.0;
    let chevron_rect = if rtl {
        Rect::new(rect.x + 12.0, rect.y, chevron_size, rect.height)
    } else {
        Rect::new(
            rect.right() - 12.0 - chevron_size,
            rect.y,
            chevron_size,
            rect.height,
        )
    };
    let points = icons::chevron_points(chevron_rect, Chevron::Down, 7.0);
    p.polyline(
        &points,
        if hovered {
            theme.accent.normal
        } else {
            theme.palette.text_muted
        },
        1.6,
    );
    let text_rect = if rtl {
        Rect::new(rect.x + 30.0, rect.y, rect.width - 42.0, rect.height)
    } else {
        Rect::new(rect.x + 12.0, rect.y, rect.width - 42.0, rect.height)
    };
    let style = TextStyle::new(13.0, theme.palette.text_primary)
        .align(HAlign::Start)
        .valign(VAlign::Center)
        .rtl(rtl)
        .wrap(false);
    p.text(value, text_rect, &style);
    chevron_rect
}

/// One row of an open combo dropdown. Returns true when it was clicked.
#[allow(clippy::too_many_arguments)]
pub fn combo_item(
    p: &mut Painter,
    theme: &Theme,
    interaction: &mut Interaction,
    id: Id,
    rect: Rect,
    label: &str,
    selected: bool,
    rtl: bool,
) -> bool {
    interaction.register(id, rect);
    let hovered = interaction.hovered(id);
    if selected {
        p.fill_round_rect(rect, theme.radius_small, theme.accent.deep);
    } else if hovered {
        p.fill_round_rect(rect, theme.radius_small, theme.palette.secondary_hover);
    }
    let style = TextStyle::new(13.0, theme.palette.text_primary)
        .align(HAlign::Start)
        .valign(VAlign::Center)
        .rtl(rtl)
        .wrap(false);
    let inner = Rect::new(rect.x + 10.0, rect.y, rect.width - 20.0, rect.height);
    p.text(label, inner, &style);
    interaction.was_clicked(id)
}

/// Paints a slider track and thumb over `rect`, returning the new value if the user dragged.
#[allow(clippy::too_many_arguments)]
pub fn slider(
    p: &mut Painter,
    theme: &Theme,
    interaction: &mut Interaction,
    id: Id,
    rect: Rect,
    value: f32,
    rtl: bool,
) -> Option<f32> {
    interaction.register(id, rect);
    let hovered = interaction.hovered(id);
    let track = Rect::new(rect.x, rect.y + rect.height / 2.0 - 2.5, rect.width, 5.0);
    p.fill_round_rect(track, 3.0, theme.palette.field);
    p.stroke_round_rect(track, 3.0, theme.palette.border, 1.0);
    let clamped = value.clamp(0.0, 1.0);
    let filled = if rtl {
        Rect::new(
            track.right() - track.width * clamped,
            track.y,
            track.width * clamped,
            track.height,
        )
    } else {
        Rect::new(track.x, track.y, track.width * clamped, track.height)
    };
    p.fill_round_rect(filled, 3.0, theme.accent.normal);
    let thumb_x = if rtl {
        track.right() - track.width * clamped
    } else {
        track.x + track.width * clamped
    };
    p.fill_ellipse(
        (thumb_x, track.y + track.height / 2.0),
        7.5,
        7.5,
        if hovered {
            theme.bright_gold
        } else {
            theme.gold
        },
    );
    if interaction.pressed(id) && rect.contains(interaction.mouse.0, interaction.mouse.1) {
        let fraction = if rtl {
            (track.right() - interaction.mouse.0) / track.width
        } else {
            (interaction.mouse.0 - track.x) / track.width
        };
        return Some(fraction.clamp(0.0, 1.0));
    }
    None
}

/// Paints a text field, returning nothing; the caller owns the buffer.
#[allow(clippy::too_many_arguments)]
pub fn text_field(
    p: &mut Painter,
    theme: &Theme,
    interaction: &mut Interaction,
    id: Id,
    rect: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
    rtl: bool,
) {
    interaction.register(id, rect);
    let radius = theme.radius_control;
    p.fill_round_rect(rect, radius, theme.palette.field);
    p.stroke_round_rect(
        rect,
        radius,
        if focused {
            theme.accent.normal
        } else {
            theme.palette.border
        },
        1.0,
    );
    let inner = Rect::new(rect.x + 9.0, rect.y, rect.width - 18.0, rect.height);
    let (shown, color) = if text.is_empty() {
        (placeholder, theme.palette.text_muted)
    } else {
        (text, theme.palette.text_primary)
    };
    let style = TextStyle::new(13.0, color)
        .align(HAlign::Start)
        .valign(VAlign::Center)
        .rtl(rtl)
        .wrap(false);
    p.text(shown, inner, &style);
    if focused {
        let measured = p.measure(shown, &style, inner.width);
        let caret_x = if rtl {
            inner.right() - measured.width.min(inner.width)
        } else {
            inner.x + measured.width.min(inner.width)
        };
        p.line(
            (caret_x, rect.y + 8.0),
            (caret_x, rect.bottom() - 8.0),
            theme.accent.normal,
            1.0,
        );
    }
}

/// Paints a card surface.
pub fn card(
    p: &mut Painter,
    theme: &Theme,
    rect: Rect,
    fill: crate::color::Color,
    border: crate::color::Color,
) {
    p.fill_round_rect(rect, theme.radius_card, fill);
    if border.a > 0 {
        p.stroke_round_rect(rect, theme.radius_card, border, 1.0);
    }
}

/// Places a square of `size` horizontally aligned inside `area`, vertically centred.
pub fn place_square(area: Rect, size: f32, align: HAlign) -> Rect {
    let x = match align {
        HAlign::Start => area.x,
        HAlign::Center => area.x + (area.width - size) / 2.0,
        HAlign::End => area.right() - size,
    };
    Rect::new(x, area.y + (area.height - size) / 2.0, size, size)
}

/// Small section header in gold capitals.
pub fn section_header(p: &mut Painter, theme: &Theme, rect: Rect, text: &str, rtl: bool) {
    let style = TextStyle::new(12.5, theme.gold)
        .weight(600)
        .align(HAlign::Start)
        .valign(VAlign::Center)
        .rtl(rtl)
        .wrap(false);
    p.text(text, rect, &style);
}

/// Thin rule with a diamond in the middle.
pub fn diamond_divider(p: &mut Painter, theme: &Theme, rect: Rect) {
    let cy = rect.y + rect.height / 2.0;
    let diamond_size = 7.0;
    let gap = 12.0;
    let cx = rect.x + rect.width / 2.0;
    p.line((rect.x, cy), (cx - gap, cy), theme.gold, 1.0);
    p.line((cx + gap, cy), (rect.right(), cy), theme.gold, 1.0);
    let points = icons::diamond_points(cx, cy, diamond_size);
    p.stroke_path(&icons::polygon_path(&points), theme.gold, 1.3);
}

/// Faint eight-point tessellation behind the schedule hero.
pub fn pattern_background(p: &mut Painter, theme: &Theme, rect: Rect, tile: f32, opacity: f32) {
    p.push_clip(rect);
    let color = theme.gold.alpha(opacity);
    let mut y = rect.y;
    while y < rect.bottom() {
        let mut x = rect.x;
        while x < rect.right() {
            for path in icons::pattern_paths(tile) {
                let moved: Vec<PathCommand> = path
                    .into_iter()
                    .map(|command| match command {
                        PathCommand::MoveTo(px, py) => PathCommand::MoveTo(px + x, py + y),
                        PathCommand::LineTo(px, py) => PathCommand::LineTo(px + x, py + y),
                        other => other,
                    })
                    .collect();
                p.stroke_path(&moved, color, 0.8);
            }
            x += tile;
        }
        y += tile;
    }
    p.pop_clip();
}

/// Decorative nested eight-point star (used in the hero and About artwork).
pub fn decorative_star(p: &mut Painter, theme: &Theme, rect: Rect, thickness: f32) {
    let size = rect.width.min(rect.height);
    let (cx, cy) = rect.center();
    for (path, scale) in icons::decorative_star_paths(cx, cy, size, thickness) {
        p.stroke_path(&path, theme.gold, thickness * scale);
    }
}

/// Star outline with a prayer glyph in its centre (the schedule hero).
pub fn prayer_star(p: &mut Painter, theme: &Theme, rect: Rect, glyph: Option<Glyph>) {
    let size = rect.width.min(rect.height);
    let (cx, cy) = rect.center();
    // Soft gold glow behind the star.
    p.fill_ellipse((cx, cy), size * 0.50, size * 0.50, theme.gold.alpha(0.06));
    for (path, scale) in icons::decorative_star_paths(cx, cy, size, 1.8) {
        p.stroke_path(&path, theme.gold, 1.8 * scale);
    }
    if let Some(glyph) = glyph {
        draw_glyph(p, glyph, (cx, cy), size * 0.42);
    }
}

/// Draws a prayer glyph centred at `center` with the given box size.
pub fn draw_glyph(p: &mut Painter, glyph: Glyph, center: (f32, f32), size: f32) {
    let color = glyph.color();
    if glyph.is_moon() {
        let path = icons::moon_path(center.0, center.1, size);
        p.fill_path(&path, color);
        return;
    }
    let local = icons::sun_glyph(size, glyph);
    let offset = (
        center.0 - size / 2.0 + local.center.0,
        center.1 - size / 2.0 + local.center.1,
    );
    let shifted = icons::SunGlyph {
        center: offset,
        ..local
    };
    for (from, to) in icons::ray_segments(&shifted) {
        p.line(from, to, color, shifted.stroke);
    }
    if shifted.horizon {
        p.line(
            (
                center.0 - size * 0.42,
                offset.1 + (shifted.horizon_y - local.center.1),
            ),
            (
                center.0 + size * 0.42,
                offset.1 + (shifted.horizon_y - local.center.1),
            ),
            color,
            shifted.stroke,
        );
    }
    p.fill_ellipse(offset, shifted.sun_radius, shifted.sun_radius, color);
}

/// Paints a small progress/indicator dot.
pub fn dot(p: &mut Painter, center: (f32, f32), radius: f32, color: crate::color::Color) {
    p.fill_ellipse(center, radius, radius, color);
}

/// Lays out a wrapped paragraph and returns its height.
pub fn paragraph(
    p: &mut Painter,
    rect: Rect,
    text: &str,
    size: f32,
    color: crate::color::Color,
    rtl: bool,
) -> f32 {
    let style = TextStyle::new(size, color).rtl(rtl).wrap(true);
    p.text(text, rect, &style).height
}

/// Measures a single line of text.
pub fn measure_line(p: &mut Painter, text: &str, size: f32, weight: u16) -> Size {
    let style = TextStyle::new(size, crate::color::Color::WHITE)
        .weight(weight)
        .wrap(false);
    p.measure(text, &style, 10_000.0)
}

/// A scrollable region helper: clamps the offset to the content and reports the bar rectangle.
pub fn scroll_offset(offset: f32, content_height: f32, viewport_height: f32) -> f32 {
    let max = (content_height - viewport_height).max(0.0);
    offset.clamp(0.0, max)
}

/// Draws a vertical scrollbar when the content does not fit.
pub fn scrollbar(
    p: &mut Painter,
    theme: &Theme,
    track: Rect,
    offset: f32,
    content_height: f32,
    viewport_height: f32,
) {
    if content_height <= viewport_height + 0.5 {
        return;
    }
    let ratio = viewport_height / content_height;
    let thumb_height = (track.height * ratio).max(24.0);
    let max_offset = content_height - viewport_height;
    let travel = track.height - thumb_height;
    let y = track.y
        + if max_offset > 0.0 {
            travel * (offset / max_offset)
        } else {
            0.0
        };
    p.fill_round_rect(
        Rect::new(track.x + 3.0, y, (track.width - 6.0).max(4.0), thumb_height),
        3.0,
        theme.palette.text_muted.alpha(0.5),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_offset_clamps_to_content() {
        assert_eq!(scroll_offset(-5.0, 100.0, 40.0), 0.0);
        assert_eq!(scroll_offset(30.0, 100.0, 40.0), 30.0);
        assert_eq!(scroll_offset(200.0, 100.0, 40.0), 60.0);
        assert_eq!(scroll_offset(10.0, 30.0, 40.0), 0.0);
    }

    #[test]
    fn interaction_click_requires_press_and_release_on_same_id() {
        let mut interaction = Interaction::default();
        interaction.register(Id::new("button"), Rect::new(0.0, 0.0, 100.0, 30.0));
        interaction.on_event(&UiEvent::LeftDown { x: 10.0, y: 10.0 });
        assert_eq!(interaction.pressed, Some(Id::new("button")));
        interaction.on_event(&UiEvent::LeftUp { x: 10.0, y: 10.0 });
        assert_eq!(interaction.clicked, Some(Id::new("button")));
    }

    #[test]
    fn interaction_release_outside_does_not_click() {
        let mut interaction = Interaction::default();
        interaction.register(Id::new("button"), Rect::new(0.0, 0.0, 100.0, 30.0));
        interaction.on_event(&UiEvent::LeftDown { x: 10.0, y: 10.0 });
        interaction.on_event(&UiEvent::LeftUp { x: 200.0, y: 10.0 });
        assert_eq!(interaction.clicked, None);
    }

    #[test]
    fn click_survives_exactly_one_paint_pass() {
        let mut interaction = Interaction::default();
        interaction.register(Id::new("button"), Rect::new(0.0, 0.0, 100.0, 30.0));
        interaction.on_event(&UiEvent::LeftDown { x: 10.0, y: 10.0 });
        interaction.on_event(&UiEvent::LeftUp { x: 10.0, y: 10.0 });
        interaction.begin_frame();
        assert!(interaction.was_clicked(Id::new("button")));
        interaction.begin_frame();
        assert!(!interaction.was_clicked(Id::new("button")));
    }

    #[test]
    fn unconsumed_keys_expire_after_one_paint_pass() {
        let mut interaction = Interaction::default();
        interaction.on_event(&UiEvent::KeyDown { vk: 0x41 });
        interaction.begin_frame();
        assert_eq!(interaction.take_keys(), vec![0x41]);
        interaction.on_event(&UiEvent::KeyDown { vk: 0x42 });
        interaction.begin_frame();
        interaction.begin_frame();
        assert!(interaction.take_keys().is_empty());
    }

    #[test]
    fn topmost_hit_region_wins() {
        let mut interaction = Interaction::default();
        interaction.register(Id::new("under"), Rect::new(0.0, 0.0, 100.0, 100.0));
        interaction.register(Id::new("over"), Rect::new(10.0, 10.0, 20.0, 20.0));
        assert_eq!(interaction.hit_at(15.0, 15.0), Some(Id::new("over")));
        assert_eq!(interaction.hit_at(50.0, 50.0), Some(Id::new("under")));
        assert_eq!(interaction.hit_at(200.0, 50.0), None);
    }
}
