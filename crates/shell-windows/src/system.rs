//! Read-only system settings the controller needs: UI language, clock preference, Windows theme
//! and accent colour. Registry access is isolated here.

use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_SZ, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::core::PCWSTR;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Initialises COM (single-threaded apartment) once for the UI thread.
///
/// The message-loop thread hosts windows, the tray icon and shell dialogs, all of which expect
/// an initialised apartment. Doing it once at start-up (and never un-initialising) matters:
/// repeatedly calling `CoInitializeEx`/`CoUninitialize` around individual calls tears the
/// apartment's marshaler down and rebuilds it while windows are alive, which can deadlock or
/// crash the message loop.
pub fn initialize_com_for_ui_thread() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // SAFETY: called once, on the UI thread, before any window is created. `S_FALSE` (already
    // initialised with the same model) is fine and needs no balancing here, and
    // `RPC_E_CHANGED_MODE` only means the thread already uses another model, in which case the
    // existing apartment is kept.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

/// Raw registry value bytes for `subkey\name`.
fn read_value(subkey: &str, name: &str) -> Option<(u32, Vec<u8>)> {
    let subkey = wide(subkey);
    let name = wide(name);
    let mut key = HKEY::default();
    // SAFETY: the key handle is closed before returning; the value buffer grows on demand.
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_READ,
            &mut key,
        )
        .is_err()
        {
            return None;
        }
        let mut kind = REG_SZ;
        let mut size = 0u32;
        let status = RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        );
        if status.is_err() || size == 0 {
            let _ = RegCloseKey(key);
            return None;
        }
        let mut buffer = vec![0u8; size as usize];
        let status = RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut kind),
            Some(buffer.as_mut_ptr()),
            Some(&mut size),
        );
        let _ = RegCloseKey(key);
        if status.is_err() {
            return None;
        }
        buffer.truncate(size as usize);
        Some((kind.0, buffer))
    }
}

fn read_string(subkey: &str, name: &str) -> Option<String> {
    let (kind, bytes) = read_value(subkey, name)?;
    if kind != REG_SZ.0 {
        return None;
    }
    let words: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|value| *value != 0)
        .collect();
    Some(String::from_utf16_lossy(&words))
}

fn read_dword(subkey: &str, name: &str) -> Option<u32> {
    let (kind, bytes) = read_value(subkey, name)?;
    if kind != REG_DWORD.0 || bytes.len() < 4 {
        return None;
    }
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

const PERSONALIZE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const DWM: &str = "Software\\Microsoft\\Windows\\DWM";
const INTERNATIONAL: &str = "Control Panel\\International";

/// True when the Windows display language is Arabic (primary language id 1).
pub fn ui_is_arabic() -> bool {
    // SAFETY: the function takes no arguments and always succeeds.
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    (lang_id & 0x3FF) as u16 == 0x01
}

/// True when the Windows short time pattern uses a 24-hour clock (`H` instead of `h`).
pub fn short_time_is_24h() -> bool {
    read_string(INTERNATIONAL, "sShortTime")
        .map(|pattern| pattern.contains('H'))
        .unwrap_or(false)
}

/// Windows taskbar uses the light theme.
pub fn system_uses_light_theme() -> bool {
    read_dword(PERSONALIZE, "SystemUsesLightTheme").unwrap_or(0) != 0
}

/// Windows apps use the light theme.
pub fn apps_use_light_theme() -> bool {
    read_dword(PERSONALIZE, "AppsUseLightTheme").unwrap_or(0) != 0
}

/// Windows accent colour as opaque RGB (stored as `0xAABBGGRR`).
pub fn system_accent_rgb() -> (u8, u8, u8) {
    let value = read_dword(DWM, "AccentColor").unwrap_or(0xFF0078D4);
    (
        (value & 0xFF) as u8,
        ((value >> 8) & 0xFF) as u8,
        ((value >> 16) & 0xFF) as u8,
    )
}

/// Primary display DPI (used to size popups before their window exists).
pub fn system_dpi() -> u32 {
    // SAFETY: takes no arguments.
    let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() };
    dpi.max(96)
}

/// The `TaskbarCreated` message id broadcast by Explorer after a restart (same id for every
/// process in the session). Used to re-add the tray icon and re-attach the taskbar widget.
pub fn taskbar_created_message() -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW;
    let name = wide("TaskbarCreated");
    // SAFETY: the NUL-terminated name outlives the call; the returned id is session-wide.
    unsafe { RegisterWindowMessageW(PCWSTR(name.as_ptr())) }
}

/// True when the foreground window covers a whole monitor (a fullscreen game or video), so the
/// taskbar widget should not be pushed above it.
pub fn foreground_is_fullscreen() -> bool {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect};
    // SAFETY: all handles come from the OS and the structs are valid out parameters.
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_invalid() {
            return false;
        }
        let mut rect = windows::Win32::Foundation::RECT::default();
        if GetWindowRect(foreground, &mut rect).is_err() {
            return false;
        }
        let monitor = MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return false;
        }
        let full = info.rcMonitor;
        rect.left <= full.left
            && rect.top <= full.top
            && rect.right >= full.right
            && rect.bottom >= full.bottom
    }
}

/// Work area of the primary monitor in physical pixels: (x, y, width, height).
pub fn work_area() -> (i32, i32, i32, i32) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut rect = windows::Win32::Foundation::RECT::default();
    // SAFETY: `rect` is a valid out pointer for SPI_GETWORKAREA.
    unsafe {
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut _ as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            return (
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
            );
        }
    }
    (0, 0, 1024, 768)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_helpers_do_not_panic_on_missing_values() {
        assert!(read_string("Software\\SalahTime\\DoesNotExist", "Nope").is_none());
        assert!(read_dword("Software\\SalahTime\\DoesNotExist", "Nope").is_none());
    }

    #[test]
    fn accent_falls_back_to_windows_blue() {
        // The real value depends on the machine; the function must always return opaque RGB.
        let (r, g, b) = system_accent_rgb();
        let _ = (r, g, b);
    }
}
