# ADR-0006: Taskbar integration and tray fallback

- **Status:** Accepted (extends D-09, D-10, D-23, D-29)
- **Date:** 2026-12-22
- **Context:** The in-taskbar widget is hosted on Windows 11 build ≥ 10.0.26100 by embedding
  a child window in `Shell_TrayWnd` beside the tray (strict Rust hosting; no Deskband11Lib
  compatibility mode). The specification asks for widget templates, adaptive sizing, click
  actions, multi-monitor placement, a taskbar health center and tray parity.

## Decision

1. **Fallback is the invariant.** Any failure to discover, measure, attach or lay out the
   widget degrades to tray-only mode, logs the reason and shows at most one non-blocking
   notice per session (D-09). Widget/taskbar failures must never crash the app.
2. **Strict host preserved.** The taskbar host measures free space (HWND enumeration merged
   with UIA button rectangles where available, D-23), chooses a slot and re-attaches after
   Explorer restart (`TaskbarCreated`) and re-asserts position during periodic re-measure.
   `TaskbarStripPlacement::LeftEdge` remains normalized as before.
3. **Tray parity remains the baseline.** The tray menu, tooltip and popup expose the schedule
   and core actions when the widget is unavailable; this is unchanged by this pass.
4. **Not yet implemented in this pass.** Widget display templates (countdown-only, time-only,
   name+countdown, full summary, minimal icon), adaptive layout for long Arabic text/large
   fonts/DPI changes, appearance controls (transparency, monochrome, high contrast), configurable
   click actions and middle-click, multi-monitor/choose-monitor support, and the dedicated
   taskbar health-center UI. These are tracked as pending in `FEATURE_TRACEABILITY.md`; the
   underlying attach/layout/fallback primitives in `taskbar-host` remain as covered by its 25
   unit tests.

## Consequences

- Future taskbar features must preserve the tray-only fallback and must not make the widget
  path mandatory for app functionality.
- Any new layout pass should only run when text, DPI, available space, theme or template
  changes (spec §35); the health center should surface the same state machine diagnostics that
  are logged today.
