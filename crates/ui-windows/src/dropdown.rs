//! Scrollable dropdown list shared by the Settings and Onboarding screens.

use crate::geometry::{Insets, Rect};
use crate::painter::Painter;
use crate::theme::Theme;
use crate::ui::{self, Id, Interaction};

/// Height of one option row.
pub const ITEM_HEIGHT: f32 = 30.0;
/// Inner padding of the list surface.
const PADDING: f32 = 2.0;
/// Width of the visible scrollbar inside a list taller than its surface.
const SCROLLBAR_WIDTH: f32 = 8.0;
/// Pixels scrolled per wheel notch.
pub const WHEEL_STEP: f32 = 48.0;

/// Places a dropdown list inside `bounds`, opening below the field when it fits, otherwise above
/// it, and when neither side has enough room, on the roomier side capped to the available space
/// so the list scrolls instead of spilling over the footer or off the window.
pub fn surface(field: Rect, content_height: f32, bounds: Rect) -> Rect {
    let gap = 4.0;
    let below = (bounds.bottom() - field.bottom() - gap).max(0.0);
    let above = (field.y - bounds.y - gap).max(0.0);
    let (y, available) = if content_height <= below {
        (field.bottom() + gap, below)
    } else if content_height <= above {
        (field.y - gap - content_height, content_height)
    } else if below >= above {
        (field.bottom() + gap, below)
    } else {
        (field.y - gap - above, above)
    };
    Rect::new(
        field.x,
        y,
        field.width,
        content_height.min(available).max(0.0),
    )
}

/// State of one open dropdown list: the field it hangs from, the options and the scroll offset.
#[derive(Clone, Debug)]
pub struct DropdownList {
    pub field: Rect,
    /// Last painted list rectangle (the list may open upwards and be capped to the room it has).
    pub surface: Rect,
    pub options: Vec<String>,
    pub selected: usize,
    /// Vertical scroll offset in pixels for lists taller than the painted surface.
    pub scroll: f32,
    /// Whether the next paint should scroll the selected option into view.
    pub reveal_selected: bool,
}

impl DropdownList {
    pub fn new(field: Rect, options: Vec<String>, selected: usize) -> Self {
        Self {
            field,
            surface: field,
            options,
            selected,
            scroll: 0.0,
            reveal_selected: true,
        }
    }

    pub fn content_height(&self) -> f32 {
        self.options.len() as f32 * ITEM_HEIGHT
    }

    pub fn inner_height(&self) -> f32 {
        (self.surface.height - PADDING * 2.0).max(0.0)
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_height() - self.inner_height()).max(0.0)
    }

    pub fn reveal_selected(&mut self) {
        if !self.reveal_selected {
            return;
        }
        self.reveal_selected = false;
        let max_scroll = self.max_scroll();
        if max_scroll <= 0.0 {
            return;
        }
        let index = self.selected.min(self.options.len().saturating_sub(1));
        let top = index as f32 * ITEM_HEIGHT;
        let bottom = top + ITEM_HEIGHT;
        if top < self.scroll {
            self.scroll = top;
        } else if bottom > self.scroll + self.inner_height() {
            self.scroll = bottom - self.inner_height();
        }
        self.scroll = self.scroll.clamp(0.0, max_scroll);
    }

    /// Applies one wheel burst (in notches) to the list, clamped to its content.
    pub fn scroll_wheel(&mut self, delta: f32) {
        let max_scroll = self.max_scroll();
        if max_scroll > 0.0 {
            self.scroll = (self.scroll - delta * WHEEL_STEP).clamp(0.0, max_scroll);
        }
    }

    /// Lays the list out inside `bounds`, reveals the selected option and clamps the scroll.
    pub fn layout(&mut self, bounds: Rect) {
        self.surface = surface(self.field, self.content_height(), bounds);
        self.reveal_selected();
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    /// Paints the list and returns the option clicked this frame, if any.
    pub fn paint(
        &mut self,
        p: &mut Painter,
        theme: &Theme,
        interaction: &mut Interaction,
        rtl: bool,
    ) -> Option<usize> {
        let content_height = self.content_height();
        let inner = self.surface.inset(Insets::all(PADDING));
        let max_scroll = self.max_scroll();
        let scrollable = max_scroll > 0.0;
        let gutter = if scrollable {
            SCROLLBAR_WIDTH + 4.0
        } else {
            0.0
        };
        let track = Rect::new(
            if rtl {
                inner.x
            } else {
                inner.right() - SCROLLBAR_WIDTH
            },
            inner.y,
            SCROLLBAR_WIDTH,
            inner.height,
        );
        let thumb_height = if scrollable && content_height > 0.0 {
            (inner.height * inner.height / content_height)
                .clamp(24.0_f32.min(inner.height), inner.height)
        } else {
            0.0
        };
        let travel = (track.height - thumb_height).max(0.0);
        let scrollbar_id = Id::new("dropdown-scrollbar");
        if scrollable && travel > 0.0 && interaction.pressed(scrollbar_id) {
            let (_, mouse_y) = interaction.mouse;
            let position = (mouse_y - track.y - thumb_height / 2.0).clamp(0.0, travel);
            self.scroll = (position / travel) * max_scroll;
        }

        p.fill_round_rect(self.surface, theme.radius_control, theme.palette.card);
        p.stroke_round_rect(
            self.surface,
            theme.radius_control,
            theme.palette.border,
            1.0,
        );

        let mut chosen = None;
        if inner.height > 0.0 && inner.width > 0.0 {
            p.push_clip(inner);
            for (index, option) in self.options.iter().enumerate() {
                let top = inner.y + index as f32 * ITEM_HEIGHT - self.scroll;
                if top + ITEM_HEIGHT <= inner.y || top >= inner.bottom() {
                    continue;
                }
                let rect = Rect::new(
                    if rtl { inner.x + gutter } else { inner.x },
                    top,
                    (inner.width - gutter).max(0.0),
                    ITEM_HEIGHT,
                );
                if ui::combo_item(
                    p,
                    theme,
                    interaction,
                    Id::index("dropdown-item", index),
                    rect,
                    inner,
                    option,
                    index == self.selected,
                    rtl,
                ) {
                    chosen = Some(index);
                }
            }
            p.pop_clip();
        }

        if scrollable && inner.height > 0.0 {
            interaction.register(scrollbar_id, track);
            let dragging = interaction.pressed(scrollbar_id);
            p.fill_round_rect(track, 4.0, theme.palette.secondary);
            let thumb_y = if max_scroll > 0.0 {
                track.y + travel * (self.scroll / max_scroll)
            } else {
                track.y
            };
            p.fill_round_rect(
                Rect::new(
                    track.x + 2.0,
                    thumb_y,
                    (track.width - 4.0).max(0.0),
                    thumb_height,
                ),
                3.0,
                if dragging || interaction.hovered(scrollbar_id) {
                    theme.gold
                } else {
                    theme.palette.border
                },
            );
        }

        chosen
    }
}
