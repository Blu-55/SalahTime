//! Tray/widget popup menus: a small in-memory registry used by tests plus the native popup
//! presentation.
//!
//! The popup is fully owner-drawn so it follows the application theme (dark or light) on every
//! Windows version: items are measured and painted with GDI in [`show_popup_menu`]'s window
//! subclass, while the standard `TrackPopupMenuEx` still handles keyboard navigation,
//! dismissal and the command result. The caller supplies the colours from the active theme.

use std::mem::size_of;
use std::sync::Mutex;

use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontIndirectW, CreateRoundRectRgn, CreateSolidBrush, DEFAULT_CHARSET, DT_LEFT, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, FillRect, GetDC, GetDeviceCaps,
    GetTextExtentPoint32W, HFONT, HGDIOBJ, LOGFONTW, LOGPIXELSY, ReleaseDC, SelectObject,
    SetBkMode, SetTextColor, SetWindowRgn, TRANSPARENT,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_DISABLED, ODS_GRAYED, ODS_SELECTED,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, EnumThreadWindows, GetClassNameW, GetWindowRect,
    IsWindowVisible, MENUINFO, MF_GRAYED, MF_OWNERDRAW, MIM_BACKGROUND, PostMessageW,
    SetForegroundWindow, SetMenuInfo, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx,
    WM_DRAWITEM, WM_MEASUREITEM, WM_NULL,
};
use windows::core::{BOOL, PCWSTR};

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

/// Colours of the owner-drawn popup, supplied by the caller from the active app theme
/// (RGB triples so this crate does not depend on the UI theme types).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuColors {
    pub background: (u8, u8, u8),
    pub text: (u8, u8, u8),
    pub muted: (u8, u8, u8),
    pub selected: (u8, u8, u8),
    pub accent: (u8, u8, u8),
    pub separator: (u8, u8, u8),
}

impl MenuColors {
    /// Palette used before the caller supplied one: the original dark menu.
    pub const DARK: Self = Self {
        background: (0x10, 0x17, 0x22),
        text: (0xE9, 0xEB, 0xF2),
        muted: (0x8B, 0x93, 0xA7),
        selected: (0x24, 0x30, 0x4A),
        accent: (0xC9, 0xA2, 0x27),
        separator: (0x2B, 0x34, 0x50),
    };
}

/// COLORREF is 0x00BBGGRR.
fn colorref(rgb: (u8, u8, u8)) -> COLORREF {
    let (r, g, b) = rgb;
    COLORREF(u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16))
}

/// Subclass id used while one popup is open.
const SUBCLASS_ID: usize = 0x5A17;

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

/// One owner-drawn menu row. Boxed and kept alive for the whole `TrackPopupMenuEx` call; the
/// menu stores its address as the item data.
struct DarkItem {
    label: String,
    separator: bool,
    rtl: bool,
    width: i32,
    height: i32,
    text_inset: i32,
    font: HFONT,
    colors: MenuColors,
}

/// Native menu font at `dpi`: Segoe UI 10.5 pt, slightly larger than the shell menu for
/// comfortable reading on high-DPI screens.
fn menu_font(dpi: i32) -> HFONT {
    let mut logfont = LOGFONTW {
        lfHeight: -((21 * dpi) / 144).max(12),
        lfWeight: 400,
        lfCharSet: DEFAULT_CHARSET,
        ..Default::default()
    };
    for (slot, unit) in logfont.lfFaceName.iter_mut().zip("Segoe UI".encode_utf16()) {
        *slot = unit;
    }
    // SAFETY: the descriptor is fully initialised and only read by GDI.
    unsafe { CreateFontIndirectW(&logfont) }
}

/// Builds the owner-draw rows (text measured with the real menu font) and the shared font.
/// Rows are boxed so the menu's `itemData` pointers stay valid regardless of vector moves.
#[allow(clippy::vec_box)]
fn build_dark_items(
    owner: HWND,
    entries: &[MenuEntry],
    rtl: bool,
    colors: MenuColors,
) -> (Vec<Box<DarkItem>>, HFONT) {
    // SAFETY: the DC is released before returning and every GDI object is selected back out.
    unsafe {
        let screen = GetDC(Some(owner));
        let dpi = GetDeviceCaps(Some(screen), LOGPIXELSY).max(96);
        ReleaseDC(Some(owner), screen);

        let font = menu_font(dpi);
        let padding = (18 * dpi / 96).max(12);
        let text_height = -((21 * dpi) / 144).max(12);
        let item_height = (text_height + (16 * dpi / 96).max(10)).max(24);
        let separator_height = (10 * dpi / 96).max(8);

        let measure_dc = GetDC(Some(owner));
        let previous = SelectObject(measure_dc, HGDIOBJ(font.0));
        let mut items = Vec::with_capacity(entries.len());
        for entry in entries {
            match entry {
                MenuEntry::Separator => items.push(Box::new(DarkItem {
                    label: String::new(),
                    separator: true,
                    rtl,
                    width: (120 * dpi / 96).max(80),
                    height: separator_height,
                    text_inset: padding,
                    font,
                    colors,
                })),
                MenuEntry::Item(item) => {
                    let wide: Vec<u16> = item.label.encode_utf16().collect();
                    let mut size = SIZE::default();
                    let _ = GetTextExtentPoint32W(measure_dc, &wide, &mut size);
                    items.push(Box::new(DarkItem {
                        label: item.label.clone(),
                        separator: false,
                        rtl,
                        width: (size.cx + padding * 2 + 10).max((140 * dpi / 96).max(80)),
                        height: item_height,
                        text_inset: padding,
                        font,
                        colors,
                    }));
                }
            }
        }
        SelectObject(measure_dc, previous);
        ReleaseDC(Some(owner), measure_dc);
        (items, font)
    }
}

/// Paints one owner-drawn row in the palette stored with it.
///
/// # Safety
/// `draw.itemData` must point to a live [`DarkItem`] (guaranteed by `show_popup_menu`).
unsafe fn draw_dark_item(draw: &DRAWITEMSTRUCT) {
    // SAFETY: the caller kept every DarkItem alive for the whole menu loop.
    let item = unsafe { &*(draw.itemData as *const DarkItem) };
    let hdc = draw.hDC;
    let rect = draw.rcItem;
    let selected = (draw.itemState.0 & ODS_SELECTED.0) != 0;
    let disabled = (draw.itemState.0 & (ODS_GRAYED.0 | ODS_DISABLED.0)) != 0;

    let background = if selected {
        colorref(item.colors.selected)
    } else {
        colorref(item.colors.background)
    };
    let brush = unsafe { CreateSolidBrush(background) };
    unsafe {
        FillRect(hdc, &rect, brush);
        let _ = DeleteObject(HGDIOBJ(brush.0));
    }

    if item.separator {
        let y = rect.top + (rect.bottom - rect.top) / 2;
        let line = RECT {
            left: rect.left + item.text_inset,
            top: y,
            right: rect.right - item.text_inset,
            bottom: y + 1,
        };
        let brush = unsafe { CreateSolidBrush(colorref(item.colors.separator)) };
        unsafe {
            FillRect(hdc, &line, brush);
            let _ = DeleteObject(HGDIOBJ(brush.0));
        }
        return;
    }

    if selected {
        // Gold marker on the leading edge keeps the accent visible on hover.
        let marker = if item.rtl {
            RECT {
                left: rect.right - 3,
                top: rect.top + 4,
                right: rect.right,
                bottom: rect.bottom - 4,
            }
        } else {
            RECT {
                left: rect.left,
                top: rect.top + 4,
                right: rect.left + 3,
                bottom: rect.bottom - 4,
            }
        };
        let brush = unsafe { CreateSolidBrush(colorref(item.colors.accent)) };
        unsafe {
            FillRect(hdc, &marker, brush);
            let _ = DeleteObject(HGDIOBJ(brush.0));
        }
    }

    let previous = unsafe { SelectObject(hdc, HGDIOBJ(item.font.0)) };
    unsafe {
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(
            hdc,
            if disabled {
                colorref(item.colors.muted)
            } else {
                colorref(item.colors.text)
            },
        );
    }
    let mut text = RECT {
        left: rect.left + item.text_inset,
        right: rect.right - item.text_inset,
        ..rect
    };
    let alignment = if item.rtl { DT_RIGHT } else { DT_LEFT };
    let mut wide: Vec<u16> = item.label.encode_utf16().collect();
    unsafe {
        DrawTextW(
            hdc,
            &mut wide,
            &mut text,
            DT_SINGLELINE | DT_VCENTER | alignment,
        );
        SelectObject(hdc, previous);
    }
}

/// Set once per popup: the rounded region is applied on the first item draw, when the native
/// menu window already has its final size.
static MENU_ROUNDED: AtomicBool = AtomicBool::new(false);

struct MenuSearch {
    hwnd: HWND,
}

unsafe extern "system" fn find_menu_window(window: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` points to the MenuSearch that lives for the whole enumeration.
    let search = unsafe { &mut *(data.0 as *mut MenuSearch) };
    let mut class = [0u16; 32];
    let length = unsafe { GetClassNameW(window, &mut class) };
    let name = String::from_utf16_lossy(&class[..length.max(0) as usize]);
    // The shell's popup-menu window class; restrict to this thread so another app's menu is
    // never touched.
    if name == "#32768" && unsafe { IsWindowVisible(window) }.as_bool() {
        search.hwnd = window;
        return BOOL(0);
    }
    BOOL(1)
}

/// Clips the native menu window to a rounded region matching the app's card radius, so the
/// popup has the same shape as the in-app surfaces (the corners show the desktop behind it).
fn round_menu_window(radius: f32) {
    if radius <= 0.5 {
        return;
    }
    let mut search = MenuSearch {
        hwnd: HWND::default(),
    };
    // SAFETY: the search struct outlives the enumeration and the callback only reads/writes it.
    unsafe {
        let _ = EnumThreadWindows(
            GetCurrentThreadId(),
            Some(find_menu_window),
            LPARAM((&mut search as *mut MenuSearch) as isize),
        );
    }
    let menu = search.hwnd;
    if menu.is_invalid() {
        return;
    }
    let mut rect = RECT::default();
    // SAFETY: valid window handle and out pointer.
    if unsafe { GetWindowRect(menu, &mut rect) }.is_err() {
        return;
    }
    let dpi = unsafe {
        let screen = GetDC(Some(menu));
        let dpi = GetDeviceCaps(Some(screen), LOGPIXELSY).max(96) as f32;
        ReleaseDC(Some(menu), screen);
        dpi
    };
    let diameter = ((radius * dpi / 96.0) * 2.0).round().max(2.0) as i32;
    // Inset the region by two pixels: the native menu chrome paints a 1 px border along the
    // window edge (light in light mode), which would otherwise show as a white outline around
    // the themed popup. Clipping it away leaves only our own background.
    let inset = ((2.0 * dpi / 96.0).round() as i32).max(1);
    // SAFETY: the region is handed to the window system, which owns it on success.
    unsafe {
        let region = CreateRoundRectRgn(
            inset,
            inset,
            rect.right - rect.left - inset + 1,
            rect.bottom - rect.top - inset + 1,
            diameter,
            diameter,
        );
        if region.is_invalid() {
            return;
        }
        if SetWindowRgn(menu, Some(region), true) == 0 {
            let _ = DeleteObject(HGDIOBJ(region.0));
        }
    }
}

/// Window subclass installed for the duration of one popup: GDI painting happens here because
/// the application's screen API only returns actions and cannot draw into the menu DC.
unsafe extern "system" fn dark_menu_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    match msg {
        WM_MEASUREITEM => {
            // SAFETY: Windows passes a valid MEASUREITEMSTRUCT for this owner-drawn menu.
            let measure = unsafe { &mut *(lparam.0 as *mut MEASUREITEMSTRUCT) };
            // SAFETY: itemData is the live DarkItem address stored by show_popup_menu.
            let item = unsafe { &*(measure.itemData as *const DarkItem) };
            measure.itemWidth = item.width as u32;
            measure.itemHeight = item.height as u32;
            LRESULT(1)
        }
        WM_DRAWITEM => {
            if !MENU_ROUNDED.swap(true, Ordering::Relaxed) {
                round_menu_window(f32::from_bits(data as u32));
            }
            // SAFETY: Windows passes a valid DRAWITEMSTRUCT and a live DarkItem.
            unsafe { draw_dark_item(&*(lparam.0 as *const DRAWITEMSTRUCT)) };
            LRESULT(1)
        }
        _ => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
    }
}

/// Shows a native popup menu at a screen position and returns the chosen item id.
/// The menu is painted with `colors` (from the active app theme), clipped to rounded corners of
/// `radius` (DIPs; the card radius) and mirrored for right-to-left languages.
pub fn show_popup_menu(
    owner: HWND,
    position: (i32, i32),
    entries: &[MenuEntry],
    rtl: bool,
    colors: MenuColors,
    radius: f32,
) -> Option<usize> {
    MENU_ROUNDED.store(false, Ordering::Relaxed);
    let (items, font) = build_dark_items(owner, entries, rtl, colors);
    let mut command = 0usize;
    // SAFETY: the menu, the rows and the font all outlive the modal TrackPopupMenuEx call;
    // the subclass is removed (and the handles released) before returning.
    unsafe {
        if let Ok(menu) = CreatePopupMenu() {
            // The menu window paints its padding/frame with this brush, so the whole popup
            // matches the theme instead of a themed list inside a shell-coloured frame.
            let background = CreateSolidBrush(colorref(colors.background));
            let info = MENUINFO {
                cbSize: size_of::<MENUINFO>() as u32,
                fMask: MIM_BACKGROUND,
                hbrBack: background,
                ..Default::default()
            };
            let _ = SetMenuInfo(menu, &info);
            for (entry, data) in entries.iter().zip(items.iter()) {
                let data_pointer = PCWSTR((&**data as *const DarkItem).cast());
                match entry {
                    MenuEntry::Separator => {
                        let _ = AppendMenuW(menu, MF_OWNERDRAW, 0, data_pointer);
                    }
                    MenuEntry::Item(item) => {
                        let flags = if item.enabled {
                            MF_OWNERDRAW
                        } else {
                            MF_OWNERDRAW | MF_GRAYED
                        };
                        let _ = AppendMenuW(menu, flags, item.id, data_pointer);
                    }
                }
            }

            // Required so the menu closes when the user clicks elsewhere.
            let _ = SetForegroundWindow(owner);
            let _ = SetWindowSubclass(
                owner,
                Some(dark_menu_subclass),
                SUBCLASS_ID,
                radius.to_bits() as usize,
            );
            command = TrackPopupMenuEx(
                menu,
                (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                position.0,
                position.1,
                owner,
                None,
            )
            .0 as usize;
            let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = RemoveWindowSubclass(owner, Some(dark_menu_subclass), SUBCLASS_ID);
            let _ = DestroyMenu(menu);
            let _ = DeleteObject(HGDIOBJ(background.0));
        }
        let _ = DeleteObject(HGDIOBJ(font.0));
    }
    (command != 0).then_some(command)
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

    #[test]
    fn menu_entries_keep_their_identity_and_enabled_state() {
        let entries = [
            MenuEntry::Item(item(12, "Refresh", true)),
            MenuEntry::Separator,
            MenuEntry::Item(item(13, "Settings", false)),
        ];
        match &entries[0] {
            MenuEntry::Item(item) => {
                assert_eq!(item.id, 12);
                assert!(item.enabled);
            }
            MenuEntry::Separator => panic!("expected an item"),
        }
        assert_eq!(entries[1], MenuEntry::Separator);
        match &entries[2] {
            MenuEntry::Item(item) => assert!(!item.enabled),
            MenuEntry::Separator => panic!("expected an item"),
        }
    }
}
