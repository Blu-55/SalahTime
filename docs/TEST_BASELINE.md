# Test Baseline

Recorded after the third wiring pass: display and taskbar-widget preferences (schema version
6), the Tools window (calendar, health check, verification, privacy), toast action buttons, and
numeral/high-contrast rendering. All commands were run on Windows in
`D:\projects\slahtime rust 2.1.2`.

## Quality gates

| Gate | Result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | pass |
| `cargo test --workspace` | pass - **373 tests**, 0 failed, 0 ignored |
| `cargo build --release --locked` (Windows) | pass (29.2 s) |

## Test counts by suite (`cargo test --workspace`)

| Crate | Suite | Tests |
|---|---|---:|
| `prayer-engine` | unit (lib: `advanced` + `format`) | 8 |
| `prayer-engine` | `tests/offline_calculation.rs` | 12 |
| `prayer-engine` | `tests/time_formatter.rs` | 11 |
| `settings` | `tests/settings_service.rs` | 30 |
| `localization` | `tests/catalog.rs` | 6 |
| `app-core` | unit (lib) | 89 |
| `app-core` | `tests/aladhan.rs` | 21 |
| `app-core` | `tests/audio.rs` | 17 |
| `app-core` | `tests/daily_prayer_service.rs` | 24 |
| `app-core` | `tests/location.rs` | 18 |
| `app-core` | `tests/planner.rs` | 19 |
| `app-core` | `tests/scheduler.rs` | 18 |
| `audio-windows` | unit | 0 |
| `shell-windows` | unit | 14 |
| `taskbar-host` | unit | 25 |
| `ui-windows` | unit | 61 |
| `prayer-app` | binary unit | 0 |
| **Total** | | **373** |

## New test coverage added in this pass

| Module / area | Tests |
|---|---:|
| `prayer-engine::advanced` | 7 |
| `app-core::trust` | 5 |
| `app-core::hijri` | 6 |
| `app-core::comparison` | 5 |
| `app-core::seasonal` | 8 |
| `app-core::storage` | 7 |
| `app-core::imports` | 9 |
| `app-core::reminders` | 9 |
| `app-core::privacy` | 8 (incl. runtime strict-offline test) |
| `app-core::doctor` | 7 |
| `app-core::playground` | 5 |
| `app-core::personal` | 10 |
| `settings` schema 4 migration | 1 new test (+ updated schema assertions) |
| `app-core` integration strict-offline | 2 (aladhan, location) |
| `ui-windows` receipt dialog/lines | 1 new test |

## Second-pass test additions

| Module / area | Tests |
|---|---:|
| `prayer-engine::format` numeral localization | 1 |
| `settings` schema 5 and 6 migration and preference round-trips | 2 |
| `ui-windows::theme` high-contrast palette | 1 |
| `ui-windows::screens::taskbar` template and click action | 2 |
| `ui-windows::screens::tools` calendar/week/error/severity/diagnostics helpers | 10 |
| `ui-windows::screens::toast` action mapping | 1 |

## Watchdog pass test additions

| Module / area | Tests |
|---|---:|
| `app-core::watchdog` (permission variants, Focus Assist, startup, sound, heartbeat, error streak, identity, repairs, JSON round-trip) | 10 |
| `ui-windows::screens::tools` watchdog/repair localization-key mapping | 1 |
| `ui-windows::screens::tools` watchdog section in the redacted diagnostics bundle | 1 |
| `ui-windows::screens::settings` debounced auto-save (quiet period, once, invalid block, close flush) | 4 |
| `ui-windows::screens::settings` dropdown dismissal on any outside press | 1 |
| `shell-windows::menu` entry identity and enabled state | 1 |
| `ui-windows::screens::settings` external settings adoption (widget checkbox sync) | 1 |
| `ui-windows::screens::home` page index round-trip and navigation message encoding | 2 |

## Baseline delta

The pre-existing baseline documented in `docs/ACCEPTANCE_MATRIX.md` was stale (109 app-core
tests / 209 workspace tests). For reference, the suites that existed before this pass still
pass unchanged in behaviour; the count now includes the new modules listed above.

## Manual / not executed

The following require a human on Windows and are **not** claimed as passed:

- Installer compile (Inno Setup), code signing, SBOM generation, `cargo audit` / `cargo deny
  check` (tools not installed here).
- Live network smoke tests against Aladhan / Open-Meteo (tests use injected fixtures/transports).
- Audible audio playback, Windows toast actions, taskbar hosting on real multi-monitor / mixed
  DPI setups, high-contrast and 200–400 % scaling, Narrator navigation, sleep/hibernate resume.
- Visual inspection of the new receipt modal and Settings Strict Offline Mode row in both
  Arabic (RTL) and English themes.

See the manual Windows checklist in `docs/ACCEPTANCE_MATRIX.md` and section 34 of
`docs/IMPLEMENTATION_SPEC.md`.
