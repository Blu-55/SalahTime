//! Per-user Windows startup registration (HKCU `Run` value `SalahTray`). No administrator rights.

use std::path::Path;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::core::PCWSTR;

pub const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Kept from the original build so an existing auto-start entry is replaced on the next launch.
pub const VALUE_NAME: &str = "SalahTray";
pub const MINIMIZED_ARGUMENT: &str = "--minimized";

/// `"<exe path>" --minimized` (quotes keep paths with spaces working).
pub fn build_command(exe_path: &str) -> String {
    format!("\"{exe_path}\" {MINIMIZED_ARGUMENT}")
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Creates or removes the startup entry. On failure returns `"StartupEntryFailed"`.
pub fn try_set_enabled(enabled: bool, exe_path: &Path) -> Result<(), &'static str> {
    let subkey = wide(RUN_KEY_PATH);
    let name = wide(VALUE_NAME);
    let mut key = HKEY::default();

    let outcome = unsafe {
        if enabled {
            let status = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut key,
                None,
            );
            if status != ERROR_SUCCESS {
                status
            } else {
                let command = build_command(&exe_path.to_string_lossy());
                let data = wide(&command);
                let bytes = std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2);
                RegSetValueExW(key, PCWSTR(name.as_ptr()), None, REG_SZ, Some(bytes))
            }
        } else {
            let status = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                None,
                KEY_SET_VALUE,
                &mut key,
            );
            if status != ERROR_SUCCESS {
                // Nothing to delete: the startup entry is already absent.
                ERROR_SUCCESS
            } else {
                let deleted = RegDeleteValueW(key, PCWSTR(name.as_ptr()));
                if deleted == ERROR_FILE_NOT_FOUND {
                    ERROR_SUCCESS
                } else {
                    deleted
                }
            }
        }
    };
    if !key.is_invalid() {
        unsafe {
            let _ = RegCloseKey(key);
        }
    }
    if outcome != ERROR_SUCCESS {
        super::log::warn("Startup entry update failed: Win32Error");
        return Err("StartupEntryFailed");
    }
    Ok(())
}

/// True when the `SalahTray` value exists under HKCU `Run`.
pub fn is_enabled() -> bool {
    let subkey = wide(RUN_KEY_PATH);
    let name = wide(VALUE_NAME);
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            None,
        )
    };
    result == ERROR_SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_quotes_the_executable_and_adds_minimized() {
        assert_eq!(
            build_command(r"C:\Program Files\SalahTime\SalahTime.exe"),
            "\"C:\\Program Files\\SalahTime\\SalahTime.exe\" --minimized"
        );
    }
}
