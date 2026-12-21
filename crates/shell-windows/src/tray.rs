//! Tray icon registration on the shell's notification area (Shell_NotifyIcon sink icon).
//!
//! The icon is created by [`crate::icon::create_tray_icon`] from the same geometry as the
//! original `TrayService.CreateIcon`. The sink icon is installed with `NIM_ADD`/`NIM_MODIFY`
//! and receives callback messages posted to the shell window.

use std::mem;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::HICON;

/// Callback message the tray icon sends to its owner window.
pub const TRAY_CALLBACK_MESSAGE: u32 = 0x8001;

fn wide_text(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn fill_tip(data: &mut NOTIFYICONDATAW, tip: &str) {
    let tip = wide_text(tip);
    for (index, value) in tip.iter().enumerate() {
        if *value == 0 || index >= data.szTip.len() {
            break;
        }
        data.szTip[index] = *value;
    }
}

fn base_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = unsafe { mem::zeroed() };
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = 1;
    data
}

/// Registers the sink icon for the given window. On success the caller keeps the `HICON`
/// (owned elsewhere) and must call [`remove`] later.
pub fn add(hwnd: HWND, icon: HICON, tip: &str) -> bool {
    let mut data = base_data(hwnd);
    // NIF_ICON is required: without it the shell ignores `hIcon` and shows an empty slot.
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = TRAY_CALLBACK_MESSAGE;
    data.hIcon = icon;
    fill_tip(&mut data, tip);
    let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
    true
}

/// Replaces the tray tooltip text.
pub fn update_tip(hwnd: HWND, tip: &str) {
    let mut data = base_data(hwnd);
    data.uFlags = NIF_TIP;
    fill_tip(&mut data, tip);
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

/// Removes the sink icon. Idempotent.
pub fn remove(hwnd: HWND) {
    let data = base_data(hwnd);
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
}

/// Owns the tray icon (and its `HICON`) for the lifetime of the application.
pub struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
}

impl TrayIcon {
    /// Creates the star icon and registers it with the notification area.
    pub fn install(hwnd: HWND, tip: &str) -> Option<Self> {
        let icon = crate::icon::create_tray_icon()?;
        add(hwnd, icon, tip);
        Some(Self { hwnd, icon })
    }

    pub fn update_tip(&self, tip: &str) {
        update_tip(self.hwnd, tip);
    }

    /// Re-registers the icon after Explorer restarted (the notification area forgets icons).
    pub fn reinstall(&self, tip: &str) {
        add(self.hwnd, self.icon, tip);
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        remove(self.hwnd);
        crate::icon::destroy_icon(self.icon);
    }
}
