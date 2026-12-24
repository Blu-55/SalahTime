//! Device-independent layout primitives used by every screen.
//!
//! All values are DIPs (96 per inch); the painter converts them through the window DPI.

/// A width/height pair in DIPs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Axis-aligned rectangle in DIPs, origin at the top-left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Splits `area` into two equal columns separated by `gap`; the first column is the reading-start
/// one, so the pair mirrors in RTL.
pub fn split_columns(area: Rect, gap: f32, rtl: bool) -> (Rect, Rect) {
    let width = ((area.width - gap) / 2.0).max(0.0);
    if rtl {
        (
            Rect::new(area.right() - width, area.y, width, area.height),
            Rect::new(area.x, area.y, width, area.height),
        )
    } else {
        (
            Rect::new(area.x, area.y, width, area.height),
            Rect::new(area.x + width + gap, area.y, width, area.height),
        )
    }
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn from_size(size: Size) -> Self {
        Self::new(0.0, 0.0, size.width, size.height)
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn inset(&self, insets: Insets) -> Rect {
        Rect::new(
            self.x + insets.left,
            self.y + insets.top,
            (self.width - insets.left - insets.right).max(0.0),
            (self.height - insets.top - insets.bottom).max(0.0),
        )
    }

    /// Mirrors the rectangle horizontally inside a parent width (right-to-left layouts).
    pub fn mirrored_in(&self, parent_width: f32) -> Rect {
        Rect::new(
            parent_width - self.x - self.width,
            self.y,
            self.width,
            self.height,
        )
    }

    /// Intersection with another rectangle (`None` when they do not overlap).
    pub fn intersect(&self, other: Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        (right > x && bottom > y).then(|| Rect::new(x, y, right - x, bottom - y))
    }
}

/// Per-side spacing in DIPs (physical sides; callers mirror for RTL).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Insets {
    pub const fn all(value: f32) -> Self {
        Self {
            left: value,
            top: value,
            right: value,
            bottom: value,
        }
    }

    pub const fn symmetric(horizontal: f32, vertical: f32) -> Self {
        Self {
            left: horizontal,
            top: vertical,
            right: horizontal,
            bottom: vertical,
        }
    }

    pub const fn xy(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn horizontal(&self) -> f32 {
        self.left + self.right
    }

    pub fn vertical(&self) -> f32 {
        self.top + self.bottom
    }
}

/// Horizontal text/box alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HAlign {
    #[default]
    Start,
    Center,
    End,
}

/// Vertical alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum VAlign {
    #[default]
    Start,
    Center,
    End,
}

/// Places a box of `size` inside `area` according to the alignment. `rtl` swaps Start/End.
pub fn place(area: Rect, size: Size, h: HAlign, v: VAlign, rtl: bool) -> Rect {
    let start_x = area.x;
    let end_x = area.right() - size.width;
    let x = match (h, rtl) {
        (HAlign::Start, false) | (HAlign::End, true) => start_x,
        (HAlign::Center, _) => area.x + (area.width - size.width) / 2.0,
        (HAlign::Start, true) | (HAlign::End, false) => end_x,
    };
    let y = match v {
        VAlign::Start => area.y,
        VAlign::Center => area.y + (area.height - size.height) / 2.0,
        VAlign::End => area.bottom() - size.height,
    };
    Rect::new(x, y, size.width, size.height)
}

/// A vertical cursor that stacks fixed-height rows inside a rectangle.
#[derive(Clone, Copy, Debug)]
pub struct Column {
    area: Rect,
    y: f32,
    rtl: bool,
}

impl Column {
    pub fn new(area: Rect, rtl: bool) -> Self {
        Self {
            area,
            y: area.y,
            rtl,
        }
    }

    /// Allocates the next row of `height` and advances.
    pub fn row(&mut self, height: f32) -> Rect {
        let rect = Rect::new(self.area.x, self.y, self.area.width, height);
        self.y += height;
        rect
    }

    /// Allocates the next row with a gap above it.
    pub fn row_gap(&mut self, gap: f32, height: f32) -> Rect {
        self.y += gap;
        self.row(height)
    }

    pub fn remaining(&self) -> Rect {
        Rect::new(
            self.area.x,
            self.y,
            self.area.width,
            (self.area.bottom() - self.y).max(0.0),
        )
    }

    pub fn cursor(&self) -> f32 {
        self.y
    }

    pub fn rtl(&self) -> bool {
        self.rtl
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inset_clamps_to_zero() {
        let rect = Rect::new(0.0, 0.0, 10.0, 10.0);
        let inset = rect.inset(Insets::all(20.0));
        assert_eq!(inset.width, 0.0);
        assert_eq!(inset.height, 0.0);
    }

    #[test]
    fn mirroring_moves_to_the_other_edge() {
        let rect = Rect::new(10.0, 5.0, 100.0, 20.0);
        let mirrored = rect.mirrored_in(300.0);
        assert_eq!(mirrored.x, 190.0);
        assert_eq!(mirrored.y, 5.0);
    }

    #[test]
    fn place_swaps_start_and_end_for_rtl() {
        let area = Rect::new(0.0, 0.0, 200.0, 100.0);
        let size = Size::new(40.0, 10.0);
        let ltr = place(area, size, HAlign::Start, VAlign::Center, false);
        assert_eq!(ltr.x, 0.0);
        let rtl = place(area, size, HAlign::Start, VAlign::Center, true);
        assert_eq!(rtl.x, 160.0);
        assert_eq!(rtl.y, 45.0);
    }

    #[test]
    fn column_stacks_rows_and_reports_remaining() {
        let mut column = Column::new(Rect::new(5.0, 5.0, 100.0, 50.0), false);
        let first = column.row(10.0);
        let second = column.row_gap(4.0, 6.0);
        assert_eq!(first.y, 5.0);
        assert_eq!(second.y, 19.0);
        assert_eq!(column.remaining().height, 30.0);
    }

    #[test]
    fn contains_uses_half_open_bounds() {
        let rect = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert!(rect.contains(0.0, 0.0));
        assert!(rect.contains(9.9, 9.9));
        assert!(!rect.contains(10.0, 5.0));
    }
}
