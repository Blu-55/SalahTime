//! Strict Rust taskbar hosting: Discover → Measure → Embed → Place → Detach → Recreate → ShutDown.
//!
//! The widget is a small layered window that is **embedded into Explorer's taskbar window**:
//! it is re-parented into `Shell_TrayWnd` (style changed from `WS_POPUP` to `WS_CHILD`) and placed
//! immediately to the left of the notification area (`TrayNotifyWnd`). Because it is a real child
//! of the taskbar it moves, hides and stacks with the taskbar (full-screen apps, auto-hide, DPI
//! changes) instead of floating above it as a topmost window. Nothing is injected into Explorer
//! and no DLL is loaded into it; the widget only draws its own pixels
//! (`UpdateLayeredWindow` + per-pixel alpha).
//!
//! The widget sits on one of three sides, chosen in Settings: **center** (the free gap closest
//! to the middle of the taskbar — the default) or **right** (immediately left of the
//! notification area) or **left** (the first free gap from the taskbar's left edge).
//!
//! The widget is never placed over a taskbar button. UI Automation reports the real buttons
//! (Start, pinned and running apps, widgets); when there is not enough free room left of the
//! notification area the widget shrinks to its minimum width and, if that still does not fit, it
//! stays hidden (the tray icon remains available).
//!
//! All rectangles here are physical pixels. A rectangle relative to the taskbar is in the
//! taskbar's client coordinates, which for `Shell_TrayWnd` (no frame) equal its window rectangle
//! minus its top-left corner.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GWL_STYLE, GetParent, GetWindowRect, HWND_TOP, IsWindow, SW_HIDE,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SetParent, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    WS_CHILD, WS_CLIPSIBLINGS, WS_POPUP, WS_VISIBLE,
};
use windows::core::PCWSTR;

mod uia;

/// A rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// A candidate widget position (pixels, relative to the taskbar's top-left).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn overlaps(&self, other: &Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.y + other.height
            && other.y < self.y + self.height
    }
}

/// Finds the leftmost gap of at least `widget` size that does not overlap any occupied rect.
/// Candidate x positions are 0 and the right edge of each occupied rect, so the first fit
/// wins (left-edge docking preference).
pub fn choose_slot(taskbar: &Rect, occupied: &[Rect], widget: (f32, f32)) -> Option<Slot> {
    let (widget_w, widget_h) = widget;
    if widget_w <= 0.0 || widget_h <= 0.0 || widget_w > taskbar.width || widget_h > taskbar.height {
        return None;
    }
    let mut candidates: Vec<f32> = vec![0.0];
    for rect in occupied {
        let edge = rect.right();
        if edge > 0.0 {
            candidates.push(edge);
        }
    }
    candidates.sort_by(|a, b| a.partial_cmp(b).unwrap());
    for x in candidates {
        if x + widget_w > taskbar.width {
            continue;
        }
        let candidate = Rect::new(x, 0.0, widget_w, widget_h);
        let overlaps = occupied
            .iter()
            .any(|rect| candidate.overlaps(&Rect::new(rect.x, 0.0, rect.width, taskbar.height)));
        if !overlaps {
            return Some(Slot {
                x,
                y: 0.0,
                width: widget_w,
                height: widget_h,
            });
        }
    }
    None
}

/// Gap between the widget and the notification area, in 96-dpi pixels.
const TRAY_GAP: f32 = 8.0;
/// The widget never shrinks below this width (96-dpi pixels); below it, it stays hidden.
const MIN_WIDGET_WIDTH: f32 = 150.0;

/// Pure placement: the widget sits immediately left of the notification area, vertically centred.
///
/// `occupied` are the real taskbar buttons (taskbar-relative). The widget's left edge may not
/// reach the nearest button left of the tray; when the preferred width does not fit it shrinks
/// down to `min_width`, and below that there is no slot.
pub fn place_beside_tray(
    taskbar: &Rect,
    tray: &Rect,
    occupied: &[Rect],
    widget: (f32, f32),
    gap: f32,
    min_width: f32,
) -> Option<Slot> {
    let (preferred_width, height) = widget;
    if tray.width < 1.0
        || tray.height < 1.0
        || preferred_width <= 0.0
        || height <= 0.0
        || height > taskbar.height
    {
        return None;
    }
    let right_edge = tray.x - gap;
    if right_edge <= 0.0 {
        return None;
    }
    let y = ((taskbar.height - height) / 2.0).max(0.0);
    // Nearest button edge to the left of the tray. A button straddling the right edge leaves
    // negative room, which correctly yields no slot.
    let left_limit = occupied
        .iter()
        .filter(|rect| rect.x < right_edge && rect.y < y + height && rect.y + rect.height > y)
        .map(Rect::right)
        .fold(0.0_f32, f32::max);
    let available = right_edge - left_limit;
    let width = preferred_width.min(available);
    if width < min_width.min(preferred_width) {
        return None;
    }
    Some(Slot {
        x: right_edge - width,
        y,
        width,
        height,
    })
}

/// Fallback when the notification area cannot be measured (for example while it is still
/// zero-sized at start-up): the right-most free gap of at least `min_width` that does not touch
/// any button, keeping `gap` clear on both sides.
pub fn place_rightmost(
    taskbar: &Rect,
    occupied: &[Rect],
    widget: (f32, f32),
    gap: f32,
    min_width: f32,
) -> Option<Slot> {
    let (preferred_width, height) = widget;
    if preferred_width <= 0.0 || height <= 0.0 || height > taskbar.height {
        return None;
    }
    let y = ((taskbar.height - height) / 2.0).max(0.0);
    let in_band = |rect: &&Rect| rect.y < y + height && rect.y + rect.height > y;

    let mut edges: Vec<f32> = vec![taskbar.width];
    edges.extend(occupied.iter().filter(in_band).map(|rect| rect.x));
    edges.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));

    for edge in edges {
        // A button covering this edge makes it unusable.
        if occupied
            .iter()
            .filter(in_band)
            .any(|rect| rect.x < edge - 0.5 && rect.right() > edge + 0.5)
        {
            continue;
        }
        let right_edge = edge - gap;
        let left_limit = occupied
            .iter()
            .filter(in_band)
            .filter(|rect| rect.right() <= edge + 0.5)
            .map(|rect| rect.right() + gap)
            .fold(0.0_f32, f32::max);
        let available = right_edge - left_limit;
        let width = preferred_width.min(available);
        if width >= min_width.min(preferred_width) && width > 0.0 {
            return Some(Slot {
                x: right_edge - width,
                y,
                width,
                height,
            });
        }
    }
    None
}

/// Which side of the taskbar the widget is docked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    /// The first free gap from the left edge of the taskbar.
    Left,
    /// The free gap closest to the middle of the taskbar (the default).
    #[default]
    Center,
    /// Immediately left of the notification area.
    Right,
}

/// Pure placement for the left side: the leftmost gap (scanning from the left edge) that fits
/// the widget without touching a button, keeping `gap` clear of every button.
///
/// `right_limit` is the x the widget may not pass (the notification area's left edge minus the
/// gap, or the taskbar's right edge). When the preferred width does not fit a gap it shrinks down
/// to `min_width`; below that the gap is skipped and, if no gap works, there is no slot.
pub fn place_left(
    taskbar: &Rect,
    right_limit: f32,
    occupied: &[Rect],
    widget: (f32, f32),
    gap: f32,
    min_width: f32,
) -> Option<Slot> {
    let (preferred_width, height) = widget;
    if preferred_width <= 0.0 || height <= 0.0 || height > taskbar.height || right_limit <= 0.0 {
        return None;
    }
    let y = ((taskbar.height - height) / 2.0).max(0.0);
    let mut buttons: Vec<Rect> = occupied
        .iter()
        .filter(|rect| {
            rect.y < y + height
                && rect.y + rect.height > y
                && rect.right() > 0.0
                && rect.x < right_limit
        })
        .copied()
        .collect();
    buttons.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));

    let fits = |start: f32, end: f32| -> Option<Slot> {
        let available = end - start;
        let width = preferred_width.min(available);
        if width > 0.0 && width >= min_width.min(preferred_width) {
            Some(Slot {
                x: start,
                y,
                width,
                height,
            })
        } else {
            None
        }
    };

    let mut start = 0.0_f32;
    for button in &buttons {
        if let Some(slot) = fits(start, button.x - gap) {
            return Some(slot);
        }
        start = start.max(button.right() + gap);
    }
    fits(start, right_limit)
}

/// Pure placement for the centre: the free gap whose centre is closest to the middle of the
/// taskbar, with the widget centred inside that gap, never touching a button and keeping `gap`
/// clear of every button.
///
/// `right_limit` is the x the widget may not pass (the notification area's left edge minus the
/// gap, or the taskbar's right edge). When the preferred width does not fit the chosen gap it
/// shrinks down to `min_width`; a gap that cannot fit `min_width` is skipped. Returns `None`
/// when no gap fits at all.
pub fn place_center(
    taskbar: &Rect,
    right_limit: f32,
    occupied: &[Rect],
    widget: (f32, f32),
    gap: f32,
    min_width: f32,
) -> Option<Slot> {
    let (preferred_width, height) = widget;
    if preferred_width <= 0.0 || height <= 0.0 || height > taskbar.height || right_limit <= 0.0 {
        return None;
    }
    let y = ((taskbar.height - height) / 2.0).max(0.0);
    let mut buttons: Vec<Rect> = occupied
        .iter()
        .filter(|rect| {
            rect.y < y + height
                && rect.y + rect.height > y
                && rect.right() > 0.0
                && rect.x < right_limit
        })
        .copied()
        .collect();
    buttons.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));

    // All free gaps between the buttons, from the left edge up to `right_limit`.
    let mut gaps: Vec<(f32, f32)> = Vec::new();
    let mut start = 0.0_f32;
    for button in &buttons {
        if button.x - gap > start {
            gaps.push((start, button.x - gap));
        }
        start = start.max(button.right() + gap);
    }
    if right_limit > start {
        gaps.push((start, right_limit));
    }

    let centre = taskbar.width / 2.0;
    let mut best: Option<Slot> = None;
    let mut best_distance = f32::INFINITY;
    for (gap_start, gap_end) in gaps {
        let available = gap_end - gap_start;
        let width = preferred_width.min(available);
        if width <= 0.0 || width < min_width.min(preferred_width) {
            continue;
        }
        // Centre the widget inside its gap; the middle gap is centred on the taskbar, so this
        // puts the widget exactly in the middle when the middle is free.
        let x = gap_start + (available - width) / 2.0;
        let distance = (x + width / 2.0 - centre).abs();
        if distance < best_distance {
            best_distance = distance;
            best = Some(Slot {
                x,
                y,
                width,
                height,
            });
        }
    }
    best
}

/// Owns the attachment of one widget window to the taskbar.
pub struct TaskbarHost {
    taskbar: Option<HWND>,
    widget: Option<HWND>,
    /// The taskbar the widget has been re-parented into (changes after an Explorer restart).
    embedded_in: Option<HWND>,
    taskbar_rect: Rect,
    scale: f32,
    widget_size: (f32, f32),
    /// Screen-coordinate slot (used to position the popup above the widget).
    slot: Option<Slot>,
    /// Taskbar-client-coordinate slot (used to move the child window).
    client_slot: Option<Slot>,
    /// Counts follow-up ticks while docked left, to re-check the buttons every few seconds.
    left_check: u32,
    side: Side,
    /// The notification area's last measured x (the right-side widget follows the tray).
    last_tray_x: Option<f32>,
    /// Background UIA measurement worker. All cross-process UI Automation runs on its own
    /// thread; the UI thread only reads the published cache and never blocks on Explorer.
    measurements: uia::MeasurementHandle,
}

impl Default for TaskbarHost {
    fn default() -> Self {
        Self {
            taskbar: None,
            widget: None,
            embedded_in: None,
            taskbar_rect: Rect::default(),
            scale: 1.0,
            widget_size: (0.0, 0.0),
            slot: None,
            client_slot: None,
            left_check: 0,
            side: Side::default(),
            last_tray_x: None,
            measurements: uia::MeasurementHandle::spawn(),
        }
    }
}

impl core::fmt::Debug for TaskbarHost {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TaskbarHost")
            .field("taskbar", &self.taskbar)
            .field("widget", &self.widget)
            .field("embedded_in", &self.embedded_in)
            .field("taskbar_rect", &self.taskbar_rect)
            .field("scale", &self.scale)
            .field("widget_size", &self.widget_size)
            .field("slot", &self.slot)
            .field("client_slot", &self.client_slot)
            .field("left_check", &self.left_check)
            .field("side", &self.side)
            .field("last_tray_x", &self.last_tray_x)
            .finish_non_exhaustive()
    }
}

impl TaskbarHost {
    pub fn new() -> Self {
        Self::default()
    }

    /// True when the OS build supports the in-taskbar widget (Windows 11 24H2 / 26100+).
    pub fn is_supported() -> bool {
        os_build_number().is_some_and(|build| build >= 26100)
    }

    pub fn taskbar(&self) -> Option<HWND> {
        self.taskbar
    }

    /// Chooses the side of the taskbar. Call [`TaskbarHost::update_layout`] afterwards to move an
    /// already attached widget.
    pub fn set_side(&mut self, side: Side) {
        self.side = side;
    }

    pub fn side(&self) -> Side {
        self.side
    }

    /// The widget's slot in **screen** coordinates.
    pub fn slot(&self) -> Option<Slot> {
        self.slot
    }

    pub fn taskbar_rect(&self) -> Rect {
        self.taskbar_rect
    }

    /// Finds the primary taskbar window.
    pub fn discover(&mut self) -> Result<(), String> {
        let class = wide("Shell_TrayWnd");
        let taskbar = unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) }
            .map_err(|e| format!("Shell_TrayWnd not found: {e}"))?;
        self.taskbar = Some(taskbar);
        // Aim the background measurer at this taskbar (and re-aim it after an Explorer
        // restart, when the old handle has gone stale).
        self.measurements.set_taskbar(taskbar.0 as isize);
        Ok(())
    }

    /// Measures the taskbar and picks the widget size for the current DPI.
    pub fn measure(&mut self, widget: HWND) -> Result<(), String> {
        let taskbar = self
            .taskbar
            .ok_or_else(|| "taskbar not discovered".to_string())?;
        let mut rect = RECT::default();
        unsafe { GetWindowRect(taskbar, &mut rect) }
            .map_err(|e| format!("GetWindowRect(taskbar): {e}"))?;
        self.taskbar_rect = Rect::new(
            rect.left as f32,
            rect.top as f32,
            (rect.right - rect.left) as f32,
            (rect.bottom - rect.top) as f32,
        );
        let dpi = unsafe { GetDpiForWindow(taskbar) }.max(96) as f32;
        self.scale = dpi / 96.0;
        let height =
            (48.0 * self.scale).min((self.taskbar_rect.height - 8.0 * self.scale).max(24.0));
        self.widget_size = (196.0 * self.scale, height);
        self.widget = Some(widget);
        Ok(())
    }

    /// The notification area (`TrayNotifyWnd`) relative to the taskbar, or `None` while it is
    /// missing or still zero-sized (start-up, Explorer restart).
    fn tray_rect(&self) -> Option<Rect> {
        let taskbar = self.taskbar?;
        let class = wide("TrayNotifyWnd");
        // SAFETY: `taskbar` is the Shell_TrayWnd handle found by `discover`; the call only reads.
        let tray =
            unsafe { FindWindowExW(Some(taskbar), None, PCWSTR(class.as_ptr()), PCWSTR::null()) }
                .ok()?;
        let mut rect = RECT::default();
        // SAFETY: `tray` was just returned by the system.
        unsafe { GetWindowRect(tray, &mut rect) }.ok()?;
        let width = (rect.right - rect.left) as f32;
        let height = (rect.bottom - rect.top) as f32;
        if width < 1.0 || height < 1.0 {
            return None;
        }
        Some(Rect::new(
            rect.left as f32 - self.taskbar_rect.x,
            rect.top as f32 - self.taskbar_rect.y,
            width,
            height,
        ))
    }

    /// Real taskbar buttons (Start, apps, widgets, tray buttons) relative to the taskbar's
    /// top-left corner, from the background UI Automation cache. Empty when nothing has been
    /// measured yet.
    ///
    /// This never calls into Explorer synchronously: the rectangles come from the background
    /// worker, which refreshes them every couple of seconds. A one-or-two-second-old snapshot
    /// is fine for placement (the widget only has to avoid buttons, not track them live), and
    /// it means the UI thread can never hang on a busy or hung taskbar.
    ///
    /// Child windows are deliberately not used: Windows 11 draws everything inside one XAML
    /// bridge, and some helper windows span large areas without being visible content.
    pub fn occupied(&self) -> Vec<Rect> {
        if self.taskbar.is_none() {
            return Vec::new();
        }
        let mut occupied: Vec<Rect> = Vec::new();
        for rect in self.measurements.latest() {
            let relative = Rect::new(
                rect.x - self.taskbar_rect.x,
                rect.y - self.taskbar_rect.y,
                rect.width,
                rect.height,
            );
            let inside = relative.x + relative.width > 0.0
                && relative.x < self.taskbar_rect.width
                && relative.y + relative.height > 0.0
                && relative.y < self.taskbar_rect.height;
            let spans_taskbar = relative.width >= self.taskbar_rect.width - 2.0;
            let duplicate = occupied.iter().any(|existing| {
                (existing.x - relative.x).abs() < 0.5
                    && (existing.y - relative.y).abs() < 0.5
                    && (existing.width - relative.width).abs() < 0.5
                    && (existing.height - relative.height).abs() < 0.5
            });
            if inside && !spans_taskbar && !duplicate {
                occupied.push(relative);
            }
        }
        occupied
    }

    /// The slot for the current side, or `None` when there is no room.
    fn compute_slot(&self, occupied: &[Rect]) -> Option<Slot> {
        let bounds = Rect::new(0.0, 0.0, self.taskbar_rect.width, self.taskbar_rect.height);
        let gap = TRAY_GAP * self.scale;
        let min_width = MIN_WIDGET_WIDTH * self.scale;
        match self.side {
            Side::Right => match self.tray_rect() {
                Some(tray) => {
                    // Next to the tray is the preferred spot; when Windows' own widgets entry
                    // point occupies it (left-aligned taskbar), there is no usable gap between
                    // the pill and the tray, so dock in the next free gap left of the pill
                    // instead of disappearing. The tray rectangle itself joins the occupied
                    // list, so the fallback never lands on the tray even when UIA reports no
                    // buttons for the tray icons.
                    place_beside_tray(&bounds, &tray, occupied, self.widget_size, gap, min_width)
                        .or_else(|| {
                            let mut with_tray = occupied.to_vec();
                            with_tray.push(tray);
                            place_rightmost(
                                &bounds,
                                &with_tray,
                                self.widget_size,
                                gap,
                                min_width,
                            )
                        })
                }
                None => place_rightmost(&bounds, occupied, self.widget_size, gap, min_width),
            },
            Side::Left => {
                // Without any measured button the left edge may be covered by Start or the
                // widgets button, so wait for a reliable measurement instead of guessing.
                if occupied.is_empty() {
                    return None;
                }
                let right_limit = match self.tray_rect() {
                    Some(tray) => tray.x - gap,
                    None => bounds.width - gap,
                };
                place_left(
                    &bounds,
                    right_limit,
                    occupied,
                    self.widget_size,
                    gap,
                    min_width,
                )
            }
            Side::Center => {
                // Same as the left side: wait for a reliable button measurement before placing.
                if occupied.is_empty() {
                    return None;
                }
                let right_limit = match self.tray_rect() {
                    Some(tray) => tray.x - gap,
                    None => bounds.width - gap,
                };
                place_center(
                    &bounds,
                    right_limit,
                    occupied,
                    self.widget_size,
                    gap,
                    min_width,
                )
            }
        }
    }

    /// Re-parents the widget into the taskbar (once per taskbar window).
    ///
    /// `SetParent` alone does not turn a popup into a child, so the style is changed explicitly.
    fn embed(&mut self, widget: HWND, taskbar: HWND) -> Result<(), String> {
        if self.embedded_in == Some(taskbar) {
            return Ok(());
        }
        // SAFETY: both handles are live windows. `SetParent` returns the previous parent, which
        // is null for a top-level window, so its result is not an error signal; the parent is
        // verified below instead.
        unsafe {
            let _ = SetParent(widget, Some(taskbar));
            let style = (WS_CHILD.0 | WS_VISIBLE.0 | WS_CLIPSIBLINGS.0) as isize;
            SetWindowLongPtrW(widget, GWL_STYLE, style);
        }
        let parented = unsafe { GetParent(widget) }
            .map(|parent| parent == taskbar)
            .unwrap_or(false);
        if !parented {
            return Err("SetParent(widget, Shell_TrayWnd) did not take effect".to_string());
        }
        self.embedded_in = Some(taskbar);
        Ok(())
    }

    /// Chooses the slot, embeds the widget in the taskbar and moves it there.
    pub fn attach(&mut self, widget: HWND) -> Result<Slot, String> {
        if self.taskbar.is_none() {
            self.discover()?;
        }
        self.measure(widget)?;
        let taskbar = self
            .taskbar
            .ok_or_else(|| "taskbar not discovered".to_string())?;
        let occupied = self.occupied();
        let slot = self.compute_slot(&occupied).ok_or_else(|| {
            format!(
                "no free taskbar room on the {:?} side (taskbar {:?}, occupied {:?})",
                self.side, self.taskbar_rect, occupied
            )
        })?;

        self.embed(widget, taskbar)?;

        let x = slot.x.round() as i32;
        let y = slot.y.round() as i32;
        // SAFETY: the widget is a child of the taskbar now; x/y are taskbar-client coordinates.
        // HWND_TOP keeps it above Explorer's XAML bridge among the taskbar's children.
        unsafe {
            SetWindowPos(
                widget,
                Some(HWND_TOP),
                x,
                y,
                slot.width.round() as i32,
                slot.height.round() as i32,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .map_err(|e| format!("SetWindowPos(widget): {e}"))?;
        }
        self.client_slot = Some(slot);
        self.slot = Some(Slot {
            x: self.taskbar_rect.x + x as f32,
            y: self.taskbar_rect.y + y as f32,
            ..slot
        });
        self.last_tray_x = self.tray_rect().map(|tray| tray.x);
        Ok(self.slot.expect("slot was just stored"))
    }

    /// Re-measures after a taskbar layout change and repositions the widget.
    pub fn update_layout(&mut self) -> Result<(), String> {
        let Some(widget) = self.widget else {
            return Ok(());
        };
        self.attach(widget).map(|_| ())
    }

    /// Cheap once-a-second follow-up: keeps the widget glued to the notification area when it
    /// grows or shrinks, and notices a resized taskbar. Returns true when the widget had to be
    /// re-laid-out.
    pub fn reposition(&mut self) -> bool {
        let (Some(widget), Some(taskbar), Some(current)) =
            (self.widget, self.taskbar, self.client_slot)
        else {
            return false;
        };
        // Note: no periodic re-stacking. Forcing the widget back to HWND_TOP every few seconds
        // makes Explorer's taskbar constantly re-evaluate its children and is a known source
        // of taskbar hangs and crashes on Windows 11 24H2. `attach` restacks once when the
        // widget is embedded or moved; after that the child keeps its z-order.
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(taskbar, &mut rect) }.is_err() {
            return false;
        }
        let width = (rect.right - rect.left) as f32;
        let height = (rect.bottom - rect.top) as f32;
        let resized = (width - self.taskbar_rect.width).abs() > 0.5
            || (height - self.taskbar_rect.height).abs() > 0.5
            || (rect.left as f32 - self.taskbar_rect.x).abs() > 0.5
            || (rect.top as f32 - self.taskbar_rect.y).abs() > 0.5;

        // Only the right side is glued to the notification area. The check compares the tray's
        // current position with the position at the last attach, so a widget that is docked one
        // gap further left (behind Windows' own widgets entry point) does not trigger a re-layout
        // and a re-stack on every tick — repeatedly forcing the z-order is a known source of
        // taskbar hangs on Windows 11 24H2.
        let tray_x = if self.side == Side::Right {
            self.tray_rect().map(|tray| tray.x)
        } else {
            None
        };
        let tray_moved = tray_x.is_some() && tray_x != self.last_tray_x;
        if tray_moved {
            self.last_tray_x = tray_x;
        }

        if resized || tray_moved {
            return self.update_layout().is_ok();
        }

        // Docked left or centred, app buttons can grow into the widget (a new app opens, the
        // icons shift). Every few seconds, look at the real buttons and move or hide the widget
        // in time.
        if self.side != Side::Right {
            self.left_check = self.left_check.wrapping_add(1);
            if self.left_check % 3 == 0 {
                let occupied = self.occupied();
                if !occupied.is_empty() {
                    match self.compute_slot(&occupied) {
                        Some(wanted)
                            if (wanted.x - current.x).abs() > 0.5
                                || (wanted.y - current.y).abs() > 0.5
                                || (wanted.width - current.width).abs() > 0.5 =>
                        {
                            return self.update_layout().is_ok();
                        }
                        Some(_) => {}
                        None => {
                            // No room any more: never cover a button. The controller's slower
                            // layout check shows the widget again when room appears.
                            // SAFETY: the widget handle belongs to this process.
                            unsafe {
                                let _ = ShowWindow(widget, SW_HIDE);
                            }
                            self.client_slot = None;
                            self.slot = None;
                            return false;
                        }
                    }
                }
            }
        }

        false
    }

    /// True when the widget window no longer lives in the current taskbar (Explorer restarted:
    /// its child windows were destroyed with the old taskbar) and must be created again.
    ///
    /// After `detach` the widget is un-parented, so a plain hidden widget is not reported as a
    /// rebuild candidate unless it was actually embedded and the taskbar has changed.
    pub fn needs_rebuild(&self) -> bool {
        let (Some(widget), Some(embedded)) = (self.widget, self.embedded_in) else {
            return false;
        };
        let class = wide("Shell_TrayWnd");
        let current = unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) }.ok();
        let alive = unsafe { IsWindow(Some(widget)) }.as_bool();
        !alive || current != Some(embedded)
    }

    /// Detaches the widget from the taskbar slot (the window itself is kept).
    ///
    /// Before the widget can be hidden or destroyed it is un-parented from the taskbar and
    /// turned back into a normal popup. Destroying a window that is still a child of
    /// Explorer's `Shell_TrayWnd` makes Explorer's UI thread process the child-list change and
    /// can hang or crash the taskbar, so the cross-process parent link is always removed first.
    pub fn detach(&mut self) {
        if let Some(widget) = self.widget.take() {
            // SAFETY: the widget handle belongs to this process; the style/parent changes only
            // affect our own window.
            unsafe {
                let _ = ShowWindow(widget, SW_HIDE);
                if self.embedded_in.is_some() {
                    let _ = SetParent(widget, None);
                    let style = (WS_POPUP.0 | WS_CLIPSIBLINGS.0) as isize;
                    SetWindowLongPtrW(widget, GWL_STYLE, style);
                }
            }
        }
        self.slot = None;
        self.client_slot = None;
        self.embedded_in = None;
    }

    /// Re-discovers the taskbar (after an Explorer restart or layout change) and re-attaches.
    pub fn recreate(&mut self) -> Result<(), String> {
        self.taskbar = None;
        self.discover()?;
        match self.widget {
            Some(widget) => self.attach(widget).map(|_| ()),
            None => Ok(()),
        }
    }

    /// Releases the attachment on shutdown.
    pub fn shut_down(&mut self) {
        self.detach();
        self.taskbar = None;
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// OS build number from `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\CurrentBuildNumber`.
fn os_build_number() -> Option<u32> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    let path = wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let name = wide("CurrentBuildNumber");
    let mut key = HKEY::default();
    // SAFETY: the key handle is closed before returning; the buffer is sized for the value.
    unsafe {
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(path.as_ptr()),
            Some(0),
            KEY_READ,
            &mut key,
        )
        .is_err()
        {
            return None;
        }
        let mut buffer = [0u16; 64];
        let mut size = (buffer.len() * 2) as u32;
        let mut kind = REG_SZ;
        let result = RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut kind),
            Some(buffer.as_mut_ptr() as *mut u8),
            Some(&mut size),
        );
        let _ = RegCloseKey(key);
        if result.is_err() {
            return None;
        }
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end]).trim().parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taskbar() -> Rect {
        Rect::new(0.0, 0.0, 1920.0, 48.0)
    }

    fn tray() -> Rect {
        Rect::new(1740.0, 0.0, 180.0, 48.0)
    }

    #[test]
    fn left_side_uses_the_left_edge_when_the_icons_are_centred() {
        // Centred taskbar: Start and pinned apps sit in the middle, the left edge is free.
        let occupied = vec![Rect::new(800.0, 4.0, 320.0, 40.0)];
        let slot =
            place_left(&taskbar(), 1732.0, &occupied, (196.0, 40.0), 8.0, 150.0).expect("slot");
        assert_eq!(slot.x, 0.0);
        assert_eq!(slot.width, 196.0);
        assert_eq!(slot.y, 4.0);
    }

    #[test]
    fn left_side_goes_after_a_widgets_button_at_the_left_edge() {
        let occupied = vec![
            Rect::new(0.0, 4.0, 140.0, 40.0),   // weather / widgets button
            Rect::new(900.0, 4.0, 300.0, 40.0), // centred Start + apps
        ];
        let slot =
            place_left(&taskbar(), 1732.0, &occupied, (196.0, 40.0), 8.0, 150.0).expect("slot");
        assert_eq!(slot.x, 148.0);
        assert_eq!(slot.width, 196.0);
    }

    #[test]
    fn left_side_skips_gaps_that_are_too_small() {
        // Left-aligned taskbar: buttons fill the left; a 60 px gap is too small, so use the
        // gap after the last button.
        let occupied = vec![
            Rect::new(0.0, 4.0, 300.0, 40.0),
            Rect::new(368.0, 4.0, 400.0, 40.0),
        ];
        let slot =
            place_left(&taskbar(), 1732.0, &occupied, (196.0, 40.0), 8.0, 150.0).expect("slot");
        assert_eq!(slot.x, 768.0 + 8.0);
    }

    #[test]
    fn left_side_shrinks_to_fit_a_gap_but_not_below_the_minimum() {
        let occupied = vec![Rect::new(180.0, 4.0, 100.0, 40.0)];
        // Gap 0..172 -> shrinks to 172.
        let slot =
            place_left(&taskbar(), 1732.0, &occupied, (196.0, 40.0), 8.0, 150.0).expect("slot");
        assert_eq!((slot.x, slot.width), (0.0, 172.0));
        // Gap 0..120 is below the minimum, so the gap after the button is used instead.
        let tight = vec![Rect::new(128.0, 4.0, 100.0, 40.0)];
        let slot = place_left(&taskbar(), 1732.0, &tight, (196.0, 40.0), 8.0, 150.0).expect("slot");
        assert_eq!(slot.x, 236.0);
    }

    #[test]
    fn left_side_has_no_slot_when_the_taskbar_is_full() {
        let occupied = vec![Rect::new(0.0, 4.0, 1700.0, 40.0)];
        assert!(place_left(&taskbar(), 1732.0, &occupied, (196.0, 40.0), 8.0, 150.0).is_none());
    }

    #[test]
    fn left_side_stays_clear_of_the_notification_area() {
        let slot = place_left(&taskbar(), 100.0, &[], (196.0, 40.0), 8.0, 90.0).expect("slot");
        assert_eq!((slot.x, slot.width), (0.0, 100.0));
    }

    #[test]
    fn host_defaults_to_the_centre_side() {
        let mut host = TaskbarHost::new();
        assert_eq!(host.side(), Side::Center);
        host.set_side(Side::Left);
        assert_eq!(host.side(), Side::Left);
    }

    #[test]
    fn center_side_takes_the_middle_when_it_is_free() {
        // Weather pill at the left edge and tray buttons at the right; the middle is free.
        let occupied = vec![
            Rect::new(0.0, 4.0, 150.0, 40.0),    // widgets / weather button
            Rect::new(1800.0, 4.0, 110.0, 40.0), // tray
        ];
        let slot =
            place_center(&taskbar(), 1792.0, &occupied, (196.0, 40.0), 8.0, 150.0).expect("slot");
        assert_eq!(slot.width, 196.0);
        // Centred in the 158..1792 gap: 158 + (1634 - 196) / 2 = 877.
        assert_eq!(slot.x, 877.0);
        assert_eq!(slot.y, 4.0);
    }

    #[test]
    fn center_side_picks_the_gap_closest_to_the_middle() {
        // Buttons leave two gaps: 150..700 and 900..1792; the taskbar centre is 960, so the
        // right-hand gap wins.
        let occupied = vec![
            Rect::new(0.0, 4.0, 150.0, 40.0),
            Rect::new(700.0, 4.0, 200.0, 40.0),
            Rect::new(1790.0, 4.0, 130.0, 40.0),
        ];
        let slot =
            place_center(&taskbar(), 1782.0, &occupied, (196.0, 40.0), 8.0, 150.0).expect("slot");
        assert_eq!(slot.width, 196.0);
        assert!(slot.x >= 908.0);
        assert!(slot.x + slot.width <= 1782.0);
    }

    #[test]
    fn center_side_skips_gaps_below_the_minimum() {
        // A 44 px hole in the middle is too small; the widget moves to the wide right gap.
        let occupied = vec![
            Rect::new(0.0, 4.0, 840.0, 40.0),
            Rect::new(900.0, 4.0, 60.0, 40.0),
            Rect::new(968.0, 4.0, 400.0, 40.0),
        ];
        let slot =
            place_center(&taskbar(), 1792.0, &occupied, (196.0, 40.0), 8.0, 150.0).expect("slot");
        assert_eq!(slot.width, 196.0);
        // Centred in the 1376..1792 gap: 1376 + (416 - 196) / 2 = 1486.
        assert_eq!(slot.x, 1486.0);
    }

    #[test]
    fn center_side_prefers_the_left_gap_on_a_distance_tie() {
        let occupied = vec![Rect::new(860.0, 4.0, 200.0, 40.0)];
        // Gaps 0..852 and 1068..1920; both gap centres are 534 px from the taskbar centre, so
        // the first (left) gap wins.
        let slot =
            place_center(&taskbar(), 1920.0, &occupied, (196.0, 40.0), 8.0, 150.0).expect("slot");
        assert!(slot.x + slot.width <= 852.0);
        assert_eq!(slot.width, 196.0);
    }

    #[test]
    fn center_side_has_no_slot_when_the_taskbar_is_full() {
        let occupied = vec![Rect::new(0.0, 4.0, 1900.0, 40.0)];
        assert!(place_center(&taskbar(), 1920.0, &occupied, (196.0, 40.0), 8.0, 150.0).is_none());
    }

    #[test]
    fn places_widget_immediately_left_of_tray() {
        let slot =
            place_beside_tray(&taskbar(), &tray(), &[], (196.0, 40.0), 8.0, 150.0).expect("slot");
        assert_eq!(slot.width, 196.0);
        assert_eq!(slot.x, 1740.0 - 8.0 - 196.0);
        assert_eq!(slot.y, 4.0);
    }

    #[test]
    fn rejects_an_empty_tray() {
        let empty = Rect::new(1740.0, 0.0, 0.0, 0.0);
        assert!(place_beside_tray(&taskbar(), &empty, &[], (196.0, 40.0), 8.0, 150.0).is_none());
    }

    #[test]
    fn ignores_buttons_that_are_far_away() {
        // A left-aligned Start menu and a few pinned apps do not matter when there is room.
        let occupied = vec![Rect::new(0.0, 4.0, 400.0, 40.0)];
        let slot = place_beside_tray(&taskbar(), &tray(), &occupied, (196.0, 40.0), 8.0, 150.0)
            .expect("slot");
        assert_eq!(slot.width, 196.0);
    }

    #[test]
    fn shrinks_to_avoid_a_button() {
        // 1740 - 8 = 1732 right edge; a button ends at 1560, leaving 172 px.
        let occupied = vec![Rect::new(1500.0, 4.0, 60.0, 40.0)];
        let slot = place_beside_tray(&taskbar(), &tray(), &occupied, (196.0, 40.0), 8.0, 150.0)
            .expect("slot");
        assert_eq!(slot.width, 172.0);
        assert_eq!(slot.x, 1560.0);
    }

    #[test]
    fn hides_instead_of_covering_buttons() {
        let occupied = vec![Rect::new(1500.0, 4.0, 200.0, 40.0)]; // ends at 1700, leaves 32 px
        assert!(
            place_beside_tray(&taskbar(), &tray(), &occupied, (196.0, 40.0), 8.0, 150.0).is_none()
        );
    }

    #[test]
    fn button_straddling_the_tray_gap_blocks_the_slot() {
        let occupied = vec![Rect::new(1600.0, 4.0, 200.0, 40.0)];
        assert!(
            place_beside_tray(&taskbar(), &tray(), &occupied, (196.0, 40.0), 8.0, 150.0).is_none()
        );
    }

    #[test]
    fn rightmost_fallback_stays_clear_of_the_right_hand_buttons() {
        // No tray measurement; tray buttons start at 1800.
        let occupied = vec![
            Rect::new(0.0, 4.0, 300.0, 40.0),
            Rect::new(1800.0, 4.0, 40.0, 40.0),
            Rect::new(1850.0, 4.0, 60.0, 40.0),
        ];
        let slot = place_rightmost(&taskbar(), &occupied, (196.0, 40.0), 8.0, 150.0).expect("slot");
        assert_eq!(slot.x + slot.width, 1792.0);
        assert!(slot.x >= 308.0);
    }

    #[test]
    fn rightmost_fallback_rejects_a_full_taskbar() {
        let occupied = vec![Rect::new(0.0, 4.0, 1900.0, 40.0)];
        assert!(place_rightmost(&taskbar(), &occupied, (196.0, 40.0), 8.0, 150.0).is_none());
    }

    #[test]
    fn finds_the_leftmost_gap() {
        let task = Rect::new(0.0, 0.0, 800.0, 60.0);
        let occupied = vec![Rect::new(0.0, 0.0, 100.0, 40.0)];
        let slot = choose_slot(&task, &occupied, (196.0, 48.0)).expect("slot");
        assert_eq!(slot.x, 100.0);
    }

    #[test]
    fn rejects_when_no_gap_fits() {
        let task = Rect::new(0.0, 0.0, 800.0, 60.0);
        let occupied = vec![Rect::new(0.0, 0.0, 800.0, 40.0)];
        assert!(choose_slot(&task, &occupied, (196.0, 48.0)).is_none());
    }

    #[test]
    fn zero_taskbar_width_rejects() {
        let task = Rect::new(0.0, 0.0, 0.0, 0.0);
        assert!(choose_slot(&task, &[], (196.0, 48.0)).is_none());
    }

    #[test]
    fn overlap_is_strict_on_edges() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert!(!a.overlaps(&Rect::new(10.0, 0.0, 10.0, 10.0)));
        assert!(a.overlaps(&Rect::new(9.9, 0.0, 10.0, 10.0)));
    }

    #[test]
    fn host_defaults_to_no_attachment() {
        let host = TaskbarHost::new();
        assert!(host.taskbar().is_none());
        assert!(host.slot().is_none());
        assert_eq!(host.occupied(), Vec::new());
        assert!(!host.needs_rebuild());
    }
}
