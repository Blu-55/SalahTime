//! Background UI Automation measurement of the Windows 11 taskbar.
//!
//! The visible taskbar buttons (weather/widgets, Start, search, running apps, notification area)
//! live inside Explorer's XAML content bridge, which is a single HWND spanning the whole
//! taskbar. Enumerating child windows therefore cannot see where those buttons actually are.
//! UI Automation exposes each of them as a button with a bounding rectangle, which gives the
//! host real occupied regions to avoid.
//!
//! Every UIA call into the taskbar is a *synchronous cross-process COM call onto Explorer's UI
//! thread*. Running those calls on the application's UI thread freezes the app whenever
//! Explorer is busy (Start menu, flyouts, focus changes) and can deadlock both processes,
//! because the widget is a child of the taskbar and Explorer may in turn be waiting on us.
//! All measurement therefore happens on a dedicated background thread (MTA) that publishes the
//! latest button rectangles into a small cache; the UI thread only ever reads the cache and
//! never blocks. Any failure simply leaves the previous cache in place (or empties it after
//! repeated failures), and the placement code falls back to HWND-only measurements.

use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_I4};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_ButtonControlTypeId,
    UIA_ControlTypePropertyId, UIA_SplitButtonControlTypeId,
};

use crate::Rect;

/// How often the worker refreshes the measurement on its own. Taskbar size changes are picked
/// up cheaply by the per-second `reposition` check and layout changes trigger `update_layout`,
/// so this poll is only a safety net for button changes: keep it infrequent, every UI
/// Automation query walks the whole taskbar tree cross-process.
const MEASURE_INTERVAL: Duration = Duration::from_secs(5);
/// After this many consecutive failed measurements the cache is dropped, so stale rectangles
/// (for example from a taskbar that has since been rebuilt) are never used for placement.
const MAX_CONSECUTIVE_FAILURES: u32 = 5;

struct WorkerState {
    /// Raw `Shell_TrayWnd` handle value (`0` = nothing to measure yet).
    taskbar: isize,
    shutdown: bool,
}

struct Inner {
    state: Mutex<WorkerState>,
    signal: Condvar,
    cache: Mutex<Option<Vec<Rect>>>,
}

/// Handle to the background measurement worker.
///
/// Cloning shares the same worker. The UI thread only calls the non-blocking read accessors.
#[derive(Clone)]
pub struct MeasurementHandle {
    inner: Arc<Inner>,
}

impl MeasurementHandle {
    /// Spawns the measurement worker thread. The thread idles until a taskbar handle is set.
    pub fn spawn() -> Self {
        let inner = Arc::new(Inner {
            state: Mutex::new(WorkerState {
                taskbar: 0,
                shutdown: false,
            }),
            signal: Condvar::new(),
            cache: Mutex::new(None),
        });
        let worker_inner = inner.clone();
        let _ = thread::Builder::new()
            .name("taskbar-uia".into())
            .spawn(move || worker_loop(worker_inner));
        Self { inner }
    }

    /// Points the worker at a taskbar window (raw handle value) and requests an immediate
    /// measurement. Safe to call repeatedly; safe to call with a stale handle after an
    /// Explorer restart, the worker just measures whatever the handle points at.
    pub fn set_taskbar(&self, taskbar_raw: isize) {
        if let Ok(mut state) = self.inner.state.lock() {
            state.taskbar = taskbar_raw;
            self.inner.signal.notify_all();
        }
    }

    /// The latest button rectangles in screen pixels. Never blocks: returns an empty list when
    /// nothing has been measured yet or the cache is momentarily locked by the worker.
    pub fn latest(&self) -> Vec<Rect> {
        self.inner
            .cache
            .lock()
            .map(|cache| cache.clone().unwrap_or_default())
            .unwrap_or_default()
    }
}

impl Drop for MeasurementHandle {
    fn drop(&mut self) {
        if let Ok(mut state) = self.inner.state.lock() {
            state.shutdown = true;
            self.inner.signal.notify_all();
        }
    }
}

fn worker_loop(inner: Arc<Inner>) {
    // The worker is a plain MTA thread: UIA client calls do not need a message pump there and
    // never re-enter this process's UI thread. COM is initialised once for the thread's life.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut consecutive_failures: u32 = 0;
    loop {
        // Wake on set_taskbar / shutdown, otherwise refresh every MEASURE_INTERVAL.
        let (taskbar_raw, shutdown) = {
            let guard = inner
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let (guard, _) = inner
                .signal
                .wait_timeout(guard, MEASURE_INTERVAL)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            (guard.taskbar, guard.shutdown)
        };
        if shutdown || taskbar_raw == 0 {
            if shutdown {
                return;
            }
            continue;
        }
        let taskbar = HWND(taskbar_raw as *mut core::ffi::c_void);
        let measured = unsafe { measure_buttons(taskbar) };
        match measured {
            Some(rects) => {
                consecutive_failures = 0;
                if let Ok(mut cache) = inner.cache.lock() {
                    *cache = Some(rects);
                }
            }
            None => {
                // A failed measurement (stale handle, Explorer mid-restart, UIA unavailable)
                // keeps the previous cache for a few cycles, then gives up on it.
                consecutive_failures += 1;
                if consecutive_failures >= MAX_CONSECUTIVE_FAILURES
                    && let Ok(mut cache) = inner.cache.lock()
                {
                    *cache = None;
                }
            }
        }
    }
}

/// Bounding rectangles (screen pixels) of the taskbar's UI Automation buttons, or `None` when
/// UI Automation is unavailable or the taskbar handle could not be resolved.
unsafe fn measure_buttons(taskbar: HWND) -> Option<Vec<Rect>> {
    // SAFETY: `taskbar` is the `Shell_TrayWnd` handle discovered by the host; COM was
    // initialised once for this (worker) thread, the automation object is used only on this
    // thread, and every COM call's result is checked before use.
    unsafe {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let root = automation.ElementFromHandle(taskbar).ok()?;
        // Buttons AND split buttons: with a left-aligned taskbar Windows places its own widgets
        // entry point (a split button, with the chevron) just left of the system tray — exactly
        // where the "right side" widget docks. Measuring plain buttons only missed that pill,
        // the widget was placed underneath the built-in widget and disappeared behind it.
        let buttons = automation
            .CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &variant_i32(UIA_ButtonControlTypeId.0),
            )
            .ok()?;
        let split_buttons = automation
            .CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &variant_i32(UIA_SplitButtonControlTypeId.0),
            )
            .ok()?;
        let condition = automation
            .CreateOrCondition(&buttons, &split_buttons)
            .ok()?;
        let found = root.FindAll(TreeScope_Descendants, &condition).ok()?;
        let length = found.Length().ok()?;
        let mut rects = Vec::new();
        for index in 0..length {
            let Ok(element) = found.GetElement(index) else {
                continue;
            };
            if let Ok(offscreen) = element.CurrentIsOffscreen()
                && offscreen.as_bool()
            {
                continue;
            }
            if let Ok(rect) = element.CurrentBoundingRectangle() {
                let converted = rect_to_rect(rect);
                if converted.width >= 1.0 && converted.height >= 1.0 {
                    rects.push(converted);
                }
            }
        }
        Some(rects)
    }
}

fn rect_to_rect(rect: RECT) -> Rect {
    Rect::new(
        rect.left as f32,
        rect.top as f32,
        (rect.right - rect.left) as f32,
        (rect.bottom - rect.top) as f32,
    )
}

/// Builds a `VT_I4` automation property value.
fn variant_i32(value: i32) -> VARIANT {
    let mut variant = VARIANT::default();
    variant.Anonymous = VARIANT_0 {
        Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 {
            vt: VT_I4,
            wReserved1: 0,
            wReserved2: 0,
            wReserved3: 0,
            Anonymous: VARIANT_0_0_0 { lVal: value },
        }),
    };
    variant
}
