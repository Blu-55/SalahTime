//! Runtime tray icon: the gold eight-point star on a deep emerald disc, rendered at 32x32 with
//! 4x4 supersampling from the same geometry as the original `TrayService.CreateIcon` and returned
//! as an `HICON` (so no icon resource id has to be assumed).

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, HICON, ICONINFO};

const SIZE: usize = 32;

fn in_star(x: f64, y: f64) -> bool {
    let mut points = [(0.0_f64, 0.0_f64); 16];
    for (i, point) in points.iter_mut().enumerate() {
        let angle = (-90.0 + i as f64 * 22.5).to_radians();
        let radius = if i % 2 == 0 { 12.5 } else { 9.6 };
        *point = (16.0 + angle.cos() * radius, 16.0 + angle.sin() * radius);
    }
    let mut inside = false;
    let mut j = points.len() - 1;
    for i in 0..points.len() {
        let (xi, yi) = points[i];
        let (xj, yj) = points[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn sample(x: f64, y: f64) -> Option<(u8, u8, u8)> {
    // Background disc: ellipse (1,1,30,30) -> centre (16,16), radius 15.
    let dx = x - 16.0;
    let dy = y - 16.0;
    let dist = (dx * dx + dy * dy).sqrt();
    let background = (9, 35, 31);
    let gold = (234, 184, 74);
    if dist > 15.0 {
        return None;
    }
    // Centre hole over the star.
    if dist <= 3.5 {
        return Some(background);
    }
    if in_star(x, y) {
        return Some(gold);
    }
    // Ring: DrawEllipse(pen 1.2) at (1.6,1.6,28.8,28.8) -> centre (16,16), radius 14.4.
    if (dist - 14.4).abs() <= 0.6 {
        return Some(gold);
    }
    Some(background)
}

/// Creates the 32x32 tray icon. The caller owns the handle and should call `destroy_icon`.
pub fn create_tray_icon() -> Option<HICON> {
    let mut pixels = vec![0u8; SIZE * SIZE * 4];
    for py in 0..SIZE {
        for px in 0..SIZE {
            let mut r = 0.0;
            let mut g = 0.0;
            let mut b = 0.0;
            let mut a = 0.0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let x = px as f64 + (sx as f64 + 0.5) / 4.0;
                    let y = py as f64 + (sy as f64 + 0.5) / 4.0;
                    if let Some((cr, cg, cb)) = sample(x, y) {
                        r += f64::from(cr);
                        g += f64::from(cg);
                        b += f64::from(cb);
                        a += 255.0;
                    }
                }
            }
            let index = (py * SIZE + px) * 4;
            if a > 0.0 {
                let covered = a / 255.0;
                pixels[index] = (b / covered).round() as u8;
                pixels[index + 1] = (g / covered).round() as u8;
                pixels[index + 2] = (r / covered).round() as u8;
                // `a` adds 255 for each covered sample of the 4x4 grid: average it (16 samples).
                pixels[index + 3] = (a / 16.0).round().min(255.0) as u8;
            }
        }
    }

    unsafe {
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE as i32,
            biHeight: -(SIZE as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..std::mem::zeroed()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let color = match CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(value) => value,
            Err(_) => return None,
        };
        if bits.is_null() {
            let _ = DeleteObject(color.into());
            return None;
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len());
        // Monochrome AND mask, all zero (every pixel is drawn). 32 px = 4 bytes per row.
        let mask_bits = [0u8; SIZE * SIZE / 8];
        let mask = CreateBitmap(
            SIZE as i32,
            SIZE as i32,
            1,
            1,
            Some(mask_bits.as_ptr() as *const core::ffi::c_void),
        );
        let icon_info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&icon_info).ok();
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

/// Destroys an icon created by [`create_tray_icon`].
pub fn destroy_icon(icon: HICON) {
    if !icon.is_invalid() {
        unsafe {
            let _ = DestroyIcon(icon);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_geometry_matches_the_original_shape() {
        assert!(in_star(16.0, 6.0));
        assert!(!in_star(16.0, 30.0));
        assert!(!in_star(2.0, 2.0));
    }

    #[test]
    fn samples_use_the_original_colours() {
        assert_eq!(sample(16.0, 16.0), Some((9, 35, 31)));
        assert_eq!(sample(0.0, 0.0), None);
        assert_eq!(sample(16.0, 1.0), Some((234, 184, 74)));
    }
}
