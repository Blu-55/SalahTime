# Acceptance Matrix

Status legend: `done` = automated (test/build) or code-verified; `manual` = needs a Windows
desktop run; `pending` = not yet implemented.

This matrix was refreshed after the second implementation pass of `IMPLEMENTATION_SPEC.md`.
See `FEATURE_TRACEABILITY.md` for per-idea detail and `TEST_BASELINE.md` for test counts.

## Headless layers (done)

| Area | Item | Status |
|---|---|---|
| prayer-engine | legacy calculation, timezone ids, time formatting | done (30 tests) |
| prayer-engine | explainable engine `advanced`: method registry, Isha/Asr rules, rounding, high-latitude trace, warnings | done (8 unit tests + regression against legacy) |
| settings | defaults, save/load, migration (schema 1->6), normalize, corrupt-file recovery, `StrictOfflineMode`, display/widget preferences | done (30 tests) |
| localization | en/ar key parity incl. new Strict Offline/receipt keys, argument formatting | done (6 tests) |
| app-core (baseline) | aladhan parsing, audio policy, daily schedule, location search, planner, scheduler | done (117 integration tests) |
| app-core | trust/receipts/freshness/fingerprint | done (5 tests) |
| app-core | method comparison and discrepancy policy | done (5 tests) |
| app-core | tabular Hijri, Ramadan, occasions | done (6 tests) |
| app-core | seasonal rules | done (8 tests) |
| app-core | atomic storage, backup recovery, offline calendar cache | done (7 tests) |
| app-core | CSV/JSON/ICS imports with DST policy | done (9 tests) |
| app-core | reminder matrix, planner, durable ledger | done (9 tests) |
| app-core | privacy gateway, runtime strict-offline enforcement, audit log, redaction, diagnostics | done (8 tests + 2 integration) |
| app-core | clock/timezone doctor | done (7 tests) |
| app-core | verification playground exports | done (5 tests) |
| app-core | personal data: saved locations, travel, mosques, events, journal, Ramadan, education | done (10 tests) |

## Windows layer

| Area | Item | Status |
|---|---|---|
| shell-windows | paths (`%LocalAppData%\SalahTime`, legacy `SalahTray` migration), log rotation, single instance, startup entry, tray icon geometry, dialog filter parsing, thread timer | done (13 unit tests); startup entry and second-instance wake smoke-tested earlier |
| taskbar-host | slot choice, discovery, UIA-assisted measurement, attach/layout, tray fallback | done (25 unit tests); manual multi-monitor/DPI matrix pending |
| audio-windows | rodio worker thread, single-player semantics | done (code); playback not audible in this test environment |
| ui-windows | Direct2D/DirectWrite screens; Tools window (Calendar, Doctor, Playground, Privacy); toast Open/Stop/Dismiss; high-contrast palette, numeral style, widget template/click action | done (48 unit tests); new UI not yet visually smoke-tested in Arabic/English |
| prayer-app | controller applies Strict Offline Mode at startup/save, builds `Snapshot.receipt`, opens the Tools window from the tray; existing scheduler/refresh/tray/windows | done (build/clippy/tests); manual smoke test of new UI pending |

## Wiring status of new headless features

| Feature | Status |
|---|---|
| Strict Offline Mode + localized error | wired |
| "Why this time?" receipt dialog (with freshness/adjustments) | wired |
| Saved locations/travel UI, mosque & iqamah import UI | headless only |
| Calendar month and week views, Hijri/Ramadan labels, week-start preference (Tools) | wired |
| Reminder matrix UI, multiple reminders, per-prayer sound routing, watchdog, toast snooze | headless only / pending |
| Toast Open / Stop sound / Dismiss buttons | wired |
| Tools Doctor / Playground / Privacy views | wired |
| Diagnostics preview and redacted JSON export (Tools -> Privacy) | wired (destination picker and ZIP pending) |
| Taskbar health center, multi-monitor | pending |
| Taskbar templates and click actions | wired |
| Adaptive layout, taskbar health center, multi-monitor | pending |
| Numeral preferences and high-contrast palette | wired |
| Theme gallery, 200-400% scaling, presets, Arabic font options | pending |
| SQLite (spec proposed) | not adopted — atomic JSON + `.bak` per ADR-0003 |

## Packaging

| Item | Status |
|---|---|
| assets (`assets/salah-time.ico`, `assets/Audio/chime.wav`) | done (unchanged) |
| build.rs resources (icon, manifest, version 2.2.0.0, chime copy) | done (build-time) |
| installer/SalahTime.iss | done (compile with ISCC if available) — not re-run |
| docs/AUDIO_LICENSES.md, docs/THIRD_PARTY_NOTICES.md, THIRD_PARTY_NOTICES.txt | done |
| SBOM, signing, reproducible builds, `cargo audit`/`cargo deny` | pending (not available here) |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace` | done (349 tests) |
| `cargo build --release --locked` | passed in this pass |

## Manual Windows checklist (not yet executed for this pass)

- [ ] Release build and installer compile; install, upgrade, uninstall, portable mode.
- [ ] Strict Offline Mode: toggle in Settings, confirm refresh/city search show the localized
      error and no network traffic is generated; restart and confirm the setting persists.
- [ ] "Why this time?" dialog in English and Arabic (RTL) in both themes; verify Esc/Enter/click
      dismiss and no receipt message when no schedule exists.
- [ ] Sleep/hibernate/resume, restart, clock/DST changes: no alert storm, no duplicate alerts.
- [ ] Windows notifications disabled/enabled, Focus Assist; toast Open / Stop sound / Dismiss
      buttons; snooze is not implemented yet.
- [ ] Tools window: month/week navigation, week-start preference and day selection (Hijri estimate clearly
      labelled), health check, verification CSV/JSON export, privacy dashboard clear actions;
      diagnostics preview and export, English and Arabic (RTL), 100-400% scaling.
- [ ] 100/200/300/400 % scaling, mixed-DPI monitors, light/dark/high-contrast themes.
- [ ] Arabic long names/prayer names, keyboard-only and Narrator navigation.
- [ ] Explorer/taskbar attach failure → tray mode remains usable.
