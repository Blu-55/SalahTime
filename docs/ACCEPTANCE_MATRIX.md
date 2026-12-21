# Acceptance Matrix

Status legend: `done` = automated (test/build) or code-verified; `manual` = needs a Windows
desktop run; `pending` = not yet implemented.

## Headless layers (fully done)

| Area | Item | Status |
|---|---|---|
| prayer-engine | offline calculation reference cases, timezone ids, time formatting | done (`cargo test -p prayer-engine`) |
| settings | defaults, save/load, migration, normalize, corrupt-file recovery | done (`cargo test -p settings`) |
| localization | en/ar key parity, argument formatting | done (`cargo test -p localization`) |
| app-core | aladhan parsing, audio policy, daily schedule, location, planner, scheduler (fake timers/clock) | done (109 tests) |

## Windows layer

| Area | Item | Status |
|---|---|---|
| shell-windows | paths (`%LocalAppData%\SalahTray`), 256 KB log rotation, single instance, startup entry, tray icon geometry, dialog filter parsing, thread timer | done (unit tests); startup entry and second-instance wake smoke-tested |
| taskbar-host | `choose_slot` gap search (leftmost fitting slot), taskbar discovery, UIA-assisted occupied-button measurement, attach/layout | done (unit tests); placement smoke-tested on Windows 11 |
| audio-windows | rodio worker thread, single-player semantics, start-reply | done (code); playback not audible in this test environment |
| ui-windows | Direct2D/DirectWrite screens (Schedule, Settings, Onboarding, Location, About, notification, taskbar widget/popup) | done (33 unit tests); all screens smoke-tested in Arabic (RTL) and English |
| prayer-app | full controller (scheduler, refresh, tray, windows, notifications) | done; smoke-tested (tray callbacks, second instance, `--minimized`, save/persistence, onboarding finish) |

## Packaging

| Item | Status |
|---|---|
| assets (`assets/salah-time.ico`, `assets/Audio/chime.wav`) | done |
| build.rs resources (icon, manifest, version 2.1.2.0, chime copy) | done (build-time) |
| installer/SalahTime.iss | done (compile with ISCC if available) |
| docs/AUDIO_LICENSES.md, docs/THIRD_PARTY_NOTICES.md, THIRD_PARTY_NOTICES.txt | done |
| verify.ps1 | done (static checks; Windows run items manual) |
| `cargo fmt --check`, clippy -D warnings, `cargo test --workspace`, `cargo build --release --locked` | done (209 workspace tests) |
