//! Built-in colour themes and accent colours, stored in settings by name.

pub struct ThemeCatalog;

impl ThemeCatalog {
    pub const DEFAULT_THEME: &'static str = "DarkGreenGold";
    pub const DEFAULT_ACCENT: &'static str = "Emerald";

    pub const THEMES: [&'static str; 6] = [
        "DarkGreenGold",
        "MidnightBlueGold",
        "DarkAmber",
        "DarkPlum",
        "DarkSlate",
        "Daylight",
    ];
    pub const ACCENTS: [&'static str; 8] = [
        "Emerald", "Blue", "Gold", "Teal", "Cyan", "Violet", "Rose", "Amber",
    ];

    /// Exact (ordinal) match against the theme catalogue, falling back to the default.
    pub fn normalize_theme(theme: Option<&str>) -> String {
        Self::THEMES
            .into_iter()
            .find(|t| Some(*t) == theme)
            .unwrap_or(Self::DEFAULT_THEME)
            .to_string()
    }

    /// Exact (ordinal) match against the accent catalogue, falling back to the default.
    pub fn normalize_accent(accent: Option<&str>) -> String {
        Self::ACCENTS
            .into_iter()
            .find(|a| Some(*a) == accent)
            .unwrap_or(Self::DEFAULT_ACCENT)
            .to_string()
    }
}
