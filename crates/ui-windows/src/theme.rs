//! Theme tokens ported from the original `Theme.cs` / `App.xaml` / `Win11Style.cs`.
//!
//! Pure data: the painter receives colours from here, and screens never hard-code hex values.

use crate::color::Color;

/// Theme-independent palette of one of the two application themes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub window: Color,
    pub card: Color,
    pub card_hover: Color,
    pub field: Color,
    pub border: Color,
    pub sidebar: Color,
    pub secondary: Color,
    pub secondary_hover: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
}

/// One accent choice with its normal, hover and deep variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accent {
    pub normal: Color,
    pub hover: Color,
    pub deep: Color,
}

/// Colours for the "Windows 11" taskbar widget and flyout (system theme, not app theme).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Win11Palette {
    pub is_light: bool,
    pub surface: Color,
    pub stroke: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub hover: Color,
    pub pressed: Color,
    pub divider: Color,
    pub accent: Color,
    pub accent_text: Color,
    pub accent_fill: Color,
    pub surface_top: Color,
    pub surface_bottom: Color,
    pub tile_fill: Color,
    pub tile_hover: Color,
    pub tile_stroke: Color,
}

/// Fully resolved application theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub palette: Palette,
    pub accent: Accent,
    pub gold: Color,
    pub bright_gold: Color,
    pub danger: Color,
    pub radius_card: f32,
    pub radius_control: f32,
    pub radius_small: f32,
}

pub const GOLD: Color = Color::rgb(0xEAB84A);
pub const BRIGHT_GOLD: Color = Color::rgb(0xFFD166);
pub const DANGER: Color = Color::rgb(0xFF7A6B);

pub const DARK_GREEN_GOLD: &str = "DarkGreenGold";
pub const MIDNIGHT_BLUE_GOLD: &str = "MidnightBlueGold";
pub const DEFAULT_THEME: &str = DARK_GREEN_GOLD;

pub const EMERALD: &str = "Emerald";
pub const BLUE: &str = "Blue";
pub const GOLD_ACCENT: &str = "Gold";
pub const TEAL: &str = "Teal";
pub const DEFAULT_ACCENT: &str = EMERALD;
pub const ACCENTS: [&str; 4] = [EMERALD, BLUE, GOLD_ACCENT, TEAL];
pub const THEMES: [&str; 2] = [DARK_GREEN_GOLD, MIDNIGHT_BLUE_GOLD];

/// Repairs an unknown theme name to the default (`ThemeCatalog.NormalizeTheme`).
pub fn normalize_theme(name: Option<&str>) -> &'static str {
    match name {
        Some(MIDNIGHT_BLUE_GOLD) => MIDNIGHT_BLUE_GOLD,
        _ => DARK_GREEN_GOLD,
    }
}

/// Repairs an unknown accent name to the default (`ThemeCatalog.NormalizeAccent`).
pub fn normalize_accent(name: Option<&str>) -> &'static str {
    match name {
        Some(BLUE) => BLUE,
        Some(GOLD_ACCENT) => GOLD_ACCENT,
        Some(TEAL) => TEAL,
        _ => EMERALD,
    }
}

pub fn palette(theme: &str) -> Palette {
    match theme {
        MIDNIGHT_BLUE_GOLD => Palette {
            window: Color::rgb(0x070D1A),
            card: Color::rgb(0x0F1A2E),
            card_hover: Color::rgb(0x16243D),
            field: Color::rgb(0x0A1324),
            border: Color::rgb(0x1F3355),
            sidebar: Color::rgb(0x0A1630),
            secondary: Color::rgb(0x14284A),
            secondary_hover: Color::rgb(0x1C3763),
            text_primary: Color::rgb(0xEAF0FA),
            text_secondary: Color::rgb(0xA9B8D2),
            text_muted: Color::rgb(0x7083A3),
        },
        _ => Palette {
            window: Color::rgb(0x071315),
            card: Color::rgb(0x10201F),
            card_hover: Color::rgb(0x17302C),
            field: Color::rgb(0x0B1917),
            border: Color::rgb(0x1E3A33),
            sidebar: Color::rgb(0x09231F),
            secondary: Color::rgb(0x123B32),
            secondary_hover: Color::rgb(0x1A4A3F),
            text_primary: Color::rgb(0xF3F4F6),
            text_secondary: Color::rgb(0x91A3A0),
            text_muted: Color::rgb(0x6B7D79),
        },
    }
}

pub fn accent(name: &str) -> Accent {
    match name {
        BLUE => Accent {
            normal: Color::rgb(0x3B82F6),
            hover: Color::rgb(0x60A5FA),
            deep: Color::rgb(0x1E3A8A),
        },
        GOLD_ACCENT => Accent {
            normal: GOLD,
            hover: BRIGHT_GOLD,
            deep: Color::rgb(0x6B4F10),
        },
        TEAL => Accent {
            normal: Color::rgb(0x14B8A6),
            hover: Color::rgb(0x2DD4BF),
            deep: Color::rgb(0x0F5F58),
        },
        _ => Accent {
            normal: Color::rgb(0x10B981),
            hover: Color::rgb(0x34D399),
            deep: Color::rgb(0x0B5B42),
        },
    }
}

impl Theme {
    pub fn from_settings(theme: &str, accent_name: &str, rounded: bool) -> Self {
        let radius = |rounded_value: f32, square: f32| if rounded { rounded_value } else { square };
        Self {
            palette: palette(theme),
            accent: accent(accent_name),
            gold: GOLD,
            bright_gold: BRIGHT_GOLD,
            danger: DANGER,
            radius_card: radius(12.0, 3.0),
            radius_control: radius(8.0, 2.0),
            radius_small: radius(5.0, 1.0),
        }
    }

    /// The Windows 11 widget palette for the current system theme and accent.
    pub fn win11(light: bool, system_accent: Color) -> Win11Palette {
        let blend = Color::blend;
        if light {
            Win11Palette {
                is_light: true,
                surface: Color::argb(0xFFF3F3F3),
                stroke: Color::rgb(0xDADADA),
                text: Color::argb(0xE4000000),
                text_secondary: Color::argb(0x9E000000),
                hover: Color::argb(0x0F000000),
                pressed: Color::argb(0x0A000000),
                divider: Color::argb(0x14000000),
                accent: system_accent,
                accent_text: blend(system_accent, Color::BLACK, 0.15),
                accent_fill: system_accent.with_alpha(0x26),
                surface_top: blend(Color::rgb(0xF7F9FD), system_accent, 0.05).with_alpha(0xFF),
                surface_bottom: blend(Color::rgb(0xEAEEF6), system_accent, 0.08).with_alpha(0xFF),
                tile_fill: Color::argb(0x0A000000),
                tile_hover: Color::argb(0x14000000),
                tile_stroke: Color::argb(0x1A000000),
            }
        } else {
            Win11Palette {
                is_light: false,
                surface: Color::argb(0xFF2B2B2B),
                stroke: Color::rgb(0x3F3F3F),
                text: Color::WHITE,
                text_secondary: Color::argb(0xC5FFFFFF),
                hover: Color::argb(0x14FFFFFF),
                pressed: Color::argb(0x0DFFFFFF),
                divider: Color::argb(0x1AFFFFFF),
                accent: system_accent,
                accent_text: blend(system_accent, Color::WHITE, 0.40),
                accent_fill: system_accent.with_alpha(0x33),
                surface_top: blend(Color::rgb(0x1C253B), system_accent, 0.14).with_alpha(0xFF),
                surface_bottom: blend(Color::rgb(0x101626), system_accent, 0.10).with_alpha(0xFF),
                tile_fill: Color::argb(0x12FFFFFF),
                tile_hover: Color::argb(0x20FFFFFF),
                tile_stroke: Color::argb(0x24FFFFFF),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_theme_and_accent_fall_back_to_defaults() {
        assert_eq!(normalize_theme(Some("Nope")), DARK_GREEN_GOLD);
        assert_eq!(normalize_theme(None), DARK_GREEN_GOLD);
        assert_eq!(
            normalize_theme(Some(MIDNIGHT_BLUE_GOLD)),
            MIDNIGHT_BLUE_GOLD
        );
        assert_eq!(normalize_accent(Some("Pink")), EMERALD);
        assert_eq!(normalize_accent(Some(TEAL)), TEAL);
    }

    #[test]
    fn rounded_corners_switch_radius_tokens() {
        let rounded = Theme::from_settings(DARK_GREEN_GOLD, EMERALD, true);
        let square = Theme::from_settings(DARK_GREEN_GOLD, EMERALD, false);
        assert_eq!(rounded.radius_card, 12.0);
        assert_eq!(square.radius_card, 3.0);
        assert_eq!(square.radius_control, 2.0);
    }

    #[test]
    fn win11_light_and_dark_palettes_differ() {
        let accent = Color::rgb(0x0078D4);
        let light = Theme::win11(true, accent);
        let dark = Theme::win11(false, accent);
        assert!(light.is_light);
        assert!(!dark.is_light);
        assert_ne!(light.surface, dark.surface);
        assert_eq!(light.accent, accent);
    }

    #[test]
    fn palettes_match_the_original_hex_values() {
        let dark = palette(DARK_GREEN_GOLD);
        assert_eq!(dark.window, Color::rgb(0x071315));
        assert_eq!(dark.sidebar, Color::rgb(0x09231F));
        let midnight = palette(MIDNIGHT_BLUE_GOLD);
        assert_eq!(midnight.window, Color::rgb(0x070D1A));
        assert_eq!(accent(EMERALD).normal, Color::rgb(0x10B981));
    }
}
