//! About window and the reusable About content used by the Settings "About" page.
//! Ported from `AboutWindow.xaml` / `AboutContent.xaml`.

use crate::geometry::{HAlign, Insets, Rect, VAlign};
use crate::painter::{Painter, TextStyle};
use crate::shared::{SharedUi, UiAction, WindowKind};
use crate::theme::Theme;
use crate::ui::{self, ButtonKind, Id, Interaction};
use crate::window::{Screen, UiEvent};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB_URL: &str = "https://github.com/";

/// Draws the About content (star artwork + name, version, description, links).
/// Returns the requested actions and the height the content actually used, so the hosting page
/// only scrolls when the content genuinely does not fit.
pub fn paint_about_content(
    p: &mut Painter,
    theme: &Theme,
    shared: &SharedUi,
    rect: Rect,
    rtl: bool,
    interaction: Option<&mut Interaction>,
) -> (Vec<UiAction>, f32) {
    let mut actions = Vec::new();
    let mut interaction = interaction;
    let mut column = crate::geometry::Column::new(rect, rtl);

    let artwork_height = 150.0f32.min(rect.height * 0.35);
    let artwork = column.row(artwork_height);
    let star_size = artwork_height.min(artwork.width);
    let star_rect = ui::place_square(artwork, star_size, HAlign::Center);
    ui::pattern_background(p, theme, star_rect, 42.0, 0.10);
    ui::decorative_star(p, theme, star_rect, 1.4);

    let title = column.row_gap(10.0, 38.0);
    let title_style = TextStyle::new(28.0, theme.gold)
        .weight(700)
        .align(HAlign::Center)
        .valign(VAlign::Center)
        .rtl(rtl)
        .wrap(false);
    p.text(&shared.text("AboutAppName"), title, &title_style);

    let version = column.row(20.0);
    let version_style = TextStyle::new(13.0, theme.palette.text_muted)
        .align(HAlign::Center)
        .valign(VAlign::Center)
        .rtl(rtl)
        .wrap(false);
    p.text(
        &shared.format("VersionLabel", &[APP_VERSION]),
        version,
        &version_style,
    );

    let divider = column.row_gap(8.0, 12.0);
    ui::diamond_divider(p, theme, divider);

    for key in [
        "AboutDescription",
        "MadeForCommunity",
        "ConfirmWithAuthority",
    ] {
        let text = shared.text(key);
        let style = TextStyle::new(13.0, theme.palette.text_secondary)
            .align(HAlign::Start)
            .rtl(rtl);
        let measured = p.measure(&text, &style, rect.width);
        let row = column.row_gap(10.0, measured.height.max(18.0));
        p.text(&text, row, &style);
    }

    let buttons = column.row_gap(14.0, 34.0);
    let button_width = 110.0;
    let mut x = if rtl {
        buttons.right() - button_width
    } else {
        buttons.x
    };
    for (index, (id, label)) in [
        (Id::new("github"), shared.text("GitHub")),
        (Id::new("credits"), shared.text("Credits")),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::new(x, buttons.y, button_width, buttons.height);
        if let Some(interaction) = interaction.as_deref_mut() {
            ui::button(
                p,
                theme,
                interaction,
                id,
                rect,
                &label,
                ButtonKind::Secondary,
                rtl,
            );
            if interaction.was_clicked(id) {
                actions.push(if index == 0 {
                    UiAction::OpenLink(GITHUB_URL.to_string())
                } else {
                    UiAction::OpenCredits
                });
            }
        }
        x += if rtl {
            -(button_width + 8.0)
        } else {
            button_width + 8.0
        };
    }
    let used_height = (rect.height - column.remaining().height).max(0.0);
    (actions, used_height)
}

/// Paints the modal Credits dialog (dim backdrop + centred card) over `full` and registers a
/// full-window dismiss hit region.
pub fn paint_credits_modal(
    p: &mut Painter,
    theme: &Theme,
    shared: &SharedUi,
    full: Rect,
    rtl: bool,
    interaction: &mut Interaction,
) {
    p.fill_rect(full, crate::color::Color::new(0, 0, 0, 150));
    let body = shared.text("CreditsBody");
    let body_style = TextStyle::new(12.5, theme.palette.text_secondary).rtl(rtl);
    let width = (full.width - 48.0).clamp(280.0, 560.0);
    let text_width = width - 44.0;
    let measured = p.measure(&body, &body_style, text_width);
    let height = (76.0 + measured.height.max(24.0)).min(full.height - 32.0);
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
        &shared.text("CreditsTitle"),
        Rect::new(panel.x + 22.0, panel.y + 16.0, panel.width - 44.0, 24.0),
        &title_style,
    );
    p.fill_rect(
        Rect::new(panel.x + 22.0, panel.y + 46.0, panel.width - 44.0, 1.0),
        theme.palette.border,
    );
    p.text(
        &body,
        Rect::new(
            panel.x + 22.0,
            panel.y + 58.0,
            text_width,
            (height - 72.0).max(20.0),
        ),
        &body_style,
    );
    interaction.register(Id::new("credits_dismiss"), full);
}

/// Stand-alone About window.
pub struct AboutScreen {
    interaction: Interaction,
    credits_open: bool,
}

impl Default for AboutScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl AboutScreen {
    pub fn new() -> Self {
        Self {
            interaction: Interaction::default(),
            credits_open: false,
        }
    }
}

impl Screen for AboutScreen {
    fn paint(&mut self, p: &mut Painter, shared: &SharedUi) -> Vec<UiAction> {
        let theme = shared.snapshot.theme();
        let rtl = shared.rtl();
        let full = Rect::from_size(p.size());
        p.clear(theme.palette.sidebar);
        ui::app_background(p, &theme, full);
        self.interaction.begin_frame();

        let card = full.inset(Insets::all(10.0));
        if ui::card(p, &theme, card, theme.palette.card, theme.gold) {
            ui::pattern_background(p, &theme, card, 56.0, 0.08);
        }

        let inner = card.inset(Insets::symmetric(28.0, 24.0));
        if self.credits_open {
            // The modal owns all input while open: paint the page content without hit regions,
            // then the dialog on top. Clicking anywhere, Esc or Enter dismisses it.
            if self.interaction.was_clicked(Id::new("credits_dismiss")) {
                self.credits_open = false;
            } else {
                let _ = paint_about_content(p, &theme, shared, inner, rtl, None);
                paint_credits_modal(p, &theme, shared, full, rtl, &mut self.interaction);
                return Vec::new();
            }
        }
        let (mut actions, _) =
            paint_about_content(p, &theme, shared, inner, rtl, Some(&mut self.interaction));
        if actions.contains(&UiAction::OpenCredits) {
            actions.retain(|action| *action != UiAction::OpenCredits);
            self.credits_open = true;
            paint_credits_modal(p, &theme, shared, full, rtl, &mut self.interaction);
        }
        actions
    }

    fn event(&mut self, event: &UiEvent, _shared: &SharedUi) -> Vec<UiAction> {
        self.interaction.on_event(event);
        if self.credits_open {
            if let UiEvent::KeyDown { vk } = event
                && (*vk == 0x1B || *vk == 0x0D)
            {
                self.credits_open = false;
            }
            return Vec::new();
        }
        let mut actions = Vec::new();
        if let UiEvent::KeyDown { vk } = event
            && *vk == 0x1B
        {
            actions.push(UiAction::Close(WindowKind::About));
        }
        if let UiEvent::Message { msg, .. } = event
            && *msg == 0x0010
        {
            actions.push(UiAction::Close(WindowKind::About));
        }
        actions
    }

    fn close_behavior(&self) -> crate::window::CloseBehavior {
        crate::window::CloseBehavior::Destroy
    }
}
