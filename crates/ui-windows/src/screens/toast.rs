//! Notification toast: bottom-right layered card with the prayer glyph, title and body.
//! Ported from `NotificationWindow.xaml`.

use std::time::{Duration, Instant};

use crate::color::Color;
use crate::geometry::{HAlign, Rect};
use crate::icons::Glyph;
use crate::painter::{Painter, TextStyle};
use crate::shared::{SharedUi, UiAction, WindowKind};
use crate::ui::{self, Interaction};
use crate::window::{Screen, UiEvent};

pub const AUTO_HIDE: Duration = Duration::from_secs(25);
pub const TOAST_WIDTH: f32 = 400.0;
pub const TOAST_HEIGHT: f32 = 120.0;

/// One notification. Recreated for every notification, so the text is fixed at creation.
pub struct ToastScreen {
    interaction: Interaction,
    title: String,
    body: String,
    glyph: Option<Glyph>,
    created: Instant,
}

impl ToastScreen {
    pub fn new(title: impl Into<String>, body: impl Into<String>, glyph: Option<Glyph>) -> Self {
        Self {
            interaction: Interaction::default(),
            title: title.into(),
            body: body.into(),
            glyph,
            created: Instant::now(),
        }
    }

    pub fn expired(&self) -> bool {
        self.created.elapsed() >= AUTO_HIDE
    }
}

impl Screen for ToastScreen {
    fn paint(&mut self, p: &mut Painter, shared: &SharedUi) -> Vec<UiAction> {
        let theme = shared.snapshot.theme();
        let rtl = shared.rtl();
        let full = Rect::from_size(p.size());
        p.clear(Color::TRANSPARENT);
        self.interaction.begin_frame();
        self.interaction.register(ui::Id::new("toast"), full);

        // Soft shadow: stacked translucent rounded rectangles.
        for step in (1..=4).rev() {
            let grow = step as f32 * 2.0;
            let shadow = Rect::new(
                full.x + 12.0 - grow,
                full.y + grow,
                full.width - 24.0 + grow * 2.0,
                full.height - 12.0 - grow,
            );
            p.fill_round_rect(shadow, theme.radius_card + grow, Color::BLACK.alpha(0.05));
        }

        let card = Rect::new(full.x + 12.0, full.y, full.width - 24.0, full.height - 12.0);
        p.fill_round_rect(card, theme.radius_card, theme.palette.card);
        p.stroke_round_rect(card, theme.radius_card, theme.gold, 1.0);

        let strip_width = 5.0;
        let strip = if rtl {
            Rect::new(
                card.right() - strip_width,
                card.y + 1.0,
                strip_width,
                card.height - 2.0,
            )
        } else {
            Rect::new(card.x + 1.0, card.y + 1.0, strip_width, card.height - 2.0)
        };
        p.fill_rect(strip, theme.accent.normal);

        let badge_size = 56.0;
        let badge_x = if rtl {
            card.right() - 18.0 - badge_size
        } else {
            card.x + 18.0
        };
        let badge = Rect::new(
            badge_x,
            card.y + (card.height - badge_size) / 2.0,
            badge_size,
            badge_size,
        );
        ui::decorative_star(p, &theme, badge, 1.4);
        match self.glyph {
            Some(glyph) => ui::draw_glyph(p, glyph, badge.center(), badge_size * 0.42),
            None => {
                let points = crate::icons::star_points(
                    badge.center().0,
                    badge.center().1,
                    badge_size * 0.22,
                    22.5,
                );
                p.fill_polygon(&points, theme.gold);
            }
        }

        let content_x = if rtl {
            card.x + 40.0
        } else {
            badge.right() + 16.0
        };
        let content_width = if rtl {
            badge.x - 16.0 - content_x
        } else {
            card.right() - 40.0 - content_x
        };
        let title_style = TextStyle::new(15.0, theme.palette.text_primary)
            .weight(600)
            .align(HAlign::Start)
            .wrap(true)
            .rtl(rtl);
        let title_height = p
            .text(
                &self.title,
                Rect::new(content_x, card.y + 20.0, content_width, 40.0),
                &title_style,
            )
            .height
            .max(19.0);
        let body_style = TextStyle::new(13.0, theme.palette.text_secondary)
            .align(HAlign::Start)
            .wrap(true)
            .rtl(rtl);
        p.text(
            &self.body,
            Rect::new(
                content_x,
                card.y + 24.0 + title_height,
                content_width,
                card.height - 30.0 - title_height,
            ),
            &body_style,
        );

        // Close glyph, top trailing corner.
        let close_center = if rtl {
            (card.x + 22.0, card.y + 22.0)
        } else {
            (card.right() - 22.0, card.y + 22.0)
        };
        let glyph_color = theme.palette.text_muted;
        p.line(
            (close_center.0 - 5.0, close_center.1 - 5.0),
            (close_center.0 + 5.0, close_center.1 + 5.0),
            glyph_color,
            1.4,
        );
        p.line(
            (close_center.0 + 5.0, close_center.1 - 5.0),
            (close_center.0 - 5.0, close_center.1 + 5.0),
            glyph_color,
            1.4,
        );

        let mut actions = Vec::new();
        if self.expired() {
            actions.push(UiAction::Close(WindowKind::Toast));
        }
        actions
    }

    fn event(&mut self, event: &UiEvent, _shared: &SharedUi) -> Vec<UiAction> {
        self.interaction.on_event(event);
        let mut actions = Vec::new();
        match event {
            UiEvent::LeftUp { .. } | UiEvent::DoubleClick { .. } => {
                actions.push(UiAction::Close(WindowKind::Toast))
            }
            UiEvent::Timer { .. } if self.expired() => {
                actions.push(UiAction::Close(WindowKind::Toast))
            }
            UiEvent::KeyDown { vk } if *vk == 0x1B => {
                actions.push(UiAction::Close(WindowKind::Toast))
            }
            UiEvent::Message { msg, .. } if *msg == 0x0010 => {
                actions.push(UiAction::Close(WindowKind::Toast))
            }
            _ => {}
        }
        actions
    }

    fn close_behavior(&self) -> crate::window::CloseBehavior {
        crate::window::CloseBehavior::Destroy
    }

    fn timer_ms(&self) -> Option<u32> {
        Some(1000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_toast_is_not_expired() {
        let toast = ToastScreen::new("Title", "Body", None);
        assert!(!toast.expired());
        assert_eq!(AUTO_HIDE, Duration::from_secs(25));
    }
}
