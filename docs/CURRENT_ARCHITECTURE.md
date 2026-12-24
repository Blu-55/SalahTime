# Current Architecture

This document describes the workspace as it exists after the first implementation pass of the
specification in `docs/IMPLEMENTATION_SPEC.md`. It replaces no existing contract docs; it is the
entry point that ties them together.

## 1. Workspace layout

| Crate / app | Responsibility | Platform |
|---|---|---|
| `crates/prayer-engine` | Headless prayer-time domain: types, method catalogue, astronomical calculation, time zones, formatting. No Win32, GUIs, tray, audio or networking. | portable |
| `crates/settings` | Versioned, validated `AppSettings` (schema 8), migration, normalization, atomic JSON persistence. | portable |
| `crates/localization` | Fluent bundles (`resources/locales/en.ftl`, `ar.ftl`) and key-parity tests. | portable |
| `crates/app-core` | Application logic: providers, privacy gateway, scheduling, reminders, imports, offline cache, doctor, watchdog, playground, personal data. | portable |
| `crates/shell-windows` | Win32 shell glue: paths, logging, single instance, startup entry, tray, timers, notifications, wake, dialogs. | Windows |
| `crates/audio-windows` | Dedicated-thread audio playback (`rodio`). | Windows |
| `crates/taskbar-host` | Taskbar discovery, free-slot measurement and widget hosting with tray fallback. | Windows |
| `crates/ui-windows` | Retained Direct2D/DirectWrite painter, theme tokens, `Interaction` input model, all screens. | Windows |
| `apps/prayer-app` | Composition root/controller: loads settings, owns the scheduler, refreshes schedules, routes window and tray actions. | Windows |

`docs/IMPLEMENTATION_SPEC.md` is the working copy of the implementation specification.
`docs/OPEN_DECISIONS.md` records product decisions (D-01 to D-41).
`docs/PARITY_MATRIX.md`, `docs/SCREEN_CONTRACTS.md`, `docs/SOURCE_INVENTORY.md` and
`docs/TASKBAR_COMPATIBILITY.md` describe the parity-port baseline.

## 2. Data flow

```
settings.json ──► settings::SettingsService (validate / migrate / normalize)
                         │
                         ▼
              AppSettings ───────────────────────────────┐
                         │                              │
                         ▼                              ▼
      app_core::trust::calc_request_from_settings   privacy::set_strict_offline
                         │                              │
                         ▼                              ▼
 prayer_engine::calculate_detailed / legacy calculate   outbound URLs pass
                         │                              privacy::check_outbound
                         ▼                              (before ureq transport)
      app_core::trust::ScheduleModel + ScheduleReceipt        │
                         │                                     ▼
                         ▼                            allowlist / audit log
      app_core::reminders (plan + durable ledger)
                         │
                         ▼
   apps/prayer-app controller ──► Snapshot ──► ui-windows screens
```

Key rules:

- **Instants** are stored in UTC; every schedule keeps its civil date and IANA time zone.
- **Schedule provenance** is explicit: `ScheduleOrigin` is `OnlineProvider` or
  `OfflineCalculation`, and `Freshness` distinguishes online, cached and calculated-on-device.
  Nothing falls back from one source to another silently; an imported schedule is a separate
  `ScheduleReceipt` shape whose calculation fields read "Not applicable".
- **Adhan and iqamah are distinct**: imported mosque times carry iqamah times alongside the
  calculated adhan schedule; the two are never merged into one unlabeled time.
- **Strict Offline Mode** is a process-wide runtime switch (`app_core::privacy::set_strict_offline`)
  consulted by `check_outbound` before any transport is constructed. Both built-in network
  entry points (`AladhanProvider::get_timings`, `location::search`) call it. The controller applies
  it at startup and immediately after settings are saved.
- **Notifications** use stable event identities and a bounded ledger with an at-most-once
  decision; only one alert may fire per pass and overdue alerts are skipped, not replayed.

## 3. Prayer-time calculation

- `prayer_engine::calculate` / `calculate_timings` remain the legacy reference implementation and
  are untouched so the WPF parity tests keep passing.
- `prayer_engine::advanced` is the explainable engine: `CalcRequest`, `calculate_detailed`,
  `MethodSpec` / `method_spec` / `all_method_specs`, `IshaRule`, `RoundingPolicy`,
  `HighLatitudeTrace`, `BoundaryDecision`, `RawSolution`, `PrayerTrace`, `PrayerTimeDetail`,
  `CalcWarning`, `ENGINE_VERSION = "prayer-engine-<pkg>+detail1"`. The detailed engine was
  verified to reproduce legacy `calculate_timings` across methods, Asr schools and Isha rules on
  fixture locations.
- `app_core::trust` converts calculation results into `ScheduleModel` values with UTC instants
  and `ScheduleReceipt`s; `calc_request_from_settings` builds a request from `AppSettings`.
- `app_core::comparison` compares method definitions and schedules (signed offsets, crossing
  midnight, minor/major/missing discrepancy policy).
- `app_core::hijri` provides a tabular (Kuwaiti) Hijri conversion marked `estimated: true` and
  Ramadan helpers.
- `app_core::seasonal` stores bounded rules (Gregorian or Hijri windows, ±60 minute offsets,
  max 16 rules), validates them and records seasonal adjustments in receipts separately from
  manual adjustments.

## 4. Persistence and offline cache

- Persistence is atomic JSON: write to a temporary file in the same directory, replace the
  target, keep the previous file as `<name>.bak`; corrupt primaries recover from the backup and
  are repaired. **SQLite was not introduced** (see ADR-0003 and D-31).
- `settings::AppSettings` is at schema 8. v4 adds `StrictOfflineMode` (default `false`); v5
  adds display and taskbar-widget preferences (`NumeralStyle`, `HighContrast`, `TaskbarTemplate`,
  `TaskbarClickAction`); v6 adds the calendar week-start preference; v7 adds `ShowCards` (default
  `true`, hides card boxes when off); v8 adds per-prayer alert/sound switches (`AlertPrayers`,
  `SoundPrayers`) and sounds for the pre/after reminders (`PrePrayerSound`, `AfterPrayerSound`).
  Earlier schemas migrate sequentially and existing user choices are preserved; schema 1->2->3
  behaviour is unchanged.
- `app_core::storage::OfflineCalendarCache` (`generate`, `serve`, `lookup`, `month_dates`,
  `year_dates`, `prune_before`) generates and stores bounded month ranges keyed by a fingerprint
  of every calculation input. Missing solutions are recorded as unavailable, never fabricated;
  stored days load as `Freshness::Cached`.
- `app_core::reminders` persists its delivery ledger; `app_core::personal` persists saved
  locations, travel windows, mosques, custom events, journal and Ramadan data in a single
  validated document with backup recovery.

## 5. Imports

`app_core::imports` parses CSV, JSON and ICS (and rejects unsupported constructs explicitly):

- caps: 512 KiB input, 400 days;
- UTC `DTSTART`, recurrence rules (`RRULE`) and all-day events are rejected rather than guessed;
- wall-clock times are resolved against an IANA zone with explicit DST gap (error) and overlap
  (earlier instant) decisions;
- previews report bad cells per row, and conversion builds imported schedules with labeled
  iqamah times.

## 6. Privacy and diagnostics

`app_core::privacy` contains:

- `GatewayPolicy` (`standard()` = HTTPS only + allowlist `api.aladhan.com`,
  `geocoding-api.open-meteo.com`; `strict_offline()` = everything blocked);
- `AuditedGateway<T: Transport>` and the process-wide runtime helpers `set_strict_offline`,
  `strict_offline`, `runtime_policy`, `check_outbound`, `runtime_audit_recent`,
  `clear_runtime_audit`;
- `AuditLog` (bounded at 200 entries) storing host/purpose/outcome/time, never query strings;
- `redact` / `Redacted` for free-text logs and `DiagnosticReport` with typed sensitivity marking
  that serializes sensitive fields as `<redacted>`;
- `privacy_summary` and `clear_files` used by the privacy dashboard.

The Aladhan provider and city search call `check_outbound` before creating a `ureq` agent, and
map a strict-offline block to `ErrorKeys::STRICT_OFFLINE`.

## 7. Diagnostics and reliability helpers

- `app_core::doctor`: wall-clock vs monotonic drift classification (warning at 2 s, critical at
  30 s), backwards-jump flag, timezone validation, DST transition lookup accurate to 1 s over
  370 days, and a `DoctorReport` whose `overall` ignores informational checks.
- `app_core::watchdog`: notification/audio/scheduler health policy. Takes a `WatchdogInputs`
  sample (Windows toast permission, Focus Assist state, identity readiness, startup entry,
  sound file, scheduler heartbeat, notifier error streak) and returns `WatchdogReport`
  findings with `RepairAction`s; the Tools health page renders and dispatches them.
- `app_core::playground`: comparison text/JSON/CSV, cache CSV with UTC instants and provenance,
  and ICS export with stable UIDs, UTC `DTSTART`, RFC 5545 escaping and 75-octet folding.
- `app_core::error_keys`: includes `ErrStrictOffline` and the pre-existing provider,
  calculation, cancellation and location keys; both locales define matching strings.

## 8. Windows layer and UI wiring status

The Windows layer (Direct2D/DirectWrite screens, tray, taskbar host, audio, notifications)
predates the new headless modules. Wiring completed in this pass:

| Feature | State |
|---|---|
| Strict Offline Mode setting | `AppSettings.StrictOfflineMode`, Settings → General checkbox + hint, runtime enforcement in providers and city search, localized error string. |
| "Why this time?" receipt | Schedule footer **Why this time?** button opens an in-window modal listing per-prayer receipt summaries and technical provenance; built in the controller via `ScheduleReceipt::from_display_schedule`. |
| Tools window | `WindowKind::Tools` with Calendar (month and week views, selected-day prayer times + tabular Hijri/Ramadan labels, retry for failed days), Doctor (`doctor::diagnose` + `watchdog::evaluate` with repair buttons), Playground (method comparison, CSV/JSON export to the data folder) and Privacy (`privacy_summary`, runtime audit, clear actions). Its tabs are now embedded in the main window's Calendar page. |
| Diagnostics export | Privacy view previews a redacted `DiagnosticReport` and saves it as JSON in the data folder; ZIP packing and destination picking pending. |
| Display preferences | `NumeralStyle` applied in `Snapshot::prayer_time`/`compact_countdown`; editable in Settings -> Appearance. The legacy `HighContrast` field is still persisted and reported by diagnostics, but the palette option was removed. |
| Settings auto-save | The Settings screen saves every valid edit automatically after an 800 ms quiet period (1 s window timer drives the debounce). Enter still applies immediately and validates; Close, Escape and the window X flush a pending edit before closing. Half-typed or out-of-range prayer adjustments block the automatic save instead of persisting garbage. Each page lays its cards out in two columns (reading-order aware for RTL) so nothing needs scrolling; a draggable scrollbar appears if a page ever overflows. |
| Taskbar widget preferences | `TaskbarTemplate` (Full/Compact/TextOnly) and `TaskbarClickAction` (Popup/Schedule/Refresh) in `ui_windows::screens::taskbar`, editable in Settings -> Appearance. The strip keeps the Windows 11 taskbar look; its popup now uses the app theme (background, gold accent, high contrast) so it follows Settings -> Appearance. |
| Toast actions | Open, Stop sound and Dismiss buttons on the notification toast; clicking elsewhere still dismisses. Snooze is not implemented (D-39). |
| Schedule window height | Grown from 780×500 to 780×560 to give the footer room; Settings General card grew to fit the new toggle. |
| Main-window navigation | `ui_windows::screens::home::HomeScreen` in `WindowKind::Schedule` is the single application window: sidebar Prayer Times / Calendar / Settings / About plus the version label. The dashboard shows the Next Prayer card, the five prayer rows (next highlighted), a month calendar card with Hijri date and the source/receipt footer. Calendar embeds the Tools tabs, Settings embeds the Settings pages, About embeds the About content; the standalone Tools/Settings/About windows are no longer opened by navigation (the Location dialog stays separate). |
| Dark popup menus | Tray and taskbar-widget menus are owner-drawn in the app's dark palette (GDI), mirrored in Arabic. The widget menu no longer has "Today's prayer times"; the tray menu no longer has "Today's prayer times" or "Health and privacy..." (Tools is reachable from the main-window sidebar). "Hide from the taskbar" persists the setting and an open Settings window adopts it. |

Everything else in the new headless modules is library-complete and unit-tested but **not
yet exposed in the Windows UI or composed into the controller**: saved locations/travel
mode, mosques/iqamah profiles, journal, Ramadan mode, theme gallery and scaling
presets, reminder matrix UI and multiple reminders per prayer, toast snooze, diagnostics
ZIP/destination picker, taskbar health center/multi-monitor, and
installer/SBOM/signing. See `docs/FEATURE_TRACEABILITY.md` for the item-by-item matrix.

## 9. Testing and quality gates

`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features -- -D
warnings` and `cargo test --workspace` pass; see `docs/TEST_BASELINE.md` for counts. Windows UI,
audio audibility, installer and taskbar behaviour still require manual verification (checklist
in `docs/ACCEPTANCE_MATRIX.md`, plus section 34 of `docs/IMPLEMENTATION_SPEC.md`).
