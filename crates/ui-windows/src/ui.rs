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
                theme.gold.blend(crate::color::Color::BLACK, 0.18)
            } else if hovered {
                theme.bright_gold
            } else {
                theme.gold
            },
            theme.gold,
            theme.on_accent,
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
                theme.bright_gold
            } else {
                theme.gold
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
        theme.gold
    } else {
        theme.palette.border
    };
    if checked {
        p.fill_round_rect(box_rect, theme.radius_small, theme.gold);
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
        p.polyline(&tick, theme.on_accent, 2.0);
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

/// Left edge for a 14 px inline hint icon that follows a checkbox label.
/// The label is left-aligned after the box in LTR and right-aligned before it in RTL
/// (DirectWrite `LEADING` follows the paragraph direction), so the icon goes on the far side
/// of the text in each case.
pub fn checkbox_hint_x(p: &mut Painter, theme: &Theme, rect: Rect, label: &str, rtl: bool) -> f32 {
    let style = TextStyle::new(13.0, theme.palette.text_primary)
        .rtl(rtl)
        .wrap(false);
    let width = p.measure(label, &style, rect.width).width;
    if rtl {
        (rect.right() - 27.0 - width - 8.0 - 14.0).max(rect.x)
    } else {
        (rect.x + 27.0 + width + 8.0).min(rect.right() - 14.0)
    }
}

/// Wraps a technical left-to-right run (a date, coordinates, a file name) in a Unicode LTR
/// isolate, so it keeps its internal order inside a right-to-left sentence.
pub fn isolate_ltr(text: &str) -> String {
    format!("\u{2066}{text}\u{2069}")
}

/// Wraps arbitrary text in a first-strong isolate: Arabic keeps its RTL order while
/// Latin/digits keep theirs (used for editable fields in RTL).
pub fn isolate_auto(text: &str) -> String {
    format!("\u{2068}{text}\u{2069}")
}

/// Compact checkbox for dense horizontal rows (for example the per-prayer alert and sound
/// switches): a 16 px box and an 11 px label. Returns hover state like [`checkbox`].
#[allow(clippy::too_many_arguments)]
pub fn checkbox_compact(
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
    let box_size = 16.0;
    let box_x = if rtl { rect.right() - box_size } else { rect.x };
    let box_rect = Rect::new(
        box_x,
        rect.y + (rect.height - box_size) / 2.0,
        box_size,
        box_size,
    );
    let border = if checked || hovered {
        theme.gold
    } else {
        theme.palette.border
    };
    if checked {
        p.fill_round_rect(box_rect, theme.radius_small, theme.gold);
    } else {
        p.fill_round_rect(box_rect, theme.radius_small, theme.palette.field);
    }
    p.stroke_round_rect(box_rect, theme.radius_small, border, 1.0);
    if checked {
        let tick = [
            (box_rect.x + 3.0, box_rect.y + 8.0),
            (box_rect.x + 6.5, box_rect.y + 11.0),
            (box_rect.x + 12.0, box_rect.y + 4.0),
        ];
        p.polyline(&tick, theme.on_accent, 1.8);
    }
    let label_x = if rtl { rect.x } else { box_x + box_size + 5.0 };
    let label_rect = Rect::new(label_x, rect.y, rect.width - box_size - 5.0, rect.height);
    p.text(
        label,
        label_rect,
        &TextStyle::new(11.0, theme.palette.text_primary)
            .align(HAlign::Start)
            .valign(VAlign::Center)
            .rtl(rtl)
            .wrap(false),
    );
    hovered
}

/// Paints a radio row (ring + label) and registers the whole row as the hit region.
#[allow(clippy::too_many_arguments)]
pub fn radio(
    p: &mut Painter,
    theme: &Theme,
    interaction: &mut Interaction,
    id: Id,
    rect: Rect,
    selected: bool,
    label: &str,
    rtl: bool,
) -> bool {
    interaction.register(id, rect);
    let hovered = interaction.hovered(id);
    let center = (
        if rtl {
            rect.right() - 9.0
        } else {
            rect.x + 9.0
        },
        rect.y + rect.height / 2.0,
    );
    p.stroke_ellipse(
        center,
        8.0,
        8.0,
        if selected || hovered {
            theme.gold
        } else {
            theme.palette.border
        },
        1.2,
    );
    if selected {
        p.fill_ellipse(center, 4.0, 4.0, theme.gold);
    }
    let style = TextStyle::new(13.0, theme.palette.text_primary)
        .align(HAlign::Start)
        .valign(VAlign::Center)
        .rtl(rtl)
        .wrap(false);
    let text_rect = if rtl {
        Rect::new(rect.x, rect.y, rect.width - 26.0, rect.height)
    } else {
        Rect::new(rect.x + 26.0, rect.y, rect.width - 26.0, rect.height)
    };
    p.text(label, text_rect, &style);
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
            theme.gold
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
            theme.gold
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

/// One row of an open combo dropdown. `clip` is the visible list area: only the part of the row
/// inside it is clickable, so rows scrolled out of view cannot swallow clicks. Returns true when
/// it was clicked.
#[allow(clippy::too_many_arguments)]
pub fn combo_item(
    p: &mut Painter,
    theme: &Theme,
    interaction: &mut Interaction,
    id: Id,
    rect: Rect,
    clip: Rect,
    label: &str,
    selected: bool,
    rtl: bool,
) -> bool {
    let Some(visible) = rect.intersect(clip) else {
        return false;
    };
    interaction.register(id, visible);
    let hovered = interaction.hovered(id);
    if selected {
        p.fill_round_rect(rect, theme.radius_small, theme.selected_fill);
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
    p.fill_round_rect(filled, 3.0, theme.gold);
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
            theme.gold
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
    let shown = if rtl {
        isolate_auto(shown)
    } else {
        shown.to_string()
    };
    let style = TextStyle::new(13.0, color)
        .align(HAlign::Start)
        .valign(VAlign::Center)
        .rtl(rtl)
        .wrap(false);
    p.text(&shown, inner, &style);
    if focused {
        let measured = p.measure(&shown, &style, inner.width);
        let caret_x = if rtl {
            inner.right() - measured.width.min(inner.width)
        } else {
            inner.x + measured.width.min(inner.width)
        };
        p.line(
            (caret_x, rect.y + 8.0),
            (caret_x, rect.bottom() - 8.0),
            theme.gold,
            1.0,
        );
    }
}

/// Paints a card surface. Returns false when cards are turned off in Appearance, in which case
/// nothing is drawn and the patterned background shows through.
pub fn card(
    p: &mut Painter,
    theme: &Theme,
    rect: Rect,
    fill: crate::color::Color,
    border: crate::color::Color,
) -> bool {
    if !theme.show_cards {
        return false;
    }
    p.fill_round_rect(rect, theme.radius_card, fill);
    if border.a > 0 {
        p.stroke_round_rect(rect, theme.radius_card, border, 1.0);
    }
    true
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

/// Faint eight-point tessellation behind the schedule hero and across the app background.
/// All tiles are stroked as one geometry so full-window backgrounds stay cheap to paint.
pub fn pattern_background(p: &mut Painter, theme: &Theme, rect: Rect, tile: f32, opacity: f32) {
    if rect.width <= 0.0 || rect.height <= 0.0 || tile <= 0.0 {
        return;
    }
    p.push_clip(rect);
    // Dark accent lines need a touch more opacity on light surfaces to read as a subtle pattern.
    let opacity = if theme.is_light() {
        opacity * 1.3
    } else {
        opacity
    };
    let color = theme.gold.alpha(opacity);
    // The tile geometry is identical for every tile: build it once instead of per tile
    // (the pattern repaints with the whole window every second, so this used to re-run
    // thousands of trig calls and allocations per frame).
    let tile_paths = icons::pattern_paths(tile);
    let per_tile: usize = tile_paths.iter().map(Vec::len).sum();
    let columns = (rect.width / tile).ceil().max(1.0) as usize;
    let rows = (rect.height / tile).ceil().max(1.0) as usize;
    let mut combined: Vec<PathCommand> = Vec::with_capacity(rows * columns * per_tile);
    let mut y = rect.y;
    while y < rect.bottom() {
        let mut x = rect.x;
        while x < rect.right() {
            for path in &tile_paths {
                for command in path {
                    combined.push(match *command {
                        PathCommand::MoveTo(px, py) => PathCommand::MoveTo(px + x, py + y),
                        PathCommand::LineTo(px, py) => PathCommand::LineTo(px + x, py + y),
                        PathCommand::Arc {
                            rx,
                            ry,
                            sweep_clockwise,
                            large_arc,
                            end,
                        } => PathCommand::Arc {
                            rx,
                            ry,
                            sweep_clockwise,
                            large_arc,
                            end: (end.0 + x, end.1 + y),
                        },
                        PathCommand::Close => PathCommand::Close,
                    });
                }
            }
            x += tile;
        }
        y += tile;
    }
    p.stroke_path(&combined, color, 0.8);
    p.pop_clip();
}

/// Standard background pattern drawn behind the app content. It follows the chosen accent
/// colour and stays subtle so text and controls remain readable when cards are turned off.
pub fn app_background(p: &mut Painter, theme: &Theme, rect: Rect) {
    pattern_background(p, theme, rect, 64.0, 0.07);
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
        draw_glyph_themed(p, theme, glyph, (cx, cy), size * 0.42);
    }
}

/// Draws a prayer glyph centred at `center` with the given box size.
pub fn draw_glyph(p: &mut Painter, glyph: Glyph, center: (f32, f32), size: f32) {
    draw_glyph_colored(p, glyph, glyph.color(), center, size);
}

/// Theme-aware glyph: darkens the fixed warm glyph palette on light surfaces so icons stay
/// legible against white/ivory cards, while dark themes keep the original warm colours.
pub fn draw_glyph_themed(
    p: &mut Painter,
    theme: &Theme,
    glyph: Glyph,
    center: (f32, f32),
    size: f32,
) {
    let color = if theme.is_light() {
        glyph.color().blend(crate::color::Color::BLACK, 0.30)
    } else {
        glyph.color()
    };
    draw_glyph_colored(p, glyph, color, center, size);
}

fn draw_glyph_colored(
    p: &mut Painter,
    glyph: Glyph,
    color: crate::color::Color,
    center: (f32, f32),
    size: f32,
) {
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

/// Preferred tooltip width for hint explanations.
pub const HINT_TOOLTIP_WIDTH: f32 = 300.0;

struct HintTip {
    anchor: Rect,
    text: String,
}

/// Deferred tooltip layer for hint icons: each icon queues its explanation while the page
/// paints, and the tooltips are drawn last so later widgets cannot cover them.
#[derive(Default)]
pub struct Hints {
    tips: Vec<HintTip>,
}

impl Hints {
    /// Starts a paint pass (forgets the previous frame's tooltips).
    pub fn begin(&mut self) {
        self.tips.clear();
    }

    /// Draws a small circled `?` at the reading start of `row` and queues `text` while the icon
    /// is hovered or focused (a click pins it until focus moves elsewhere).
    #[allow(clippy::too_many_arguments)]
    pub fn icon(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        interaction: &mut Interaction,
        id: Id,
        row: Rect,
        text: &str,
        rtl: bool,
    ) {
        self.marked(p, theme, interaction, id, row, text, "?", rtl);
    }

    /// Same affordance as [`Hints::icon`] with a `!` marker, for notices (licenses, warnings).
    #[allow(clippy::too_many_arguments)]
    pub fn alert(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        interaction: &mut Interaction,
        id: Id,
        row: Rect,
        text: &str,
        rtl: bool,
    ) {
        self.marked(p, theme, interaction, id, row, text, "!", rtl);
    }

    #[allow(clippy::too_many_arguments)]
    fn marked(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        interaction: &mut Interaction,
        id: Id,
        row: Rect,
        text: &str,
        marker: &str,
        rtl: bool,
    ) {
        let size = 14.0_f32.min(row.height.max(10.0));
        let icon = Rect::new(
            if rtl { row.right() - size } else { row.x },
            row.y + (row.height - size) / 2.0,
            size,
            size,
        );
        interaction.register(id, icon);
        let active = interaction.hovered(id) || interaction.focused(id);
        let color = if active {
            theme.gold
        } else {
            theme.palette.text_muted
        };
        let center = icon.center();
        p.stroke_ellipse(center, size / 2.0, size / 2.0, color, 1.0);
        p.text(
            marker,
            icon,
            &TextStyle::new(9.5, color)
                .weight(600)
                .align(HAlign::Center)
                .valign(VAlign::Center)
                .wrap(false),
        );
        if active {
            self.tips.push(HintTip {
                anchor: icon,
                text: text.to_string(),
            });
        }
    }

    /// Draws the queued tooltips; `bounds` is the window (or page) area they must stay inside.
    pub fn paint(&self, p: &mut Painter, theme: &Theme, bounds: Rect, rtl: bool) {
        let style = TextStyle::new(11.5, theme.palette.text_secondary)
            .rtl(rtl)
            .wrap(true);
        for tip in &self.tips {
            let width = HINT_TOOLTIP_WIDTH.min((bounds.width - 12.0).max(60.0));
            let text_width = (width - 16.0).max(1.0);
            let text_height = p.measure(&tip.text, &style, text_width).height;
            let size = Size::new(width, text_height + 16.0);
            let rect = hint_tooltip_rect(tip.anchor, bounds, size, rtl);
            p.fill_round_rect(rect, theme.radius_small, theme.palette.card);
            p.stroke_round_rect(rect, theme.radius_small, theme.palette.border, 1.0);
            p.text(
                &tip.text,
                Rect::new(
                    rect.x + 8.0,
                    rect.y + 8.0,
                    (rect.width - 16.0).max(1.0),
                    (rect.height - 16.0).max(1.0),
                ),
                &style,
            );
        }
    }
}

/// Places a tooltip under its icon, flips it above when there is no room below, and keeps it
/// horizontally inside `bounds`.
pub fn hint_tooltip_rect(anchor: Rect, bounds: Rect, size: Size, rtl: bool) -> Rect {
    let x = if rtl {
        anchor.right() - size.width
    } else {
        anchor.x
    };
    let max_x = (bounds.right() - size.width - 6.0).max(bounds.x + 6.0);
    let x = x.clamp(bounds.x + 6.0, max_x);
    let mut y = anchor.bottom() + 4.0;
    if y + size.height > bounds.bottom() - 6.0 {
        y = anchor.y - size.height - 4.0;
    }
    let max_y = (bounds.bottom() - size.height - 6.0).max(bounds.y + 6.0);
    let y = y.clamp(bounds.y + 6.0, max_y);
    Rect::new(x, y, size.width, size.height)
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

    #[test]
    fn hint_tooltip_flips_above_and_stays_inside_bounds() {
        let bounds = Rect::new(0.0, 0.0, 400.0, 200.0);
        let size = Size::new(300.0, 60.0);
        // Near the bottom edge the tooltip flips above its icon.
        let low = hint_tooltip_rect(Rect::new(10.0, 180.0, 18.0, 18.0), bounds, size, false);
        assert!(low.bottom() <= bounds.bottom());
        assert!(low.y + low.height <= 180.0);
        // Near the right edge it slides left to stay visible.
        let edge = hint_tooltip_rect(Rect::new(390.0, 10.0, 18.0, 18.0), bounds, size, false);
        assert!(edge.right() <= bounds.right());
        assert_eq!(edge.y, 32.0);
        // RTL anchors the tooltip to the icon's right edge.
        let rtl = hint_tooltip_rect(Rect::new(370.0, 10.0, 18.0, 18.0), bounds, size, true);
        assert_eq!(rtl.right(), 388.0);
        // A tooltip taller than the bounds is clamped to the top edge, never negative.
        let tall = hint_tooltip_rect(
            Rect::new(10.0, 100.0, 18.0, 18.0),
            bounds,
            Size::new(300.0, 260.0),
            false,
        );
        assert_eq!(tall.y, 6.0);
    }
}
