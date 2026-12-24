//! Explorer and Recycle Bin helpers for the imported-sound list.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
    SHFileOperationW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::PCWSTR;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Moves `path` to the Recycle Bin (undoable by the user) instead of deleting it for good.
pub fn delete_to_recycle_bin(path: &Path) -> Result<(), String> {
    // `pFrom` is a double-null-terminated list of paths.
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.push(0);
    from.push(0);
    let mut operation = SHFILEOPSTRUCTW {
        hwnd: HWND::default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_mut_ptr()),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0 | FOF_NOERRORUI.0) as u16,
        ..Default::default()
    };
    // SAFETY: `from` is a valid double-null-terminated buffer that outlives the call; the
    // structure is fully initialised and owned by this function.
    let code = unsafe { SHFileOperationW(&mut operation) };
    if code != 0 {
        return Err(format!("Recycle bin move failed (SHFileOperationW {code})"));
    }
    if operation.fAnyOperationsAborted.as_bool() {
        return Err("Recycle bin move was aborted".to_string());
    }
    Ok(())
}

/// Opens Explorer at `folder`, selecting `file` inside it when given (silently ignored on
/// failure). Used by the imported-sound list.
pub fn open_in_explorer(folder: &Path, file: Option<&Path>) {
    let operation = wide("open");
    let target = wide(&folder.display().to_string());
    let parameters = file.map(|file| wide(&format!("/select,{}", file.display())));
    // SAFETY: every string buffer outlives the call; ShellExecuteW only reads them.
    unsafe {
        ShellExecuteW(
            None,
            PCWSTR(operation.as_ptr()),
            PCWSTR(target.as_ptr()),
            parameters
                .as_ref()
                .map_or(PCWSTR::null(), |params| PCWSTR(params.as_ptr())),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}
