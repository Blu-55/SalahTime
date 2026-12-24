//! Native Win32 window host for the Direct2D screens.
//!
//! Every window owns one [`Screen`] and one [`Painter`]. The `WndProc` recovers the window state
//! from `GWLP_USERDATA`; the state is heap-allocated by [`Window`] and never moves until the
//! window is destroyed, which is the invariant that makes the raw pointer sound. All message
//! handling happens on the creating (UI) thread.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{InvalidateRect, ScreenToClient, UpdateWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetClientRect, GetMessageW, GetWindowLongPtrW, IDC_ARROW, IDC_HAND, IDC_IBEAM, KillTimer,
    LoadCursorW, LoadIconW, MINMAXINFO, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
    SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TranslateMessage, WHEEL_DELTA, WM_APP, WM_CHAR, WM_CLOSE, WM_CREATE,
    WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE,
    WM_NCDESTROY, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WM_SIZE, WM_TIMER,
    WNDCLASSW, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};
use windows::core::PCWSTR;

use crate::painter::Painter;

/// `WM_MOUSELEAVE` is not exposed by the windows metadata; its documented value is 0x02A3.
const WM_MOUSELEAVE: u32 = 0x02A3;
use crate::shared::{SharedUi, UiAction, WindowKind};

/// Custom message posted to the controller window when a screen queued actions.
pub const WM_APP_UI_ACTION: u32 = WM_APP + 1;
/// Custom message posted to the controller window by background work.
pub const WM_APP_CONTROL: u32 = WM_APP + 2;
/// Posted by the second-instance wake registration.
pub const WM_APP_SECOND_LAUNCH: u32 = WM_APP + 3;

/// Queue shared between screens and the controller event loop.
pub type ActionQueue = Rc<RefCell<Vec<UiAction>>>;

/// What closing a window means for this screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseBehavior {
    /// Hide and stay alive (tray application windows).
    Hide,
    /// Destroy the window (popups, toasts, dialogs).
    Destroy,
}

/// Mouse cursor requested by a screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Arrow,
    Hand,
    Text,
}

/// One input/system event delivered to a screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiEvent {
    MouseMove {
        x: f32,
        y: f32,
    },
    MouseLeave,
    LeftDown {
        x: f32,
        y: f32,
    },
    LeftUp {
        x: f32,
        y: f32,
    },
    DoubleClick {
        x: f32,
        y: f32,
    },
    RightUp {
        x: f32,
        y: f32,
    },
    Wheel {
        x: f32,
        y: f32,
        delta: f32,
    },
    KeyDown {
        vk: u32,
    },
    KeyUp {
        vk: u32,
    },
    Char {
        ch: char,
    },
    FocusLost,
    Timer {
        id: usize,
    },
    /// Standard/system message forwarded verbatim (power, time change, setting change…).
    System {
        msg: u32,
        wparam: usize,
        lparam: isize,
    },
    /// Custom message forwarded verbatim.
    Message {
        msg: u32,
        wparam: usize,
        lparam: isize,
    },
    DpiChanged {
        dpi: f32,
    },
}

/// A custom-drawn window content.
pub trait Screen {
    /// Paints the whole client area and returns the actions requested by the drawing.
    fn paint(&mut self, painter: &mut Painter, shared: &SharedUi) -> Vec<UiAction>;

    fn event(&mut self, event: &UiEvent, _shared: &SharedUi) -> Vec<UiAction> {
        let _ = event;
        Vec::new()
    }

    fn close_behavior(&self) -> CloseBehavior {
        CloseBehavior::Destroy
    }

    fn title(&self, _shared: &SharedUi) -> String {
        String::new()
    }

    fn min_size(&self) -> (f32, f32) {
        (0.0, 0.0)
    }

    fn cursor(&self) -> Cursor {
        Cursor::Arrow
    }

    /// Interval for the window's repeating timer, when the screen needs one.
    fn timer_ms(&self) -> Option<u32> {
        None
    }
}

/// Description of a window before it is created.
#[derive(Clone, Debug)]
pub struct WindowSpec {
    pub kind: WindowKind,
    pub title: String,
    pub width: f32,
    pub height: f32,
    pub min_size: (f32, f32),
    pub resizable: bool,
    pub visible: bool,
    pub topmost: bool,
    pub tool_window: bool,
    pub no_activate: bool,
    pub show_in_taskbar: bool,
    pub dark_title_bar: bool,
    pub grayscale_text: bool,
    /// Uses a layered (per-pixel alpha) surface instead of an HWND render target.
    pub layered: bool,
    pub owner: Option<HWND>,
    /// Physical screen position; `None` centres on the primary work area.
    pub position: Option<(i32, i32)>,
}

impl WindowSpec {
    /// Standard app window (Schedule, Settings, About…).
    pub fn app(kind: WindowKind, title: &str, width: f32, height: f32) -> Self {
        Self {
            kind,
            title: title.to_string(),
            width,
            height,
            min_size: (0.0, 0.0),
            resizable: false,
            visible: true,
            topmost: false,
            tool_window: false,
            no_activate: false,
            show_in_taskbar: false,
            dark_title_bar: true,
            grayscale_text: false,
            layered: false,
            owner: None,
            position: None,
        }
    }

    /// Borderless, topmost window for the taskbar widget, popup and toast.
    pub fn popup(kind: WindowKind, width: f32, height: f32) -> Self {
        Self {
            kind,
            title: String::new(),
            width,
            height,
            min_size: (0.0, 0.0),
            resizable: false,
            visible: false,
            topmost: true,
            tool_window: true,
            no_activate: true,
            show_in_taskbar: false,
            dark_title_bar: false,
            grayscale_text: true,
            layered: true,
            owner: None,
            position: None,
        }
    }

    /// Hidden message-only window used by the controller (tray callbacks, timers).
    pub fn hidden_shell() -> Self {
        Self {
            kind: WindowKind::Shell,
            title: "SalahTime".into(),
            width: 1.0,
            height: 1.0,
            min_size: (0.0, 0.0),
            resizable: false,
            visible: false,
            topmost: false,
            tool_window: true,
            no_activate: true,
            show_in_taskbar: false,
            dark_title_bar: false,
            grayscale_text: false,
            layered: false,
            owner: None,
            position: Some((0, 0)),
        }
    }

    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    pub fn min_size(mut self, width: f32, height: f32) -> Self {
        self.min_size = (width, height);
        self
    }

    pub fn owner(mut self, owner: HWND) -> Self {
        self.owner = Some(owner);
        self
    }

    pub fn show_in_taskbar(mut self, show: bool) -> Self {
        self.show_in_taskbar = show;
        self
    }

    pub fn position(mut self, x: i32, y: i32) -> Self {
        self.position = Some((x, y));
        self
    }
}

const CLASS_NAME: &str = "SalahTime.UiWindow";

fn class_name_wide() -> &'static [u16] {
    static WIDE: OnceLock<Vec<u16>> = OnceLock::new();
    WIDE.get_or_init(|| {
        CLASS_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect()
    })
}

// `1usize as *const u16` is MAKEINTRESOURCE(1), not a real pointer; clippy's suggested
// `ptr::dangling::<u16>()` would be address 2 and load the wrong resource.
#[allow(clippy::manual_dangling_ptr)]
fn register_class() -> windows::core::Result<()> {
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    let ok = *REGISTERED.get_or_init(|| {
        let instance = match unsafe { GetModuleHandleW(None) } {
            Ok(module) => HINSTANCE(module.0),
            Err(_) => return false,
        };
        let class = WNDCLASSW {
            style: Default::default(),
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            // The icon embedded in the executable (resource id 1, added by `winresource`), so
            // the windows show the app icon in their title bar and in Alt+Tab.
            hIcon: unsafe { LoadIconW(Some(instance), PCWSTR(1usize as *const u16)) }
                .unwrap_or_default(),
            hCursor: match unsafe { LoadCursorW(None, IDC_ARROW) } {
                Ok(cursor) => cursor,
                Err(_) => return false,
            },
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR(class_name_wide().as_ptr()),
        };
        unsafe { RegisterClassW(&class) != 0 }
    });
    if ok {
        Ok(())
    } else {
        Err(windows::core::Error::from_thread())
    }
}

struct WindowState {
    spec: WindowSpec,
    screen: Box<dyn Screen>,
    shared: Rc<RefCell<SharedUi>>,
    actions: ActionQueue,
    target: HWND,
    painter: Option<Painter>,
    dpi: f32,
    tracking_leave: bool,
    timer_armed: bool,
}

impl WindowState {
    fn dip(&self, value: i32) -> f32 {
        value as f32 * 96.0 / self.dpi.max(1.0)
    }

    fn pixel(&self, value: f32) -> i32 {
        (value * self.dpi / 96.0).round() as i32
    }

    fn queue(&self, actions: Vec<UiAction>) {
        if actions.is_empty() {
            return;
        }
        match self.actions.try_borrow_mut() {
            Ok(mut queue) => queue.extend(actions),
            Err(_) => crate::log::debug("UI action queue was busy; actions dropped"),
        }
        // Wake the controller loop so it drains the queue.
        unsafe {
            let _ = PostMessageW(Some(self.target), WM_APP_UI_ACTION, WPARAM(0), LPARAM(0));
        }
    }

    /// Invalidates the whole window so the next paint reflects new state.
    fn invalidate(&self, hwnd: HWND) {
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

/// Owns one native window and its screen. Dropping it destroys the window.
pub struct Window {
    hwnd: HWND,
    state: Box<WindowState>,
    alive: bool,
}

impl Window {
    pub fn create(
        spec: WindowSpec,
        screen: Box<dyn Screen>,
        shared: Rc<RefCell<SharedUi>>,
        actions: ActionQueue,
    ) -> Result<Self, String> {
        register_class().map_err(|e| format!("RegisterClassW: {e}"))?;
        let dpi = {
            // No window exists yet: use the system DPI for the initial metric.
            unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() as f32 }
        };
        let (mut width, mut height) = (
            (spec.width * dpi / 96.0).round() as i32,
            (spec.height * dpi / 96.0).round() as i32,
        );
        let (x, y) = match spec.position {
            Some(position) => position,
            None => {
                // Fixed-size windows never hang off a small screen: shrink first if needed.
                (width, height) = fit_to_work_area(width, height);
                centred_position(width, height)
            }
        };

        let mut state = Box::new(WindowState {
            spec: spec.clone(),
            screen,
            shared,
            actions,
            target: HWND::default(),
            painter: None,
            dpi,
            tracking_leave: false,
            timer_armed: false,
        });
        let state_ptr: *mut WindowState = &mut *state;

        let instance = match unsafe { GetModuleHandleW(None) } {
            Ok(module) => HINSTANCE(module.0),
            Err(error) => return Err(format!("GetModuleHandleW: {error}")),
        };

        let mut style = if spec.visible || spec.kind == WindowKind::Shell {
            WS_OVERLAPPED
        } else {
            WS_POPUP
        };
        if spec.tool_window {
            style = WS_POPUP;
        }
        if spec.resizable {
            // The system boxes make the resize frame discoverable (and allow maximize).
            style |= WS_THICKFRAME | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
        } else if !spec.tool_window {
            style |= WS_CAPTION | WS_SYSMENU;
        }
        let mut ex_style = windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE::default();
        if spec.topmost {
            ex_style |= WS_EX_TOPMOST;
        }
        if spec.tool_window {
            ex_style |= WS_EX_TOOLWINDOW;
        }
        if spec.no_activate {
            ex_style |= WS_EX_NOACTIVATE;
        }
        if spec.show_in_taskbar {
            ex_style |= WS_EX_APPWINDOW;
        }
        if spec.layered {
            ex_style |= windows::Win32::UI::WindowsAndMessaging::WS_EX_LAYERED;
        }

        let title: Vec<u16> = spec
            .title
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let hwnd = match unsafe {
            CreateWindowExW(
                ex_style,
                PCWSTR(class_name_wide().as_ptr()),
                PCWSTR(title.as_ptr()),
                style,
                x,
                y,
                width.max(1),
                height.max(1),
                spec.owner,
                None,
                Some(instance),
                Some(state_ptr.cast()),
            )
        } {
            Ok(hwnd) => hwnd,
            Err(error) => return Err(format!("CreateWindowExW: {error}")),
        };
        state.target = hwnd;
        // Force an initial paint even when the window starts hidden.
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }

        if spec.dark_title_bar {
            let dark = !state.shared.borrow().snapshot.theme().is_light();
            apply_dark_title_bar(hwnd, dark);
        }
        if spec.visible {
            unsafe {
                let _ = ShowWindow(
                    hwnd,
                    if spec.no_activate {
                        SW_SHOWNOACTIVATE
                    } else {
                        SW_SHOW
                    },
                );
                let _ = UpdateWindow(hwnd);
            }
        }

        Ok(Self {
            hwnd,
            state,
            alive: true,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Queues a custom message for this window (used to switch the main window's page from the
    /// controller without reaching into its screen).
    pub fn post(&self, message: u32, wparam: usize) {
        // SAFETY: the handle belongs to this process and stays valid while `self` is alive;
        // the message carries no pointer, so the receiver owns all interpretation.
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), message, WPARAM(wparam), LPARAM(0));
        }
    }

    pub fn kind(&self) -> WindowKind {
        self.state.spec.kind
    }

    pub fn is_alive(&self) -> bool {
        self.alive && !self.hwnd.is_invalid()
    }

    /// Replaces the language/snapshot shared with all windows.
    pub fn invalidate(&self) {
        self.state.invalidate(self.hwnd);
    }

    pub fn show(&self, activate: bool) {
        unsafe {
            let _ = ShowWindow(
                self.hwnd,
                if activate { SW_SHOW } else { SW_SHOWNOACTIVATE },
            );
            let _ = UpdateWindow(self.hwnd);
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// Keeps the native title bar in step with the active light/dark palette.
    pub fn set_dark_title_bar(&self, dark: bool) {
        if self.state.spec.dark_title_bar {
            apply_dark_title_bar(self.hwnd, dark);
        }
    }

    pub fn set_title(&self, title: &str) {
        let title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                self.hwnd,
                PCWSTR(title.as_ptr()),
            );
        }
    }

    /// Moves/resizes the window in physical pixels (used by the taskbar host).
    pub fn set_physical_rect(&self, x: i32, y: i32, width: i32, height: i32, topmost: bool) {
        unsafe {
            let insert_after = if topmost {
                Some(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST)
            } else {
                Some(windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST)
            };
            let _ = SetWindowPos(
                self.hwnd,
                insert_after,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    pub fn bring_to_front(&self) {
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn set_topmost(&self, topmost: bool) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(if topmost {
                    windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST
                } else {
                    windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST
                }),
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }

    /// Starts the screen's repeating timer (when it asked for one).
    pub fn arm_timer(&mut self) {
        if self.state.timer_armed {
            return;
        }
        if let Some(interval) = self.state.screen.timer_ms() {
            unsafe {
                let _ = SetTimer(Some(self.hwnd), 1, interval, None);
            }
            self.state.timer_armed = true;
        }
    }

    pub fn destroy(&mut self) {
        if self.alive {
            self.alive = false;
            unsafe {
                if self.state.timer_armed {
                    let _ = KillTimer(Some(self.hwnd), 1);
                }
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// Shrinks a window to the desktop work area (with a small margin), so fixed-size windows always
/// fit a small or heavily scaled screen.
fn fit_to_work_area(width: i32, height: i32) -> (i32, i32) {
    const MARGIN: i32 = 24;
    unsafe {
        let mut work = RECT::default();
        if windows::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
            windows::Win32::UI::WindowsAndMessaging::SPI_GETWORKAREA,
            0,
            Some((&mut work) as *mut RECT as *mut core::ffi::c_void),
            Default::default(),
        )
        .is_ok()
        {
            let max_width = (work.right - work.left - MARGIN * 2).max(320);
            let max_height = (work.bottom - work.top - MARGIN * 2).max(240);
            return (width.min(max_width), height.min(max_height));
        }
    }
    (width, height)
}

fn centred_position(width: i32, height: i32) -> (i32, i32) {
    unsafe {
        let mut work = RECT::default();
        if windows::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
            windows::Win32::UI::WindowsAndMessaging::SPI_GETWORKAREA,
            0,
            Some((&mut work) as *mut RECT as *mut core::ffi::c_void),
            Default::default(),
        )
        .is_ok()
        {
            let x = work.left + ((work.right - work.left) - width) / 2;
            let y = work.top + ((work.bottom - work.top) - height) / 2;
            return (x.max(0), y.max(0));
        }
    }
    (100, 100)
}

fn apply_dark_title_bar(hwnd: HWND, dark: bool) {
    let enabled: i32 = if dark { 1 } else { 0 };
    unsafe {
        let data = (&enabled as *const i32).cast();
        if DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, data, 4).is_err() {
            // Older Windows builds use attribute 19.
            let _ = DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(19),
                data,
                4,
            );
        }
    }
}

fn loword(value: LPARAM) -> i32 {
    (value.0 as u32 & 0xFFFF) as u16 as i16 as i32
}

fn hiword(value: LPARAM) -> i32 {
    ((value.0 as u32 >> 16) & 0xFFFF) as u16 as i16 as i32
}

fn hiword_isize(value: isize) -> i32 {
    ((value as u32 >> 16) & 0xFFFF) as u16 as i16 as i32
}

/// Message procedure. Recovers the heap-allocated state and forwards to the screen.
unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let create = lparam.0 as *const CREATESTRUCTW;
            let state = (*create).lpCreateParams as *mut WindowState;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }

        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &mut *ptr;

        match msg {
            WM_CREATE => {
                if state.spec.dark_title_bar {
                    let dark = !state.shared.borrow().snapshot.theme().is_light();
                    apply_dark_title_bar(hwnd, dark);
                }
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_GETMINMAXINFO => {
                let info = lparam.0 as *mut MINMAXINFO;
                if !info.is_null() {
                    let min_w = state
                        .spec
                        .min_size
                        .0
                        .max(state.screen.min_size().0)
                        .max(0.0);
                    let min_h = state
                        .spec
                        .min_size
                        .1
                        .max(state.screen.min_size().1)
                        .max(0.0);
                    if min_w > 0.0 {
                        (*info).ptMinTrackSize.x = state.pixel(min_w);
                    }
                    if min_h > 0.0 {
                        (*info).ptMinTrackSize.y = state.pixel(min_h);
                    }
                }
                LRESULT(0)
            }
            WM_PAINT => {
                paint(hwnd, state);
                LRESULT(0)
            }
            WM_SIZE => {
                if let Some(painter) = state.painter.as_mut() {
                    let width = loword(lparam).max(1) as u32;
                    let height = hiword(lparam).max(1) as u32;
                    if painter.resize(width, height, state.dpi).is_err() {
                        state.painter = None;
                    }
                }
                state.invalidate(hwnd);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                state.dpi = hiword(lparam) as f32;
                let suggested = lparam.0 as *const RECT;
                if !suggested.is_null() {
                    let rect = *suggested;
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
                state.painter = None;
                let actions = state.screen.event(
                    &UiEvent::DpiChanged { dpi: state.dpi },
                    &state.shared.borrow(),
                );
                state.queue(actions);
                state.invalidate(hwnd);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = state.dip(loword(lparam));
                let y = state.dip(hiword(lparam));
                if !state.tracking_leave {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut track).is_ok() {
                        state.tracking_leave = true;
                    }
                }
                let actions = state
                    .screen
                    .event(&UiEvent::MouseMove { x, y }, &state.shared.borrow());
                state.queue(actions);
                state.invalidate(hwnd);
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                state.tracking_leave = false;
                let actions = state
                    .screen
                    .event(&UiEvent::MouseLeave, &state.shared.borrow());
                state.queue(actions);
                state.invalidate(hwnd);
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                let x = state.dip(loword(lparam));
                let y = state.dip(hiword(lparam));
                let event = match msg {
                    WM_LBUTTONDOWN => UiEvent::LeftDown { x, y },
                    WM_LBUTTONDBLCLK => UiEvent::DoubleClick { x, y },
                    _ => UiEvent::LeftUp { x, y },
                };
                let actions = state.screen.event(&event, &state.shared.borrow());
                state.invalidate(hwnd);
                state.queue(actions);
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                let x = state.dip(loword(lparam));
                let y = state.dip(hiword(lparam));
                let actions = state
                    .screen
                    .event(&UiEvent::RightUp { x, y }, &state.shared.borrow());
                state.queue(actions);
                state.invalidate(hwnd);
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = hiword_isize(wparam.0 as isize) as f32 / WHEEL_DELTA as f32;
                // WM_MOUSEWHEEL reports the pointer in screen coordinates; convert it to client
                // coordinates like the other mouse messages before handing it to the screen.
                let mut point = POINT {
                    x: loword(lparam),
                    y: hiword(lparam),
                };
                let _ = ScreenToClient(hwnd, &mut point);
                let x = state.dip(point.x);
                let y = state.dip(point.y);
                let actions = state
                    .screen
                    .event(&UiEvent::Wheel { x, y, delta }, &state.shared.borrow());
                state.invalidate(hwnd);
                state.queue(actions);
                LRESULT(0)
            }
            WM_KEYDOWN | WM_KEYUP => {
                let vk = wparam.0 as u32;
                let event = if msg == WM_KEYDOWN {
                    UiEvent::KeyDown { vk }
                } else {
                    UiEvent::KeyUp { vk }
                };
                let actions = state.screen.event(&event, &state.shared.borrow());
                state.queue(actions);
                state.invalidate(hwnd);
                LRESULT(0)
            }
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam.0 as u32)
                    && !ch.is_control()
                {
                    let actions = state
                        .screen
                        .event(&UiEvent::Char { ch }, &state.shared.borrow());
                    state.queue(actions);
                    state.invalidate(hwnd);
                }
                LRESULT(0)
            }
            WM_KILLFOCUS => {
                let actions = state
                    .screen
                    .event(&UiEvent::FocusLost, &state.shared.borrow());
                state.queue(actions);
                LRESULT(0)
            }
            WM_TIMER => {
                let actions = state
                    .screen
                    .event(&UiEvent::Timer { id: wparam.0 }, &state.shared.borrow());
                state.queue(actions);
                state.invalidate(hwnd);
                LRESULT(0)
            }
            WM_SETCURSOR => {
                let cursor = match state.screen.cursor() {
                    Cursor::Arrow => IDC_ARROW,
                    Cursor::Hand => IDC_HAND,
                    Cursor::Text => IDC_IBEAM,
                };
                if let Ok(handle) = LoadCursorW(None, cursor) {
                    SetCursor(Some(handle));
                    return LRESULT(1);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CLOSE => {
                if state.screen.close_behavior() == CloseBehavior::Hide {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                } else {
                    let actions = state.screen.event(
                        &UiEvent::Message {
                            msg,
                            wparam: wparam.0,
                            lparam: lparam.0,
                        },
                        &state.shared.borrow(),
                    );
                    state.queue(actions);
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            // System notifications the controller may care about.
            windows::Win32::UI::WindowsAndMessaging::WM_POWERBROADCAST
            | windows::Win32::UI::WindowsAndMessaging::WM_TIMECHANGE
            | WM_SETTINGCHANGE
            | windows::Win32::UI::WindowsAndMessaging::WM_DISPLAYCHANGE
            | windows::Win32::UI::WindowsAndMessaging::WM_ACTIVATEAPP
            | windows::Win32::UI::WindowsAndMessaging::WM_ACTIVATE => {
                let actions = state.screen.event(
                    &UiEvent::System {
                        msg,
                        wparam: wparam.0,
                        lparam: lparam.0,
                    },
                    &state.shared.borrow(),
                );
                state.queue(actions);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ if msg >= WM_APP => {
                let actions = state.screen.event(
                    &UiEvent::Message {
                        msg,
                        wparam: wparam.0,
                        lparam: lparam.0,
                    },
                    &state.shared.borrow(),
                );
                state.queue(actions);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Paints one frame: creates/resizes the painter, runs the screen and queues its actions.
fn paint(hwnd: HWND, state: &mut WindowState) {
    unsafe {
        let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
        let _hdc = windows::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps);

        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        let pixel_width = (client.right - client.left).max(1) as u32;
        let pixel_height = (client.bottom - client.top).max(1) as u32;

        if state.painter.is_none() {
            state.dpi = {
                let dpi = GetDpiForWindow(hwnd);
                if dpi == 0 { state.dpi } else { dpi as f32 }
            };
            let result = if state.spec.layered {
                Painter::new_layered(hwnd, pixel_width, pixel_height, state.dpi)
            } else {
                Painter::new(hwnd, state.dpi, state.spec.grayscale_text)
            };
            match result {
                Ok(painter) => state.painter = Some(painter),
                Err(error) => crate::log::debug(&format!(
                    "Painter for {:?} could not be created: {error}",
                    state.spec.kind
                )),
            }
        }

        if let Some(painter) = state.painter.as_mut() {
            if painter.begin() {
                let actions = {
                    let shared = state.shared.borrow();
                    state.screen.paint(painter, &shared)
                };
                if !painter.end() {
                    state.painter = None;
                }
                state.queue(actions);
            }
        }

        let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
    }
}

/// Runs the classic message loop, calling `after_message` after every dispatched message.
pub fn run_message_loop(mut after_message: impl FnMut()) {
    let mut msg = MSG::default();
    loop {
        let result = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if result.0 == 0 || result.0 == -1 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        after_message();
    }
}

/// Posts the quit message, ending [`run_message_loop`].
pub fn quit() {
    unsafe { PostQuitMessage(0) };
}

/// Simple one-shot repaint message helper for controller windows.
pub fn post_repaint(hwnd: HWND) {
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_APP_UI_ACTION, WPARAM(0), LPARAM(0));
    }
}

/// Shows the window and brings it to the foreground (used for tray/second-launch opens).
pub fn activate(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
}
