//! Geometric drawing helpers: the eight-point Islamic star, prayer glyphs, diamond divider and
//! chevrons. Everything is expressed as plain coordinates so it is testable without a GPU.

use crate::color::Color;
use crate::geometry::Rect;

/// One command of a vector path in DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathCommand {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    Arc {
        rx: f32,
        ry: f32,
        sweep_clockwise: bool,
        large_arc: bool,
        end: (f32, f32),
    },
    Close,
}

/// `cos(45°) / cos(22.5°)`: where the two squares of an eight-point star intersect.
pub const STAR_INNER_RATIO: f32 = 0.7654;

/// Vertices of an eight-point star (16 alternating outer/inner points), starting at the top.
pub fn star_points(cx: f32, cy: f32, outer: f32, rotation_degrees: f32) -> Vec<(f32, f32)> {
    let inner = outer * STAR_INNER_RATIO;
    (0..16)
        .map(|i| {
            let angle = (-90.0 + rotation_degrees + i as f32 * 22.5).to_radians();
            let radius = if i % 2 == 0 { outer } else { inner };
            (cx + angle.cos() * radius, cy + angle.sin() * radius)
        })
        .collect()
}

/// Vertices of a regular polygon, starting at the top.
pub fn polygon_points(
    cx: f32,
    cy: f32,
    radius: f32,
    sides: usize,
    rotation_degrees: f32,
) -> Vec<(f32, f32)> {
    (0..sides)
        .map(|i| {
            let angle = (-90.0 + rotation_degrees + i as f32 * 360.0 / sides as f32).to_radians();
            (cx + angle.cos() * radius, cy + angle.sin() * radius)
        })
        .collect()
}

/// Closed polygon as path commands.
pub fn polygon_path(points: &[(f32, f32)]) -> Vec<PathCommand> {
    let mut commands = Vec::with_capacity(points.len() + 2);
    if let Some((x, y)) = points.first() {
        commands.push(PathCommand::MoveTo(*x, *y));
    }
    for (x, y) in points.iter().skip(1) {
        commands.push(PathCommand::LineTo(*x, *y));
    }
    commands.push(PathCommand::Close);
    commands
}

/// The decorative nested star: outer outline, rotated inner star and centre star.
pub fn decorative_star_paths(
    cx: f32,
    cy: f32,
    size: f32,
    thickness: f32,
) -> Vec<(Vec<PathCommand>, f32)> {
    let outer = size / 2.0 - thickness;
    vec![
        (polygon_path(&star_points(cx, cy, outer, 0.0)), 1.0),
        (
            polygon_path(&polygon_points(cx, cy, outer * STAR_INNER_RATIO, 8, 22.5)),
            0.6,
        ),
        (polygon_path(&star_points(cx, cy, outer * 0.62, 22.5)), 0.8),
        (polygon_path(&star_points(cx, cy, outer * 0.30, 0.0)), 0.7),
    ]
}

/// Tessellation tile used behind the schedule hero: stars on the corners plus a diamond.
pub fn pattern_paths(tile: f32) -> Vec<Vec<PathCommand>> {
    let radius = tile * 0.30;
    let half = tile / 2.0;
    let mut paths = vec![
        polygon_path(&star_points(half, half, radius, 0.0)),
        polygon_path(&star_points(0.0, 0.0, radius, 0.0)),
        polygon_path(&star_points(tile, 0.0, radius, 0.0)),
        polygon_path(&star_points(0.0, tile, radius, 0.0)),
        polygon_path(&star_points(tile, tile, radius, 0.0)),
    ];
    paths.push(polygon_path(&[
        (half, 0.0),
        (tile, half),
        (half, tile),
        (0.0, half),
    ]));
    paths
}

/// Thin gold rule with a diamond in the middle: returns the diamond square vertices.
pub fn diamond_points(cx: f32, cy: f32, size: f32) -> Vec<(f32, f32)> {
    vec![
        (cx, cy - size / 2.0),
        (cx + size / 2.0, cy),
        (cx, cy + size / 2.0),
        (cx - size / 2.0, cy),
    ]
}

/// Direction a chevron points in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chevron {
    Down,
    Up,
    Left,
    Right,
}

/// Three points forming a chevron centred in `rect`.
pub fn chevron_points(rect: Rect, direction: Chevron, size: f32) -> Vec<(f32, f32)> {
    let (cx, cy) = rect.center();
    let half = size / 2.0;
    match direction {
        Chevron::Down => vec![
            (cx - half, cy - half / 2.0),
            (cx, cy + half / 2.0),
            (cx + half, cy - half / 2.0),
        ],
        Chevron::Up => vec![
            (cx - half, cy + half / 2.0),
            (cx, cy - half / 2.0),
            (cx + half, cy + half / 2.0),
        ],
        Chevron::Right => vec![
            (cx - half / 2.0, cy - half),
            (cx + half / 2.0, cy),
            (cx - half / 2.0, cy + half),
        ],
        Chevron::Left => vec![
            (cx + half / 2.0, cy - half),
            (cx - half / 2.0, cy),
            (cx + half / 2.0, cy + half),
        ],
    }
}

/// Prayer glyph metadata (which icon shape to draw for each prayer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Fajr,
    Sunrise,
    Dhuhr,
    Asr,
    Maghrib,
    Isha,
}

impl Glyph {
    pub fn for_prayer(name: &str) -> Self {
        match name {
            "Sunrise" => Glyph::Sunrise,
            "Dhuhr" => Glyph::Dhuhr,
            "Asr" => Glyph::Asr,
            "Maghrib" => Glyph::Maghrib,
            "Isha" => Glyph::Isha,
            _ => Glyph::Fajr,
        }
    }

    pub fn color(self) -> Color {
        match self {
            Glyph::Fajr => Color::rgb(0xEAB84A),
            Glyph::Sunrise => Color::rgb(0xFFD166),
            Glyph::Dhuhr => Color::rgb(0xFFD166),
            Glyph::Asr => Color::rgb(0xEAB84A),
            Glyph::Maghrib => Color::rgb(0xE2793D),
            Glyph::Isha => Color::rgb(0xC9A6E0),
        }
    }

    pub fn is_moon(self) -> bool {
        self == Glyph::Isha
    }

    pub fn ray_count(self) -> usize {
        match self {
            Glyph::Dhuhr => 8,
            Glyph::Asr | Glyph::Sunrise => 6,
            _ => 4,
        }
    }

    pub fn has_horizon(self) -> bool {
        matches!(self, Glyph::Fajr | Glyph::Maghrib)
    }
}

/// Dimensions of a sun glyph drawn at `size`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunGlyph {
    pub center: (f32, f32),
    pub sun_radius: f32,
    pub ray_inner: f32,
    pub ray_outer: f32,
    pub stroke: f32,
    pub rays: usize,
    pub horizon: bool,
    pub horizon_y: f32,
}

pub fn sun_glyph(size: f32, glyph: Glyph) -> SunGlyph {
    let center = size / 2.0;
    let sun_radius = if glyph == Glyph::Dhuhr {
        size * 0.26
    } else {
        size * 0.22
    };
    SunGlyph {
        center: (center, center),
        sun_radius,
        ray_inner: sun_radius + size * 0.08,
        ray_outer: sun_radius + size * 0.20,
        stroke: (size * 0.055).max(1.2),
        rays: glyph.ray_count(),
        horizon: glyph.has_horizon(),
        horizon_y: center + sun_radius * 0.95,
    }
}

/// End points of the sun's rays.
pub fn ray_segments(glyph: &SunGlyph) -> Vec<((f32, f32), (f32, f32))> {
    (0..glyph.rays)
        .map(|i| {
            let angle = i as f32 * (360.0 / glyph.rays as f32) * std::f32::consts::PI / 180.0;
            let (s, c) = angle.sin_cos();
            (
                (
                    glyph.center.0 + c * glyph.ray_inner,
                    glyph.center.1 + s * glyph.ray_inner,
                ),
                (
                    glyph.center.0 + c * glyph.ray_outer,
                    glyph.center.1 + s * glyph.ray_outer,
                ),
            )
        })
        .collect()
}

/// The Material Design crescent used by the original `PrayerIcons.MoonGeometry`, scaled from its
/// 24×24 design box into a `size` box centred at `(cx, cy)`. The two tiny corrective cubic
/// segments of the original path are straightened; at icon sizes the difference is sub-pixel.
pub fn moon_path(cx: f32, cy: f32, size: f32) -> Vec<PathCommand> {
    let scale = size / 24.0;
    let map = |(x, y): (f32, f32)| (cx - size / 2.0 + x * scale, cy - size / 2.0 + y * scale);
    let start = map((12.0, 3.0));
    let line_one = map((20.9, 10.64));
    vec![
        PathCommand::MoveTo(start.0, start.1),
        PathCommand::Arc {
            rx: 9.0 * scale,
            ry: 9.0 * scale,
            sweep_clockwise: false,
            large_arc: true,
            end: map((21.0, 12.0)),
        },
        PathCommand::LineTo(line_one.0, line_one.1),
        PathCommand::Arc {
            rx: 5.39 * scale,
            ry: 5.39 * scale,
            sweep_clockwise: true,
            large_arc: false,
            end: map((16.5, 12.9)),
        },
        PathCommand::Arc {
            rx: 5.4 * scale,
            ry: 5.4 * scale,
            sweep_clockwise: true,
            large_arc: false,
            end: map((13.36, 3.1)),
        },
        PathCommand::Close,
    ]
}

/// Crescent path: outer circle minus an offset inner circle, returned as two arcs.
pub fn crescent_path(cx: f32, cy: f32, radius: f32, bite: f32) -> Vec<PathCommand> {
    let inner_radius = radius * 0.82;
    let inner_center = (cx + radius * bite, cy - radius * 0.18);
    let (dx, dy) = (inner_center.0 - cx, inner_center.1 - cy);
    let distance = (dx * dx + dy * dy).sqrt();
    if distance <= f32::EPSILON || distance >= radius + inner_radius {
        // Degenerate: draw the full circle.
        return vec![
            PathCommand::MoveTo(cx, cy - radius),
            PathCommand::Arc {
                rx: radius,
                ry: radius,
                sweep_clockwise: true,
                large_arc: true,
                end: (cx, cy - radius + 0.01),
            },
            PathCommand::Close,
        ];
    }

    let a =
        (radius * radius - inner_radius * inner_radius + distance * distance) / (2.0 * distance);
    let h = (radius * radius - a * a).max(0.0).sqrt();
    let (mx, my) = (cx + a * dx / distance, cy + a * dy / distance);
    let (px, py) = (-dy / distance, dx / distance);
    let p1 = (mx + h * px, my + h * py);
    let p2 = (mx - h * px, my - h * py);

    // Outer arc: the side farthest from the inner centre (large arc).
    let outer = arc_between((cx, cy), radius, p1, p2, inner_center, true);
    // Inner arc: the side closest to the outer centre (small arc), back to p1.
    let inner = arc_between(inner_center, inner_radius, p2, p1, (cx, cy), false);

    let mut commands = vec![PathCommand::MoveTo(p1.0, p1.1)];
    commands.push(outer);
    commands.push(inner);
    commands.push(PathCommand::Close);
    commands
}

/// Chooses the arc from `from` to `to` whose midpoint is on the preferred side of the other
/// circle's centre (`keep_far` selects the far side, otherwise the near side).
fn arc_between(
    center: (f32, f32),
    radius: f32,
    from: (f32, f32),
    to: (f32, f32),
    other: (f32, f32),
    keep_far: bool,
) -> PathCommand {
    let angle = |p: (f32, f32)| (p.1 - center.1).atan2(p.0 - center.0);
    let start = angle(from);
    let mut end = angle(to);
    while end < start {
        end += std::f32::consts::TAU;
    }
    let ccw_mid = (start + end) / 2.0;
    let cw_end = end - std::f32::consts::TAU;
    let cw_mid = (start + cw_end) / 2.0;
    let distance = |a: f32| {
        let p = (center.0 + a.cos() * radius, center.1 + a.sin() * radius);
        (p.0 - other.0).hypot(p.1 - other.1)
    };
    let (ccw_d, cw_d) = (distance(ccw_mid), distance(cw_mid));
    // In screen coordinates (y down) increasing angles turn clockwise.
    let choose_ccw = if keep_far {
        ccw_d >= cw_d
    } else {
        ccw_d <= cw_d
    };
    let span = if choose_ccw {
        end - start
    } else {
        start - cw_end
    };
    PathCommand::Arc {
        rx: radius,
        ry: radius,
        // D2D sweep direction: true = clockwise in screen coordinates.
        sweep_clockwise: !choose_ccw,
        large_arc: span > std::f32::consts::PI,
        end: to,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_has_sixteen_alternating_vertices() {
        let points = star_points(50.0, 50.0, 20.0, 0.0);
        assert_eq!(points.len(), 16);
        let top = points[0];
        assert!((top.0 - 50.0).abs() < 1e-4);
        assert!((top.1 - 30.0).abs() < 1e-4);
        let outer = (points[0].0 - 50.0).hypot(points[0].1 - 50.0);
        let inner = (points[1].0 - 50.0).hypot(points[1].1 - 50.0);
        assert!((outer - 20.0).abs() < 1e-4);
        assert!((inner - 20.0 * STAR_INNER_RATIO).abs() < 1e-4);
    }

    #[test]
    fn polygon_starts_at_the_top() {
        let points = polygon_points(10.0, 10.0, 5.0, 8, 0.0);
        assert_eq!(points.len(), 8);
        assert!((points[0].0 - 10.0).abs() < 1e-4);
        assert!((points[0].1 - 5.0).abs() < 1e-4);
    }

    #[test]
    fn pattern_tile_contains_five_stars_and_one_diamond() {
        let paths = pattern_paths(56.0);
        assert_eq!(paths.len(), 6);
        assert_eq!(paths[0].len(), 17); // 16 vertices + close
        assert_eq!(paths[5].len(), 5); // diamond + close
    }

    #[test]
    fn chevron_points_track_direction() {
        let rect = Rect::new(0.0, 0.0, 20.0, 20.0);
        let down = chevron_points(rect, Chevron::Down, 10.0);
        assert!(down[1].1 > down[0].1);
        let up = chevron_points(rect, Chevron::Up, 10.0);
        assert!(up[1].1 < up[0].1);
        let right = chevron_points(rect, Chevron::Right, 10.0);
        assert!(right[1].0 > right[0].0);
    }

    #[test]
    fn prayer_glyphs_follow_the_original_shapes() {
        assert!(Glyph::Isha.is_moon());
        assert!(Glyph::Fajr.has_horizon());
        assert!(Glyph::Maghrib.has_horizon());
        assert!(!Glyph::Dhuhr.has_horizon());
        assert_eq!(Glyph::Dhuhr.ray_count(), 8);
        assert_eq!(Glyph::for_prayer("Sunrise"), Glyph::Sunrise);
    }

    #[test]
    fn sun_rays_are_radially_arranged() {
        let glyph = sun_glyph(40.0, Glyph::Asr);
        let rays = ray_segments(&glyph);
        assert_eq!(rays.len(), 6);
        for ((x1, y1), (x2, y2)) in rays {
            let inner = (x1 - glyph.center.0).hypot(y1 - glyph.center.1);
            let outer = (x2 - glyph.center.0).hypot(y2 - glyph.center.1);
            assert!((inner - glyph.ray_inner).abs() < 1e-3);
            assert!((outer - glyph.ray_outer).abs() < 1e-3);
        }
    }

    #[test]
    fn crescent_is_two_arcs_between_intersections() {
        let path = crescent_path(20.0, 20.0, 10.0, 0.45);
        assert!(matches!(path[0], PathCommand::MoveTo(..)));
        assert!(matches!(path[1], PathCommand::Arc { .. }));
        assert!(matches!(path[2], PathCommand::Arc { .. }));
        assert_eq!(path.last(), Some(&PathCommand::Close));
        if let PathCommand::Arc { end, .. } = path[1] {
            assert!((end.0 - 20.0).abs() < 20.0);
        }
    }

    #[test]
    fn diamond_has_four_points() {
        let points = diamond_points(10.0, 10.0, 7.0);
        assert_eq!(points.len(), 4);
        assert_eq!(points[0], (10.0, 6.5));
    }
}
