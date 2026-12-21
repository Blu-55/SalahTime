//! Direct2D + DirectWrite drawing surfaces.
//!
//! Two backends share one drawing API:
//! - an HWND render target for ordinary windows,
//! - a layered (per-pixel alpha) surface for the taskbar widget, its popup and the toast: a
//!   premultiplied 32-bit DIB painted through a DC render target and presented with
//!   `UpdateLayeredWindow`.
//!
//! This is the isolated platform module: every `unsafe` block wraps one Win32/COM call and the
//! safe API above it never exposes raw pointers. All coordinates are DIPs; render targets are
//! configured with the window DPI so Direct2D converts to pixels.

use std::collections::HashMap;

use windows::Foundation::Numerics::Vector2;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_FILL_MODE_WINDING, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory,
    ID2D1HwndRenderTarget, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_PARAGRAPH_ALIGNMENT, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_FAR, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_READING_DIRECTION,
    DWRITE_READING_DIRECTION_LEFT_TO_RIGHT, DWRITE_READING_DIRECTION_RIGHT_TO_LEFT,
    DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory,
    IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HDC,
    HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetWindowLongPtrW, GetWindowRect, ULW_ALPHA, UpdateLayeredWindow, WS_CHILD,
};
use windows::core::PCWSTR;

use crate::color::Color;
use crate::geometry::{HAlign, Rect, Size, VAlign};
use crate::icons::PathCommand;

/// Text styling for one draw call.
#[derive(Clone, Copy, Debug)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub align: HAlign,
    pub valign: VAlign,
    pub rtl: bool,
    pub wrap: bool,
    pub color: Color,
}

impl TextStyle {
    pub fn new(size: f32, color: Color) -> Self {
        Self {
            size,
            weight: 400,
            align: HAlign::Start,
            valign: VAlign::Start,
            rtl: false,
            wrap: true,
            color,
        }
    }

    pub fn weight(mut self, weight: u16) -> Self {
        self.weight = weight;
        self
    }

    pub fn align(mut self, align: HAlign) -> Self {
        self.align = align;
        self
    }

    pub fn valign(mut self, valign: VAlign) -> Self {
        self.valign = valign;
        self
    }

    pub fn rtl(mut self, rtl: bool) -> Self {
        self.rtl = rtl;
        self
    }

    pub fn wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FormatKey {
    size_bits: u32,
    weight: u16,
    align: HAlign,
    valign: VAlign,
    rtl: bool,
    wrap: bool,
}

fn color_f(color: Color) -> D2D1_COLOR_F {
    let [r, g, b, a] = color.to_f32();
    D2D1_COLOR_F { r, g, b, a }
}

fn rect_f(rect: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: rect.x,
        top: rect.y,
        right: rect.right(),
        bottom: rect.bottom(),
    }
}

/// One layered-window surface: memory DC + DIB + DC render target.
struct LayeredSurface {
    target: ID2D1DCRenderTarget,
    memory_dc: HDC,
    bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    previous: HGDIOBJ,
}

impl LayeredSurface {
    fn create(factory: &ID2D1Factory, width: u32, height: u32, dpi: f32) -> Result<Self, String> {
        let width = width.max(1);
        let height = height.max(1);
        // SAFETY: all handles are checked and kept alive inside the surface; the DIB is selected
        // into the memory DC and restored on drop.
        unsafe {
            let memory_dc = CreateCompatibleDC(None);
            if memory_dc.is_invalid() {
                return Err("CreateCompatibleDC failed".into());
            }
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width as i32;
            info.bmiHeader.biHeight = -(height as i32);
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB.0;
            let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
            let bitmap = match CreateDIBSection(
                Some(memory_dc),
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            ) {
                Ok(bitmap) => bitmap,
                Err(error) => {
                    let _ = DeleteDC(memory_dc);
                    return Err(format!("CreateDIBSection: {error}"));
                }
            };
            let previous = SelectObject(memory_dc, HGDIOBJ(bitmap.0));

            let properties = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let target = match factory.CreateDCRenderTarget(&properties) {
                Ok(target) => target,
                Err(error) => {
                    SelectObject(memory_dc, previous);
                    let _ = DeleteObject(HGDIOBJ(bitmap.0));
                    let _ = DeleteDC(memory_dc);
                    return Err(format!("CreateDCRenderTarget: {error}"));
                }
            };
            let bounds = RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            };
            if let Err(error) = target.BindDC(memory_dc, &bounds) {
                SelectObject(memory_dc, previous);
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                let _ = DeleteDC(memory_dc);
                return Err(format!("BindDC: {error}"));
            }
            Ok(Self {
                target,
                memory_dc,
                bitmap,
                previous,
            })
        }
    }

    /// Presents the DIB on the layered window at its current screen position.
    fn present(&self, hwnd: HWND) -> Result<(), String> {
        // SAFETY: the window is a valid layered window created by the same thread; the memory DC
        // holds the premultiplied DIB of exactly the window size.
        unsafe {
            let mut window_rect = RECT::default();
            GetWindowRect(hwnd, &mut window_rect).map_err(|e| format!("GetWindowRect: {e}"))?;
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                return Err("GetDC failed".into());
            }
            let destination = POINT {
                x: window_rect.left,
                y: window_rect.top,
            };
            // A window embedded in the taskbar is a child window: `UpdateLayeredWindow` then
            // measures the destination in the *parent's* client coordinates, so the screen
            // position above would push it out of place. Pass no destination for children and
            // let `SetWindowPos` keep deciding where the window sits.
            let is_child = (GetWindowLongPtrW(hwnd, GWL_STYLE) as u32) & WS_CHILD.0 != 0;
            let size = SIZE {
                cx: (window_rect.right - window_rect.left).max(1),
                cy: (window_rect.bottom - window_rect.top).max(1),
            };
            let source = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let result = UpdateLayeredWindow(
                hwnd,
                Some(screen_dc),
                if is_child { None } else { Some(&destination) },
                Some(&size),
                Some(self.memory_dc),
                Some(&source),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            ReleaseDC(None, screen_dc);
            result.map_err(|e| format!("UpdateLayeredWindow: {e}"))
        }
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        // SAFETY: restores the original bitmap and releases every GDI object exactly once.
        unsafe {
            SelectObject(self.memory_dc, self.previous);
            let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            let _ = DeleteDC(self.memory_dc);
        }
    }
}

enum Surface {
    Hwnd(ID2D1HwndRenderTarget),
    Layered(LayeredSurface),
}

/// Direct2D render target and DirectWrite factory for a single window.
pub struct Painter {
    hwnd: HWND,
    factory: ID2D1Factory,
    surface: Surface,
    dwrite: IDWriteFactory,
    dpi: f32,
    size: Size,
    brushes: HashMap<Color, ID2D1SolidColorBrush>,
    formats: HashMap<FormatKey, IDWriteTextFormat>,
}

impl Painter {
    /// HWND-backed painter (ordinary windows). The window must have a non-zero client area.
    pub fn new(hwnd: HWND, dpi: f32, grayscale_text: bool) -> Result<Self, String> {
        let (factory, dwrite) = create_factories()?;
        let (target, size) = create_hwnd_target(&factory, hwnd, dpi)?;
        unsafe {
            target.SetTextAntialiasMode(if grayscale_text {
                D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE
            } else {
                D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE
            })
        };
        Ok(Self {
            hwnd,
            factory,
            surface: Surface::Hwnd(target),
            dwrite,
            dpi,
            size,
            brushes: HashMap::new(),
            formats: HashMap::new(),
        })
    }

    /// Layered (per-pixel alpha) painter for the widget, popup and toast windows.
    pub fn new_layered(hwnd: HWND, width: u32, height: u32, dpi: f32) -> Result<Self, String> {
        let (factory, dwrite) = create_factories()?;
        let layered = LayeredSurface::create(&factory, width, height, dpi)?;
        unsafe {
            layered
                .target
                .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE)
        };
        Ok(Self {
            hwnd,
            factory,
            surface: Surface::Layered(layered),
            dwrite,
            dpi,
            size: Size::new(width as f32 * 96.0 / dpi, height as f32 * 96.0 / dpi),
            brushes: HashMap::new(),
            formats: HashMap::new(),
        })
    }

    fn target(&self) -> &ID2D1RenderTarget {
        match &self.surface {
            Surface::Hwnd(target) => target,
            Surface::Layered(layered) => &layered.target,
        }
    }

    pub fn dpi(&self) -> f32 {
        self.dpi
    }

    /// Logical (DIP) client size.
    pub fn size(&self) -> Size {
        self.size
    }

    /// Updates the pixel size after a resize / DPI change.
    pub fn resize(&mut self, pixel_width: u32, pixel_height: u32, dpi: f32) -> Result<(), String> {
        self.dpi = dpi;
        self.size = Size::new(
            pixel_width as f32 * 96.0 / dpi,
            pixel_height as f32 * 96.0 / dpi,
        );
        self.brushes.clear();
        self.formats.clear();
        match &mut self.surface {
            Surface::Hwnd(target) => {
                // SAFETY: pixel dimensions are non-zero and the target is alive.
                unsafe {
                    target
                        .Resize(&windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                            width: pixel_width.max(1),
                            height: pixel_height.max(1),
                        })
                        .map_err(|e| format!("Resize: {e}"))?;
                    target.SetDpi(dpi, dpi);
                }
                Ok(())
            }
            Surface::Layered(layered) => {
                let replacement =
                    LayeredSurface::create(&self.factory, pixel_width, pixel_height, dpi)?;
                let _ = std::mem::replace(layered, replacement);
                unsafe {
                    layered
                        .target
                        .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE)
                };
                Ok(())
            }
        }
    }

    /// Starts a drawing pass.
    pub fn begin(&mut self) -> bool {
        // SAFETY: BeginDraw/EndDraw are paired by the caller through `end`.
        unsafe {
            self.target().BeginDraw();
        }
        true
    }

    /// Ends the drawing pass (and presents layered surfaces). Returns false when the render
    /// target must be recreated.
    pub fn end(&mut self) -> bool {
        // SAFETY: matches the preceding BeginDraw.
        let result = unsafe { self.target().EndDraw(None, None) };
        if result.is_err() {
            return false;
        }
        if let Surface::Layered(layered) = &self.surface {
            if layered.present(self.hwnd).is_err() {
                return false;
            }
        }
        true
    }

    pub fn clear(&mut self, color: Color) {
        let value = color_f(color);
        // SAFETY: the local color struct outlives the call.
        unsafe {
            self.target().Clear(Some(&value));
        }
    }

    fn brush(&mut self, color: Color) -> ID2D1SolidColorBrush {
        if let Some(brush) = self.brushes.get(&color) {
            return brush.clone();
        }
        let value = color_f(color);
        let target = self.target();
        // SAFETY: the color pointer is valid for the call; the returned brush is cached and
        // released with the painter.
        let brush = unsafe {
            target
                .CreateSolidColorBrush(&value, None)
                .expect("CreateSolidColorBrush")
        };
        self.brushes.insert(color, brush.clone());
        brush
    }

    pub fn fill_rect(&mut self, rect: Rect, color: Color) {
        let brush = self.brush(color);
        let value = rect_f(rect);
        // SAFETY: brush and rect are alive during the call.
        unsafe {
            self.target().FillRectangle(&value, &brush);
        }
    }

    pub fn fill_round_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        let brush = self.brush(color);
        let value = D2D1_ROUNDED_RECT {
            rect: rect_f(rect),
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: as above.
        unsafe {
            self.target().FillRoundedRectangle(&value, &brush);
        }
    }

    /// Vertical linear gradient inside a rounded rectangle.
    pub fn fill_round_rect_gradient(&mut self, rect: Rect, radius: f32, top: Color, bottom: Color) {
        if top == bottom {
            self.fill_round_rect(rect, radius, top);
            return;
        }
        // SAFETY: stops and property structs are locals that outlive the calls; the gradient
        // resources are released with the target.
        unsafe {
            let target = self.target();
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color_f(top),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color_f(bottom),
                },
            ];
            let Ok(collection) =
                target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            else {
                return;
            };
            let properties = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 {
                    x: rect.x,
                    y: rect.y,
                },
                endPoint: Vector2 {
                    x: rect.x,
                    y: rect.bottom(),
                },
            };
            let Ok(brush) = target.CreateLinearGradientBrush(&properties, None, &collection) else {
                return;
            };
            let value = D2D1_ROUNDED_RECT {
                rect: rect_f(rect),
                radiusX: radius,
                radiusY: radius,
            };
            target.FillRoundedRectangle(&value, &brush);
        }
    }

    pub fn stroke_round_rect(&mut self, rect: Rect, radius: f32, color: Color, width: f32) {
        let brush = self.brush(color);
        let value = D2D1_ROUNDED_RECT {
            rect: rect_f(rect),
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: as above.
        unsafe {
            self.target()
                .DrawRoundedRectangle(&value, &brush, width, None);
        }
    }

    pub fn stroke_rect(&mut self, rect: Rect, color: Color, width: f32) {
        let brush = self.brush(color);
        let value = rect_f(rect);
        // SAFETY: as above.
        unsafe {
            self.target().DrawRectangle(&value, &brush, width, None);
        }
    }

    pub fn fill_ellipse(&mut self, center: (f32, f32), rx: f32, ry: f32, color: Color) {
        let brush = self.brush(color);
        let value = D2D1_ELLIPSE {
            point: Vector2 {
                x: center.0,
                y: center.1,
            },
            radiusX: rx,
            radiusY: ry,
        };
        // SAFETY: as above.
        unsafe {
            self.target().FillEllipse(&value, &brush);
        }
    }

    pub fn stroke_ellipse(
        &mut self,
        center: (f32, f32),
        rx: f32,
        ry: f32,
        color: Color,
        width: f32,
    ) {
        let brush = self.brush(color);
        let value = D2D1_ELLIPSE {
            point: Vector2 {
                x: center.0,
                y: center.1,
            },
            radiusX: rx,
            radiusY: ry,
        };
        // SAFETY: as above.
        unsafe {
            self.target().DrawEllipse(&value, &brush, width, None);
        }
    }

    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), color: Color, width: f32) {
        let brush = self.brush(color);
        // SAFETY: points are plain values and the brush is alive.
        unsafe {
            self.target().DrawLine(
                Vector2 {
                    x: from.0,
                    y: from.1,
                },
                Vector2 { x: to.0, y: to.1 },
                &brush,
                width,
                None,
            );
        }
    }

    pub fn polyline(&mut self, points: &[(f32, f32)], color: Color, width: f32) {
        for pair in points.windows(2) {
            self.line(pair[0], pair[1], color, width);
        }
    }

    pub fn fill_polygon(&mut self, points: &[(f32, f32)], color: Color) {
        if points.len() < 3 {
            return;
        }
        let path = crate::icons::polygon_path(points);
        self.fill_path(&path, color);
    }

    pub fn stroke_path(&mut self, commands: &[PathCommand], color: Color, width: f32) {
        let Some(geometry) = self.build_geometry(commands) else {
            return;
        };
        let brush = self.brush(color);
        // SAFETY: geometry is closed and the brush alive during the call.
        unsafe {
            self.target().DrawGeometry(&geometry, &brush, width, None);
        }
    }

    pub fn fill_path(&mut self, commands: &[PathCommand], color: Color) {
        let Some(geometry) = self.build_geometry(commands) else {
            return;
        };
        let brush = self.brush(color);
        // SAFETY: geometry is closed and the brush alive during the call.
        unsafe {
            self.target().FillGeometry(
                &geometry,
                &brush,
                None::<&windows::Win32::Graphics::Direct2D::ID2D1Brush>,
            );
        }
    }

    fn build_geometry(
        &self,
        commands: &[PathCommand],
    ) -> Option<windows::Win32::Graphics::Direct2D::ID2D1PathGeometry> {
        if commands.is_empty() {
            return None;
        }
        // SAFETY: every command maps to a legal sink operation and the sink is closed before the
        // geometry is returned.
        unsafe {
            let geometry = self.factory.CreatePathGeometry().ok()?;
            let sink = geometry.Open().ok()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            let mut figure_open = false;
            for command in commands {
                match *command {
                    PathCommand::MoveTo(x, y) => {
                        if figure_open {
                            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        }
                        sink.BeginFigure(Vector2 { x, y }, D2D1_FIGURE_BEGIN_FILLED);
                        figure_open = true;
                    }
                    PathCommand::LineTo(x, y) => {
                        if figure_open {
                            sink.AddLine(Vector2 { x, y });
                        }
                    }
                    PathCommand::Arc {
                        rx,
                        ry,
                        sweep_clockwise,
                        large_arc,
                        end,
                    } => {
                        if figure_open {
                            sink.AddArc(&D2D1_ARC_SEGMENT {
                                point: Vector2 { x: end.0, y: end.1 },
                                size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                                    width: rx,
                                    height: ry,
                                },
                                rotationAngle: 0.0,
                                sweepDirection: if sweep_clockwise {
                                    D2D1_SWEEP_DIRECTION_CLOCKWISE
                                } else {
                                    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                                },
                                arcSize: if large_arc {
                                    D2D1_ARC_SIZE_LARGE
                                } else {
                                    D2D1_ARC_SIZE_SMALL
                                },
                            });
                        }
                    }
                    PathCommand::Close => {
                        if figure_open {
                            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                            figure_open = false;
                        }
                    }
                }
            }
            if figure_open {
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            }
            sink.Close().ok()?;
            Some(geometry)
        }
    }

    pub fn push_clip(&mut self, rect: Rect) {
        let value = rect_f(rect);
        // SAFETY: clip is popped by the caller (one pop per push).
        unsafe {
            self.target()
                .PushAxisAlignedClip(&value, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    pub fn pop_clip(&mut self) {
        // SAFETY: matches a previous push.
        unsafe {
            self.target().PopAxisAlignedClip();
        }
    }

    fn format(&mut self, style: &TextStyle) -> IDWriteTextFormat {
        let key = FormatKey {
            size_bits: style.size.to_bits(),
            weight: style.weight,
            align: style.align,
            valign: style.valign,
            rtl: style.rtl,
            wrap: style.wrap,
        };
        if let Some(format) = self.formats.get(&key) {
            return format.clone();
        }
        let family = wide_nul("Segoe UI");
        let locale = wide_nul("");
        let alignment: DWRITE_TEXT_ALIGNMENT = match style.align {
            HAlign::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
            HAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            HAlign::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        let paragraph: DWRITE_PARAGRAPH_ALIGNMENT = match style.valign {
            VAlign::Start => DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            VAlign::Center => DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            VAlign::End => DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        };
        let wrapping: DWRITE_WORD_WRAPPING = if style.wrap {
            DWRITE_WORD_WRAPPING_WRAP
        } else {
            DWRITE_WORD_WRAPPING_NO_WRAP
        };
        let reading: DWRITE_READING_DIRECTION = if style.rtl {
            DWRITE_READING_DIRECTION_RIGHT_TO_LEFT
        } else {
            DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
        };
        // SAFETY: all string pointers reference locals that outlive the calls; the created
        // format is cached and released with the painter.
        let format = unsafe {
            let format = self
                .dwrite
                .CreateTextFormat(
                    PCWSTR(family.as_ptr()),
                    None,
                    DWRITE_FONT_WEIGHT(style.weight as i32),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    style.size,
                    PCWSTR(locale.as_ptr()),
                )
                .expect("CreateTextFormat");
            let _ = format.SetTextAlignment(alignment);
            let _ = format.SetParagraphAlignment(paragraph);
            let _ = format.SetWordWrapping(wrapping);
            let _ = format.SetReadingDirection(reading);
            format
        };
        self.formats.insert(key, format.clone());
        format
    }

    fn layout(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: f32,
        max_height: f32,
    ) -> Option<(
        windows::Win32::Graphics::DirectWrite::IDWriteTextLayout,
        DWRITE_TEXT_METRICS,
    )> {
        if text.is_empty() {
            return None;
        }
        let format = self.format(style);
        let text = wide(text);
        // SAFETY: the UTF-16 buffer and format outlive the call; the layout owns copies.
        unsafe {
            let layout = self
                .dwrite
                .CreateTextLayout(&text, &format, max_width.max(1.0), max_height.max(1.0))
                .ok()?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics).ok()?;
            Some((layout, metrics))
        }
    }

    /// Draws text inside `rect`, honouring alignment and wrapping. Returns the measured size.
    pub fn text(&mut self, text: &str, rect: Rect, style: &TextStyle) -> Size {
        let Some((layout, metrics)) = self.layout(text, style, rect.width, rect.height) else {
            return Size::default();
        };
        let brush = self.brush(style.color);
        // SAFETY: layout and brush are alive for the call.
        unsafe {
            self.target().DrawTextLayout(
                Vector2 {
                    x: rect.x,
                    y: rect.y,
                },
                &layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        Size::new(metrics.widthIncludingTrailingWhitespace, metrics.height)
    }

    /// Measures text without drawing (used for layout).
    pub fn measure(&mut self, text: &str, style: &TextStyle, max_width: f32) -> Size {
        let Some((_, metrics)) = self.layout(text, style, max_width, 10_000.0) else {
            return Size::default();
        };
        Size::new(metrics.widthIncludingTrailingWhitespace, metrics.height)
    }

    /// Height of one line of text at the given size/weight.
    pub fn line_height(&mut self, size: f32, weight: u16) -> f32 {
        let style = TextStyle::new(size, Color::WHITE)
            .weight(weight)
            .wrap(false);
        self.measure("Ag", &style, 10_000.0).height
    }
}

fn create_factories() -> Result<(ID2D1Factory, IDWriteFactory), String> {
    // SAFETY: factory creation needs only the single-threaded option; the returned COM
    // interfaces are kept alive by the painter.
    let factory: ID2D1Factory = unsafe {
        D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
            .map_err(|e| format!("D2D1CreateFactory: {e}"))?
    };
    // SAFETY: DirectWrite factory creation with a shared factory type.
    let dwrite: IDWriteFactory = unsafe {
        DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
            .map_err(|e| format!("DWriteCreateFactory: {e}"))?
    };
    Ok((factory, dwrite))
}

fn create_hwnd_target(
    factory: &ID2D1Factory,
    hwnd: HWND,
    dpi: f32,
) -> Result<(ID2D1HwndRenderTarget, Size), String> {
    let mut client = RECT::default();
    // SAFETY: `client` is a valid out pointer for the window's client rect.
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut client);
    }
    let pixel_width = (client.right - client.left).max(1) as u32;
    let pixel_height = (client.bottom - client.top).max(1) as u32;
    let target_properties = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_IGNORE,
        },
        dpiX: dpi,
        dpiY: dpi,
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
    };
    let hwnd_properties = D2D1_HWND_RENDER_TARGET_PROPERTIES {
        hwnd,
        pixelSize: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
            width: pixel_width,
            height: pixel_height,
        },
        presentOptions: D2D1_PRESENT_OPTIONS_NONE,
    };
    // SAFETY: both property structs are initialized and outlive the call; the target keeps a
    // reference to the HWND, which the owner keeps alive for the painter's lifetime.
    let target = unsafe {
        factory
            .CreateHwndRenderTarget(&target_properties, &hwnd_properties)
            .map_err(|e| format!("CreateHwndRenderTarget: {e}"))?
    };
    Ok((
        target,
        Size::new(
            pixel_width as f32 * 96.0 / dpi,
            pixel_height as f32 * 96.0 / dpi,
        ),
    ))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// UTF-16 with a terminating NUL for `PCWSTR` parameters.
fn wide_nul(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}
