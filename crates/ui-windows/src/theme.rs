//! Theme tokens ported from the original `Theme.cs` / `App.xaml` / `Win11Style.cs`.
//!
//! Pure data: the painter receives colours from here, and screens never hard-code hex values.

use crate::color::Color;

/// Theme-independent palette of one of the built-in application themes.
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
    /// True for light surfaces (Daylight): highlights and controls switch to dark-on-light tokens.
    pub is_light: bool,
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
    /// Primary highlight colour; always follows the chosen accent.
    pub gold: Color,
    /// Brighter highlight used for emphasised text; always follows the chosen accent.
    pub bright_gold: Color,
    /// Text and glyph colour that stays readable on top of accent fills.
    pub on_accent: Color,
    /// Selected/active row and tab surface: deep accent on dark themes, a soft accent tint on
    /// light themes so the normal primary text colour stays readable.
    pub selected_fill: Color,
    pub danger: Color,
    pub radius_card: f32,
    pub radius_control: f32,
    pub radius_small: f32,
    /// Whether card surfaces ("boxes") are drawn behind content. When false the background
    /// pattern shows through instead.
    pub show_cards: bool,
}

pub const GOLD: Color = Color::rgb(0xEAB84A);
pub const BRIGHT_GOLD: Color = Color::rgb(0xFFD166);
pub const ON_ACCENT: Color = Color::rgb(0x06120D);
pub const DANGER: Color = Color::rgb(0xFF7A6B);
pub const DANGER_LIGHT: Color = Color::rgb(0xB42318);

pub const DARK_GREEN_GOLD: &str = "DarkGreenGold";
pub const MIDNIGHT_BLUE_GOLD: &str = "MidnightBlueGold";
pub const DARK_AMBER: &str = "DarkAmber";
pub const DARK_PLUM: &str = "DarkPlum";
pub const DARK_SLATE: &str = "DarkSlate";
pub const DAYLIGHT: &str = "Daylight";
pub const DEFAULT_THEME: &str = DARK_GREEN_GOLD;

pub const EMERALD: &str = "Emerald";
pub const BLUE: &str = "Blue";
pub const GOLD_ACCENT: &str = "Gold";
pub const TEAL: &str = "Teal";
pub const CYAN: &str = "Cyan";
pub const VIOLET: &str = "Violet";
pub const ROSE: &str = "Rose";
pub const AMBER: &str = "Amber";
pub const DEFAULT_ACCENT: &str = EMERALD;
pub const ACCENTS: [&str; 8] = [EMERALD, BLUE, GOLD_ACCENT, TEAL, CYAN, VIOLET, ROSE, AMBER];
pub const THEMES: [&str; 6] = [
    DARK_GREEN_GOLD,
    MIDNIGHT_BLUE_GOLD,
    DARK_AMBER,
    DARK_PLUM,
    DARK_SLATE,
    DAYLIGHT,
];

/// Repairs an unknown theme name to the default (`ThemeCatalog.NormalizeTheme`).
pub fn normalize_theme(name: Option<&str>) -> &'static str {
    THEMES
        .into_iter()
        .find(|theme| Some(*theme) == name)
        .unwrap_or(DEFAULT_THEME)
}

/// Repairs an unknown accent name to the default (`ThemeCatalog.NormalizeAccent`).
pub fn normalize_accent(name: Option<&str>) -> &'static str {
    ACCENTS
        .into_iter()
        .find(|accent| Some(*accent) == name)
        .unwrap_or(DEFAULT_ACCENT)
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
            is_light: false,
        },
        DARK_AMBER => Palette {
            window: Color::rgb(0x15100A),
            card: Color::rgb(0x211910),
            card_hover: Color::rgb(0x2E2316),
            field: Color::rgb(0x19120B),
            border: Color::rgb(0x44321E),
            sidebar: Color::rgb(0x1B140C),
            secondary: Color::rgb(0x352715),
            secondary_hover: Color::rgb(0x47351D),
            text_primary: Color::rgb(0xFBF3E6),
            text_secondary: Color::rgb(0xCFB99B),
            text_muted: Color::rgb(0xA08A6C),
            is_light: false,
        },
        DARK_PLUM => Palette {
            window: Color::rgb(0x130C18),
            card: Color::rgb(0x1E1327),
            card_hover: Color::rgb(0x2A1B36),
            field: Color::rgb(0x170E1D),
            border: Color::rgb(0x3D2A4C),
            sidebar: Color::rgb(0x190F21),
            secondary: Color::rgb(0x301E3E),
            secondary_hover: Color::rgb(0x402A54),
            text_primary: Color::rgb(0xF8EFFC),
            text_secondary: Color::rgb(0xCCB7D9),
            text_muted: Color::rgb(0x9C85AC),
            is_light: false,
        },
        DARK_SLATE => Palette {
            window: Color::rgb(0x101418),
            card: Color::rgb(0x181E24),
            card_hover: Color::rgb(0x222A32),
            field: Color::rgb(0x13181D),
            border: Color::rgb(0x2F3A45),
            sidebar: Color::rgb(0x141A20),
            secondary: Color::rgb(0x242D36),
            secondary_hover: Color::rgb(0x303C48),
            text_primary: Color::rgb(0xF2F6FA),
            text_secondary: Color::rgb(0xB6C2CE),
            text_muted: Color::rgb(0x8796A6),
            is_light: false,
        },
        DAYLIGHT => Palette {
            window: Color::rgb(0xF5F1E8),
            card: Color::rgb(0xFFFFFF),
            card_hover: Color::rgb(0xF7F2E9),
            field: Color::rgb(0xFBF8F2),
            border: Color::rgb(0xD4C8B3),
            sidebar: Color::rgb(0xEEE7D9),
            secondary: Color::rgb(0xE7DECE),
            secondary_hover: Color::rgb(0xDCD1BD),
            text_primary: Color::rgb(0x201A12),
            text_secondary: Color::rgb(0x4F4638),
            text_muted: Color::rgb(0x6E6353),
            is_light: true,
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
            is_light: false,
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
        CYAN => Accent {
            normal: Color::rgb(0x06B6D4),
            hover: Color::rgb(0x22D3EE),
            deep: Color::rgb(0x155E75),
        },
        VIOLET => Accent {
            normal: Color::rgb(0x8B5CF6),
            hover: Color::rgb(0xA78BFA),
            deep: Color::rgb(0x4C1D95),
        },
        ROSE => Accent {
            normal: Color::rgb(0xF43F5E),
            hover: Color::rgb(0xFB7185),
            deep: Color::rgb(0x881337),
        },
        AMBER => Accent {
            normal: Color::rgb(0xF59E0B),
            hover: Color::rgb(0xFBBF24),
            deep: Color::rgb(0x7C4A03),
        },
        _ => Accent {
            normal: Color::rgb(0x10B981),
            hover: Color::rgb(0x34D399),
            deep: Color::rgb(0x0B5B42),
        },
    }
}

fn relative_luminance(color: Color) -> f32 {
    fn channel(value: u8) -> f32 {
        let c = value as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

/// WCAG contrast ratio between two opaque colours.
fn contrast_ratio(a: Color, b: Color) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Darkens an accent until it reads comfortably as text/borders on a white/ivory surface,
/// preserving the chosen hue.
fn readable_on_light(color: Color) -> Color {
    if contrast_ratio(color, Color::WHITE) >= 4.5 {
        return color;
    }
    for step in 1..=25 {
        let candidate = color.blend(Color::BLACK, step as f32 * 0.04);
        if contrast_ratio(candidate, Color::WHITE) >= 4.5 {
            return candidate;
        }
    }
    Color::BLACK
}

impl Theme {
    pub fn from_settings(theme: &str, accent_name: &str, rounded: bool) -> Self {
        let radius = |rounded_value: f32, square: f32| if rounded { rounded_value } else { square };
        let palette = palette(theme);
        let accent = accent(accent_name);
        // On light surfaces the raw accent colours are too pale for text, borders and pattern
        // lines, so derive a readable darkened highlight from the same hue. On dark surfaces the
        // raw accent (normal/hover) is already the highlight pair.
        let (gold, bright_gold, on_accent, selected_fill, danger) = if palette.is_light {
            let gold = readable_on_light(accent.normal);
            let bright_gold = gold.blend(Color::BLACK, 0.16);
            let selected_fill = accent.normal.blend(Color::WHITE, 0.82);
            (gold, bright_gold, Color::WHITE, selected_fill, DANGER_LIGHT)
        } else {
            (accent.normal, accent.hover, ON_ACCENT, accent.deep, DANGER)
        };
        Self {
            palette,
            accent,
            gold,
            bright_gold,
            on_accent,
            selected_fill,
            danger,
            radius_card: radius(12.0, 3.0),
            radius_control: radius(8.0, 2.0),
            radius_small: radius(5.0, 1.0),
            show_cards: true,
        }
    }

    /// True when the active palette uses light surfaces.
    pub fn is_light(&self) -> bool {
        self.palette.is_light
    }

    /// Toggles card surfaces ("boxes"). Layout and padding stay unchanged.
    pub fn with_cards(mut self, show_cards: bool) -> Self {
        self.show_cards = show_cards;
        self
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
        assert_eq!(normalize_theme(Some(DAYLIGHT)), DAYLIGHT);
        assert_eq!(normalize_accent(Some("Pink")), EMERALD);
        assert_eq!(normalize_accent(Some(TEAL)), TEAL);
        assert_eq!(normalize_accent(Some(AMBER)), AMBER);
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
    fn highlight_colours_follow_the_chosen_accent() {
        for name in ACCENTS {
            let dark = Theme::from_settings(DARK_GREEN_GOLD, name, true);
            assert_eq!(dark.gold, accent(name).normal);
            assert_eq!(dark.bright_gold, accent(name).hover);
            assert_eq!(dark.on_accent, ON_ACCENT);
            assert_eq!(dark.selected_fill, accent(name).deep);
        }
        assert_eq!(
            Theme::from_settings(DARK_GREEN_GOLD, GOLD_ACCENT, true).gold,
            GOLD
        );
    }

    #[test]
    fn light_theme_keeps_every_accent_readable_on_white() {
        let light = Theme::from_settings(DAYLIGHT, EMERALD, true);
        assert!(light.is_light());
        for name in ACCENTS {
            let theme = Theme::from_settings(DAYLIGHT, name, true);
            assert_eq!(theme.on_accent, Color::WHITE);
            assert!(
                contrast_ratio(theme.gold, Color::WHITE) >= 4.5,
                "{name}: gold {:?} lacks contrast on white",
                theme.gold
            );
            assert!(
                contrast_ratio(theme.bright_gold, Color::WHITE) >= 4.5,
                "{name}: bright gold lacks contrast on white"
            );
            assert!(
                contrast_ratio(theme.on_accent, theme.gold) >= 4.5,
                "{name}: white text on accent fill lacks contrast"
            );
            // A pastel selected-row fill keeps the normal dark text readable.
            assert!(
                contrast_ratio(theme.palette.text_primary, theme.selected_fill) >= 4.5,
                "{name}: selected fill is too dark for primary text"
            );
        }
        let palette = palette(DAYLIGHT);
        for background in [palette.window, palette.card, palette.sidebar] {
            for foreground in [
                palette.text_primary,
                palette.text_secondary,
                palette.text_muted,
            ] {
                assert!(
                    contrast_ratio(foreground, background) >= 4.5,
                    "light palette text lacks contrast on {background:?}"
                );
            }
        }
        assert!(contrast_ratio(light.danger, Color::WHITE) >= 4.5);
    }

    #[test]
    fn every_catalogued_theme_has_a_distinct_palette_and_light_flag() {
        let mut windows = std::collections::BTreeSet::new();
        for name in THEMES {
            let p = palette(name);
            assert!(
                windows.insert((p.window.r, p.window.g, p.window.b)),
                "theme {name} duplicates another window colour"
            );
            assert_eq!(p.is_light, name == DAYLIGHT);
        }
        assert!(!palette(DARK_AMBER).is_light);
        assert!(!palette(DARK_PLUM).is_light);
        assert!(!palette(DARK_SLATE).is_light);
    }

    #[test]
    fn theme_catalog_matches_the_settings_crate_and_has_localized_names() {
        assert_eq!(&THEMES[..], &settings::ThemeCatalog::THEMES[..]);
        assert_eq!(&ACCENTS[..], &settings::ThemeCatalog::ACCENTS[..]);
        let english = localization::Localizer::new(prayer_engine::Lang::En);
        let arabic = localization::Localizer::new(prayer_engine::Lang::Ar);
        for name in THEMES {
            let key = format!("Theme_{name}");
            assert!(english.has_key(&key), "missing English key {key}");
            assert!(arabic.has_key(&key), "missing Arabic key {key}");
        }
        for name in ACCENTS {
            let key = format!("Accent_{name}");
            assert!(english.has_key(&key), "missing English key {key}");
            assert!(arabic.has_key(&key), "missing Arabic key {key}");
        }
    }

    #[test]
    fn cards_can_be_hidden_without_changing_geometry() {
        let shown = Theme::from_settings(DARK_GREEN_GOLD, EMERALD, true);
        let hidden = shown.with_cards(false);
        assert!(shown.show_cards);
        assert!(!hidden.show_cards);
        assert_eq!(hidden.radius_card, shown.radius_card);
        assert_eq!(hidden.palette, shown.palette);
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
        assert_eq!(palette(DARK_AMBER).window, Color::rgb(0x15100A));
        assert_eq!(palette(DARK_PLUM).window, Color::rgb(0x130C18));
        assert_eq!(palette(DARK_SLATE).window, Color::rgb(0x101418));
        assert_eq!(palette(DAYLIGHT).card, Color::rgb(0xFFFFFF));
    }
}
