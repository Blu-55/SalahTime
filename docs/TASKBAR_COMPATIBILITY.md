# Taskbar Compatibility — Strict Rust Hosting

SalahTime hosts its compact next-prayer widget inside the Windows 11 taskbar. The original .NET app
did this with the third-party `Deskband11Lib.Wpf` package. The Rust rebuild reimplements the
required hosting behaviour in **`crates/taskbar-host`** using only Rust and documented/ordinary
Win32 APIs through `windows-rs`. **No Deskband11Lib assembly is shipped, loaded or invoked.** No
code is injected into Explorer; the widget is a separate, non-activating window positioned over a
free slot of the taskbar and clipped to it.

## Supported configuration

| Item | Value |
|---|---|
| Strict Rust mode | Default and only compiled mode |
| Compatibility mode (Deskband11Lib DLL) | **Not enabled** — would require explicit user approval and a separate `deskband-compat` feature; not built into this installer |
| Minimum OS for hosting | Windows 11 build **10.0.26100** (24H2) or later |
| Earlier Windows (10, Windows 11 < 24H2) | Tray-only mode; Settings shows `TaskbarWidgetUnavailable` |
| Taskbar variants | Primary `Shell_TrayWnd` and secondary monitors `Shell_SecondaryTrayWnd` (widget attaches to the primary taskbar only, matching the original) |

## Module state machine

`crates/taskbar-host/src/lib.rs` exposes a host object with the lifecycle stages requested by the
specification:

1. **Discover** — locate `Shell_TrayWnd` (and enumerate `Shell_SecondaryTrayWnd` for change
   notifications) with `FindWindowW`, verify the process is Explorer, read the taskbar rect,
   DPI (per-monitor v2 via `GetDpiForWindow`) and taskbar alignment (icons centred vs left).
2. **Measure** — use UI Automation (`IUIAutomation`, `CUIAutomation`) on the taskbar HWND to find
   the bounding rects of the taskbar's buttons (`ControlType=Button` descendants via
   `CreatePropertyCondition`/`FindAll`), drop off-screen/empty/oversized rects, convert them to
   taskbar-relative coordinates and merge them with the classic child-window enumeration
   (`TrayNotifyWnd`, `Start`, `MSTaskListWClass`, …). Candidate free slots are the gaps
   ≥ 196 × 48 (scaled by DPI/96) between occupied rects; left-edge docking prefers the free slot
   at the left edge when icons are left-aligned, and the slot immediately after the centred
   Start/app group when icons are centred. If UIA yields no usable rectangles, the host falls
   back to the HWND enumeration alone and then to a conservative slot computed from the taskbar
   rect and the known tray/Start widths. On Windows 11 the XAML taskbar buttons (weather, Start,
   search, app buttons, tray) sit inside one full-width `DesktopWindowContentBridge` HWND that
   child enumeration cannot see, which is why UIA is consulted first.
3. **Attach** — create a borderless child HWND of the taskbar window
   (`WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN`, `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`, no
   `WS_VISIBLE` until first paint), or a topmost no-activate owned window clipped to the taskbar
   if Explorer refuses child parenting. The window never takes focus: mouse messages are handled
   in `WM_MOUSEACTIVATE` (`MA_NOACTIVATE`) and `WM_NCHITTEST` returns `HTCLIENT`.
4. **UpdateLayout** — recompute the slot, call `SetWindowPos` with `SWP_NOACTIVATE | SWP_NOZORDER`
   (child) and update the clip region (`SetWindowRgn` or child clipping) so nothing draws outside
   the taskbar bounds. Runs on taskbar geometry change, DPI change, display change, settings style
   change (visual only, no host recreation), once a minute to follow taskbar layout changes that
   broadcast nothing, and whenever Explorer raises `TaskbarCreated`. A failed attach is retried
   once per second (six attempts) instead of discarding the widget. Because the widget is a
   separate topmost window, its z-order above the taskbar is re-asserted every second (skipped
   while the popup is open or a fullscreen foreground window would be covered).
5. **Detach** — destroy the widget HWND, unregister UIA event handlers, release COM objects.
6. **Recreate** — Detach → Discover → Measure → Attach → UpdateLayout. Used after Explorer restart,
   taskbar re-creation (`TaskbarCreated` message), monitor/DPI topology changes and when the user
   re-enables the widget after hiding it (the original fully discards the window).
7. **ShutDown** — Detach, unsubscribe from events, clear timers. Idempotent.

Layout passes are debounced (≈120 ms) and guarded against re-entrancy; all host calls run on the
UI thread that owns the hidden message window.

## Explorer restart, DPI and monitor handling

- A message-only listener receives the broadcast `TaskbarCreated` message and Explorer's
  `NameSurfaced`/`Reconnected` notifications; the host then waits ~1 s (as the original did) before
  Recreate.
- `WM_DPICHANGED`, `WM_DISPLAYCHANGE` and `WM_SETTINGCHANGE` (`SPI_SETWORKAREA`) trigger
  UpdateLayout; a change of taskbar HWND triggers Recreate.
- Widget size is 196 × 48 DIPs scaled by the taskbar DPI; text and icons are rendered per-monitor
  DPI aware.
- Windows light/dark mode and accent colour changes are observed and repaint the widget and popup
  live; the style switch between Islamic and Windows 11 never destroys the host window.

## Failure handling and degraded mode

Any failure in Discover, Measure, Attach or UpdateLayout is treated as non-fatal:

1. The host tears down any partial state (Detach).
2. A structured warning is written to `%LocalAppData%\SalahTime\logs\salah.log` with the stage and
   Win32 error code (e.g. `taskbar host: attach failed (stage=Attach, hwnd=0x…, err=5)`).
3. The application enters **tray-only degraded mode**: tray icon, tooltip, menus, notifications,
   audio, all windows and the scheduler continue to work.
4. One non-blocking notice per run is shown (notification toast using the localized
   `TaskbarWidgetUnavailable` text or the host failure notice); Settings disables the widget option
   and displays the same explanation.
5. Retry occurs on the next taskbar/Explorer event or when the user presses Save in Settings; no
   busy loop or polling.

## Compatibility mode policy (inactive)

The specification allows a compatibility mode using the original `Deskband11Lib` NuGet package and
a bundled DLL only with explicit user approval. No such approval has been requested or granted, so
the compatibility path is not compiled, not bundled and not referenced by the build. The historical
credit in `THIRD_PARTY_NOTICES.txt` is retained because the design was informed by that library's
documented hosting approach; no third-party code is linked.

## Embedded child-window placement (current design)

The widget is no longer a topmost window floating over the taskbar. It follows the proven
"layered child window embedded in `Shell_TrayWnd`" technique:

1. Find `Shell_TrayWnd` and its notification area `TrayNotifyWnd`.
2. Create the widget as a borderless layered window (`WS_EX_LAYERED | WS_EX_TOOLWINDOW |
   WS_EX_NOACTIVATE`), then `SetParent` it into `Shell_TrayWnd` **and** change its style from
   `WS_POPUP` to `WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS` (`SetParent` alone does not do that).
3. Place it immediately left of `TrayNotifyWnd` (8 px gap, vertically centred), in the taskbar's
   client coordinates, and keep it at `HWND_TOP` among the taskbar's children so it stays above
   Explorer's XAML bridge.
4. Draw with `UpdateLayeredWindow` + `AC_SRC_ALPHA`. For a child window no destination point is
   passed (it would be read in parent-client coordinates); `SetWindowPos` owns the position.
5. Never cover taskbar buttons: UI Automation supplies the real button rectangles. If the
   preferred 196 px does not fit between the nearest button and the tray, the widget shrinks to
   150 px; below that it stays hidden and retries (the tray icon remains the fallback).
6. If `TrayNotifyWnd` is missing or zero-sized (start-up), the right-most free gap is used and the
   layout is retried for 30 seconds.
7. Because the widget is a child of the taskbar, it hides with it (full-screen apps, auto-hide)
   and works the same with a centred or a left-aligned Start button. After an Explorer restart
   (`TaskbarCreated`) the old child is gone, so a new widget window is created.

This relies on undocumented Explorer window layout; the notification-area icon is always kept.

## Widget side: left or right

Settings > Appearance > Taskbar display has a **Widget position** choice, stored as `TaskbarSide`
(`"Left"` or `"Right"`, default `Right`, which is the behaviour before this setting existed).

- **Right**: immediately left of the notification area, as described above.
- **Left**: the first free gap scanning from the taskbar's left edge. With a centred Start button
  that is the very left edge; if the taskbar has a widgets/weather button there, the widget goes
  right after it. Gaps narrower than 150 px are skipped, a gap between 150 and 196 px shrinks the
  widget, and it never gets closer than 8 px to a button or to the notification area. If UI
  Automation reports no buttons at all, the widget waits instead of guessing and retries.
- Changing the side takes effect on Save, without a restart. While docked left, the buttons are
  re-checked every few seconds so a newly opened app that shifts the centred icons leftwards
  moves the widget or hides it rather than covering the button.
- The popup is centred over the widget and then kept inside the screen's work area, so it also
  opens correctly at the left or right end.

## Widget style

Only the Windows 11 style is drawn. `TaskbarStyle` is still read from `settings.json` so older
files load, but any value (including the removed `"Islamic"`) is normalized to `"Windows11"`.

## Notification-area icon

The icon is registered with `NIF_MESSAGE | NIF_ICON | NIF_TIP`. `NIF_ICON` must be present or the
shell ignores the icon handle and shows an empty slot. Windows 11 may place a new icon in the
"hidden icons" overflow (^) until the user drags it out or enables it under Settings >
Personalization > Taskbar > Other system tray icons; an application cannot change that choice.
