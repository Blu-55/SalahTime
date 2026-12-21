//! Cross-thread wake-up helper: background workers (scheduler timers, refresh threads) post a
//! message to the controller window instead of touching UI state directly.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// A window handle that can be used from any thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WakeTarget {
    hwnd: HWND,
}

// The raw handle value is only ever passed back to `PostMessageW`, which is thread-safe.
unsafe impl Send for WakeTarget {}
unsafe impl Sync for WakeTarget {}

impl WakeTarget {
    pub fn new(hwnd: HWND) -> Self {
        Self { hwnd }
    }

    /// Posts `message` to the target window (no-op when the window is gone).
    pub fn post(&self, message: u32) {
        // SAFETY: the handle was valid when the target was created; PostMessageW fails safely
        // when the window has been destroyed in the meantime.
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), message, WPARAM(0), LPARAM(0));
        }
    }
}
