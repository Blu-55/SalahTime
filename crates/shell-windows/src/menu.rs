//! Tray menu model (labels for the native popup menu) plus a small in-memory registry used by
//! tests, and the native `TrackPopupMenuEx` presentation.

use std::sync::Mutex;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, MF_ENABLED, MF_GRAYED, MF_SEPARATOR, MF_STRING,
    PostMessageW, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_NULL,
};
use windows::core::PCWSTR;

/// A tray menu item: index, label and enabled flag.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub id: usize,
    pub label: String,
    pub enabled: bool,
}

/// One entry of a native popup menu.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuEntry {
    Item(MenuItem),
    Separator,
}

fn registry() -> &'static Mutex<Vec<MenuItem>> {
    static REGISTRY: Mutex<Vec<MenuItem>> = Mutex::new(Vec::new());
    &REGISTRY
}

/// Replaces the registered menu items.
pub fn set_menu(items: Vec<MenuItem>) {
    if let Ok(mut guard) = registry().lock() {
        *guard = items;
    }
}

/// Returns a copy of the registered menu items.
pub fn get_menu() -> Vec<MenuItem> {
    registry()
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// One tray menu item: (index, enabled).
pub type MenuSelection = (usize, bool);

/// Convenience constructor used by the tray menu builder.
pub fn item(id: usize, label: &str, enabled: bool) -> MenuItem {
    MenuItem {
        id,
        label: label.to_string(),
        enabled,
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Shows a native popup menu at a screen position and returns the chosen item id.
/// The owner window receives the command through its message loop (the menu runs a nested loop).
pub fn show_popup_menu(owner: HWND, position: (i32, i32), entries: &[MenuEntry]) -> Option<usize> {
    // SAFETY: the menu is created, used and destroyed in this scope; labels outlive their
    // AppendMenuW calls; TrackPopupMenuEx is modal but returns before the menu is destroyed.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for entry in entries {
            match entry {
                MenuEntry::Separator => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
                MenuEntry::Item(item) => {
                    let label = wide(&item.label);
                    let flags = MF_STRING | if item.enabled { MF_ENABLED } else { MF_GRAYED };
                    let _ = AppendMenuW(menu, flags, item.id, PCWSTR(label.as_ptr()));
                }
            }
        }

        // Required so the menu closes when the user clicks elsewhere.
        let _ = SetForegroundWindow(owner);
        let command = TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            position.0,
            position.1,
            owner,
            None,
        );
        let _ = PostMessageW(Some(owner), WM_NULL, Default::default(), Default::default());
        let _ = DestroyMenu(menu);
        let id = command.0 as usize;
        (id != 0).then_some(id)
    }
}

/// Current mouse position in physical screen pixels.
pub fn cursor_position() -> (i32, i32) {
    let mut point = windows::Win32::Foundation::POINT::default();
    // SAFETY: `point` is a valid out pointer.
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut point);
    }
    (point.x, point.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_registry_round_trips() {
        let items = vec![item(1, "One", true), item(2, "Two", false)];
        set_menu(items.clone());
        assert_eq!(get_menu(), items);
        set_menu(Vec::new());
        assert!(get_menu().is_empty());
    }
}
