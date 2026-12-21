//! Single-instance guard: named mutex `Local\SalahTray.SingleInstance` and wake-up event
//! `Local\SalahTray.SecondLaunch`, matching the original application.

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE, SetEvent,
};
use windows::core::PCWSTR;

const MUTEX_NAME: &str = "Local\\SalahTray.SingleInstance";
const EVENT_NAME: &str = "Local\\SalahTray.SecondLaunch";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Result of trying to become the primary instance.
pub enum Instances {
    /// We own the mutex. Keep this value alive for the lifetime of the process.
    Primary(SingleInstance),
    /// Another instance is running and was signalled with the second-launch event.
    AlreadyRunning,
}

pub struct SingleInstance {
    mutex: HANDLE,
    wake_event: HANDLE,
}

impl SingleInstance {
    /// Acquires the mutex and creates the wake-up event.
    pub fn acquire() -> Instances {
        let name = wide(MUTEX_NAME);
        let mutex = unsafe { CreateMutexW(None, true, PCWSTR(name.as_ptr())) };
        let Ok(mutex) = mutex else {
            // Without a mutex the app still runs; treat this process as primary.
            return match create_wake_event() {
                Some(wake_event) => Instances::Primary(Self {
                    mutex: HANDLE::default(),
                    wake_event,
                }),
                None => Instances::AlreadyRunning,
            };
        };
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already {
            // Signal the running instance and release our handle.
            if let Some(event) = open_wake_event() {
                unsafe {
                    let _ = SetEvent(event);
                    let _ = CloseHandle(event);
                }
            }
            unsafe {
                let _ = CloseHandle(mutex);
            }
            return Instances::AlreadyRunning;
        }
        match create_wake_event() {
            Some(wake_event) => Instances::Primary(Self { mutex, wake_event }),
            None => {
                unsafe {
                    let _ = CloseHandle(mutex);
                }
                Instances::AlreadyRunning
            }
        }
    }

    /// Handle of the manual-reset second-launch event (waited on by the shell window).
    pub fn wake_event(&self) -> HANDLE {
        self.wake_event
    }

    /// Consumes a pending second-launch signal. Returns true when another instance asked the
    /// running app to show itself.
    pub fn take_wake_signal(&self) -> bool {
        use windows::Win32::Foundation::WAIT_OBJECT_0;
        use windows::Win32::System::Threading::{ResetEvent, WaitForSingleObject};
        // SAFETY: the event handle is owned by this instance and valid until drop.
        unsafe {
            if WaitForSingleObject(self.wake_event, 0) == WAIT_OBJECT_0 {
                let _ = ResetEvent(self.wake_event);
                true
            } else {
                false
            }
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe {
            if !self.wake_event.is_invalid() {
                let _ = CloseHandle(self.wake_event);
            }
            if !self.mutex.is_invalid() {
                let _ = CloseHandle(self.mutex);
            }
        }
    }
}

fn create_wake_event() -> Option<HANDLE> {
    let name = wide(EVENT_NAME);
    // Manual reset so a signal that arrives while the UI is busy is not lost.
    unsafe { CreateEventW(None, true, false, PCWSTR(name.as_ptr())) }.ok()
}

fn open_wake_event() -> Option<HANDLE> {
    let name = wide(EVENT_NAME);
    unsafe {
        OpenEventW(
            SYNCHRONIZATION_SYNCHRONIZE | windows::Win32::System::Threading::EVENT_MODIFY_STATE,
            false,
            PCWSTR(name.as_ptr()),
        )
    }
    .ok()
}
