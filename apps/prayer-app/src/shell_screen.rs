//! Screen of the hidden shell window: translates tray callbacks, the one-second timer and
//! system broadcasts into controller actions.

use ui_windows::painter::Painter;
use ui_windows::shared::{SharedUi, UiAction};
use ui_windows::window::{CloseBehavior, Screen, UiEvent};

pub struct ShellScreen;

impl Screen for ShellScreen {
    fn paint(&mut self, _p: &mut Painter, _shared: &SharedUi) -> Vec<UiAction> {
        // Hidden window: nothing is ever visible.
        Vec::new()
    }

    fn event(&mut self, event: &UiEvent, _shared: &SharedUi) -> Vec<UiAction> {
        match *event {
            UiEvent::Message { msg, lparam, .. }
                if msg == shell_windows::tray::TRAY_CALLBACK_MESSAGE =>
            {
                match (lparam as u32) & 0xFFFF {
                    // WM_LBUTTONUP opens the main window (the original tray left click opened
                    // Settings; the unified window now hosts every page).
                    0x0202 => vec![UiAction::OpenSchedule],
                    // WM_RBUTTONUP opens the tray menu.
                    0x0205 => vec![UiAction::TrayMenu],
                    _ => Vec::new(),
                }
            }
            UiEvent::Timer { id: 1 } => vec![UiAction::Tick],
            // Explorer restarted or the taskbar layout changed: re-add the tray icon and
            // re-attach the widget.
            UiEvent::Message { msg, .. }
                if msg == shell_windows::system::taskbar_created_message() =>
            {
                vec![UiAction::TaskbarChanged]
            }
            UiEvent::System { msg, .. }
                if msg == windows_system::WM_SETTINGCHANGE
                    || msg == windows_system::WM_DISPLAYCHANGE =>
            {
                vec![UiAction::TaskbarChanged]
            }
            UiEvent::System { msg, .. }
                if msg == windows_system::WM_POWERBROADCAST
                    || msg == windows_system::WM_TIMECHANGE =>
            {
                vec![UiAction::Recalculate]
            }
            _ => Vec::new(),
        }
    }

    fn close_behavior(&self) -> CloseBehavior {
        CloseBehavior::Hide
    }

    fn timer_ms(&self) -> Option<u32> {
        Some(1000)
    }
}

/// Message constants used above (kept local so the app layer needs no Win32 import).
mod windows_system {
    pub const WM_POWERBROADCAST: u32 = 0x0218;
    pub const WM_TIMECHANGE: u32 = 0x001E;
    pub const WM_SETTINGCHANGE: u32 = 0x001A;
    pub const WM_DISPLAYCHANGE: u32 = 0x007E;
}
