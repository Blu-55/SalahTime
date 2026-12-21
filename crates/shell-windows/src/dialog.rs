//! Native "open file" picker (`GetOpenFileNameW`) used for choosing a custom notification sound.

use std::path::PathBuf;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::core::PCWSTR;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Converts the localized filter (`name|pattern|name|pattern`) into the double-NUL terminated
/// `OPENFILENAME` filter format.
fn build_filter(filter: &str) -> Vec<u16> {
    let mut wide_filter: Vec<u16> = Vec::new();
    for part in filter.split('|') {
        wide_filter.extend(part.encode_utf16());
        wide_filter.push(0);
    }
    if wide_filter.is_empty() {
        wide_filter.push(0);
    }
    wide_filter.push(0);
    wide_filter
}

/// Shows the modal file picker owned by `owner`. Returns the selected path, or `None` when the
/// user cancelled.
pub fn pick_audio_file(owner: HWND, title: &str, filter_label: &str) -> Option<PathBuf> {
    let filter = build_filter(filter_label);
    let title_wide = wide(title);
    let mut file_buffer = vec![0u16; 1024];

    unsafe {
        let mut dialog: OPENFILENAMEW = std::mem::zeroed();
        dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        dialog.hwndOwner = owner;
        dialog.lpstrFilter = PCWSTR(filter.as_ptr());
        dialog.nFilterIndex = 1;
        dialog.lpstrFile = windows::core::PWSTR(file_buffer.as_mut_ptr());
        dialog.nMaxFile = file_buffer.len() as u32;
        dialog.lpstrTitle = PCWSTR(title_wide.as_ptr());
        dialog.Flags = OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_HIDEREADONLY;
        if !GetOpenFileNameW(&mut dialog).as_bool() {
            return None;
        }
    }

    let end = file_buffer.iter().position(|&c| c == 0).unwrap_or(0);
    if end == 0 {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&file_buffer[..end])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_is_split_into_double_nul_terminated_pairs() {
        let filter = build_filter("Audio files (*.wav;*.mp3)|*.wav;*.mp3|WAV files (*.wav)|*.wav");
        let parts: Vec<String> = filter
            .split(|&c| c == 0)
            .map(String::from_utf16_lossy)
            .collect();
        assert_eq!(parts[0], "Audio files (*.wav;*.mp3)");
        assert_eq!(parts[1], "*.wav;*.mp3");
        assert_eq!(parts[2], "WAV files (*.wav)");
        assert_eq!(parts[3], "*.wav");
        assert_eq!(&parts[4..], &["".to_string(), "".to_string()]);
    }
}
