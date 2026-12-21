//! Straight RGBA colour type shared by the theme and the Direct2D painter.

/// An 8-bit RGBA colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Color = Color::new(0, 0, 0, 0);
    pub const WHITE: Color = Color::new(255, 255, 255, 255);
    pub const BLACK: Color = Color::new(0, 0, 0, 255);

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Opaque colour from `0xRRGGBB`.
    pub const fn rgb(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as u8,
            g: ((hex >> 8) & 0xFF) as u8,
            b: (hex & 0xFF) as u8,
            a: 255,
        }
    }

    /// Colour from `0xAARRGGBB` (the WPF `#AARRGGBB` convention).
    pub const fn argb(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as u8,
            g: ((hex >> 8) & 0xFF) as u8,
            b: (hex & 0xFF) as u8,
            a: ((hex >> 24) & 0xFF) as u8,
        }
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// Alpha as a 0..=1 fraction (clamped).
    pub fn alpha(self, fraction: f32) -> Self {
        let value = (fraction.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.with_alpha(value)
    }

    /// Linear blend towards `other` by `amount` (0 keeps `self`, 1 returns `other`).
    pub fn blend(self, other: Color, amount: f32) -> Self {
        let t = amount.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Self {
            r: mix(self.r, other.r),
            g: mix(self.g, other.g),
            b: mix(self.b, other.b),
            a: mix(self.a, other.a),
        }
    }

    /// Premultiplied-free float components expected by `D2D1_COLOR_F`.
    pub fn to_f32(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }

    /// Parses `#RGB`, `#RRGGBB` or `#AARRGGBB` (case-insensitive, leading `#` optional).
    pub fn from_hex(text: &str) -> Option<Self> {
        let raw = text.trim().trim_start_matches('#');
        let digits: Vec<u32> = raw.chars().map(|c| c.to_digit(16)).collect::<Option<_>>()?;
        let value = digits.iter().fold(0u32, |acc, digit| (acc << 4) | *digit);
        match digits.len() {
            3 => {
                let r = ((value >> 8) & 0xF) as u8 * 17;
                let g = ((value >> 4) & 0xF) as u8 * 17;
                let b = (value & 0xF) as u8 * 17;
                Some(Self::new(r, g, b, 255))
            }
            6 => Some(Self::rgb(value)),
            8 => Some(Self::argb(value)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rgb_and_argb_hex() {
        assert_eq!(Color::from_hex("#10B981"), Some(Color::rgb(0x10B981)));
        assert_eq!(Color::from_hex("#33FFD166"), Some(Color::argb(0x33FFD166)));
        assert_eq!(Color::from_hex("f00"), Some(Color::new(255, 0, 0, 255)));
        assert_eq!(Color::from_hex("#12345"), None);
    }

    #[test]
    fn alpha_and_blend_are_clamped() {
        let gold = Color::rgb(0xEAB84A);
        assert_eq!(gold.alpha(0.5).a, 128);
        assert_eq!(gold.alpha(2.0).a, 255);
        assert_eq!(gold.blend(Color::BLACK, 0.0), gold);
        assert_eq!(gold.blend(Color::BLACK, 1.0), Color::BLACK);
    }

    #[test]
    fn f32_components_are_normalized() {
        let [r, g, b, a] = Color::argb(0x80FF0000).to_f32();
        assert!((r - 1.0).abs() < 1e-6);
        assert!((g - 0.0).abs() < 1e-6);
        assert!((a - 128.0 / 255.0).abs() < 1e-6);
        let _ = b;
    }
}
