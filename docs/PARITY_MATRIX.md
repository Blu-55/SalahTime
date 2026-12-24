# Parity Matrix

Columns: **Behaviour** (original evidence) → **Rust destination** → **Verification** → **Status**.

Status: `verified` = automated Rust test passes and covers the row; `implemented` = ported and
builds, checked by build/run smoke or code review but not fully automated; `deviation` = intentional
difference (see `OPEN_DECISIONS.md`); `pending` = still open.

## 2.1.2 Rust rebuild reconciliation

Every row below is ported. The headless layers are covered by automated tests; the Windows
layer (`shell-windows`, `audio-windows`, `taskbar-host`, `ui-windows`, `prayer-app`) was verified
by a full runtime smoke test on Windows 11 in both Arabic (RTL) and English, including the tray
and widget menus, the Win11 and Islamic widget styles and popups, Schedule, all Settings pages
(save/cancel/validation/persistence), the Location dialog (search, selection, OK), Onboarding
(finish setup), the notification toast, the About window with the Credits dialog, `--minimized`,
the startup registry entry and second-instance activation.

Intentional differences are recorded in `OPEN_DECISIONS.md` (D-01…D-29), notably: strict Rust
taskbar host (D-10), custom Direct2D view layer (D-20), UI Automation-assisted taskbar slot
measurement (D-23), frame-based click/input lifecycle (D-24), physical `HAlign` semantics (D-25),
scrollable combo dropdowns in Onboarding (D-26), the Credits dialog as an in-window modal
(D-27) and taskbar widget lifecycle tracking (D-29).

## Core calculation, time, formatting

| # | Behaviour (evidence) | Rust destination | Verification | Status |
|---|---|---|---|---|
| C1 | Offline calculator matches AlAdhan reference times within 3 min for London winter/summer/DST, New York DST start/end, Karachi Hanafi, Cairo Egyptian, Paris OneSeventh/AngleBased/MiddleOfNight, Stockholm AngleBased (`OfflineCalculationTests`) | `prayer-engine/src/calculator.rs` | `crates/prayer-engine/tests/offline_calculation.rs` + `tests/golden/prayer_cases.json` | verified |
| C2 | UmmAlQura/Gulf/Qatar Isha = Maghrib + 90 min; Hanafi Asr later than Standard; Tromsø June without rule returns `None`; invalid coordinates return `None` (`OfflineCalculationTests`) | same | same | verified |
| C3 | London 2026-12-19 offline Fajr 05:58, Isha 17:50; seconds ≥ 30 round to next minute | same | `offline_calculation.rs` | verified |
| C4 | Timezone accepts IANA and Windows ids (`European/London` alias, `GMT Standard Time`), rejects `Not/AZone`, empty/whitespace | `prayer-engine/src/tz.rs` | `offline_calculation.rs`, `tests/golden/timezones.json` | verified |
| C5 | `FormatTime`: 24 h `HH:mm`; 12 h `h:mm AM/PM` (`ص`/`م` for Arabic); System follows culture short-time pattern (`H` → 24 h) | `prayer-engine/src/format.rs` | `crates/prayer-engine/tests/time_formatter.rs` | verified |
| C6 | `FormatCountdown` `H:MM` ceil minutes, `0:00` ≤ 0; `FormatCountdownCompact` `Xh Ym`/`45m`/`2h`/`0m`, Arabic logical order `10س 14د` without bidi isolates; `FormatCountdownSeconds` floor seconds `HH:MM:SS` Western digits | same | `time_formatter.rs` | verified |

## Settings

| # | Behaviour (evidence) | Rust destination | Verification | Status |
|---|---|---|---|---|
| S1 | Defaults: schema 2, language, MWL, Standard, None, BuiltInChime, Countdown, LeftEdge, reminder 0, theme `DarkGreenGold`, accent `Emerald`, rounded corners, `StartWithWindows=true`, `StartMinimized=true`, `IsConfigured=false` (`SettingsServiceTests`) | `settings/src/lib.rs` | `crates/settings/tests/settings_service.rs` | verified |
| S2 | Save/load round-trips every field, string enums, indented JSON with `SchemaVersion` property, comments and trailing commas accepted, property names case-insensitive | `settings/src/service.rs` | `settings_service.rs` + `tests/golden/settings/*.json` | verified |
| S3 | Atomic save (`settings.json.tmp` → overwrite), only `settings.json` left behind | same | same | verified |
| S4 | Corrupt JSON / `null` → renamed `settings.json.corrupt-yyyyMMdd-HHmmss`, defaults returned, `LastLoadCorrupted=true`, audio folder untouched | same | same | verified |
| S5 | Missing file → defaults, language `ar` only when UI culture is Arabic, never flagged corrupt | same | same | verified |
| S6 | Migrate: schema < 1 → 1; schema < 2 maps `BeforeTrayIcons` → `LeftEdge`, → 2 | same | same | verified |
| S7 | Normalize: clamps adjustments ±30, invalid coords → both null, NaN/Inf volume → 0.8 then clamp 0..1 rounded 2 decimals, reminder ∈ {0,5,10,15}, unknown enums → defaults, `BuiltInAdhan` → `BuiltInChime`, Custom without file → BuiltInChime, custom file reduced to basename, invalid theme/accent repaired, legacy strip coords cleared, strip placement forced `LeftEdge` | same | same | verified (`Normalize_CurrentTaskbarPlacementIsPreserved` in the old suite contradicts the produced source, which forces `LeftEdge`; source behaviour wins — see D-07) |
| S8 | `ScheduleIdentityEquals` ignores adjustments/reminder/volume/language; compares timezone (case-insensitive), coords within 0.0005, method, school, high-latitude rule | same | same | verified |

## Daily schedule, providers, location

| # | Behaviour (evidence) | Rust destination | Verification | Status |
|---|---|---|---|---|
| D1 | Source priority: valid same-day cache → online → offline; cache invalidated by date (configured timezone, not UTC), timezone, coords (0.0005), method/school/rule, schema, origin, missing/invalid `HH:mm`; adjustments do not invalidate (`DailyPrayerServiceTests`) | `app-core/src/daily.rs` | `crates/app-core/tests/daily_prayer_service.rs` | verified |
| D2 | Online success writes `today.json` atomically with `RetrievedUtc` and `Origin=OnlineProvider`; online failure logs `Online provider not available ({key}). Trying offline calculation.` and uses offline with `Origin=OfflineCalculation`; both fail → `ErrCalculationFailed` (or offline error key); force refresh that fails keeps valid cache | same | same | verified |
| D3 | Corrupt cache renamed `today.json.corrupt-…`; error keys `ErrInvalidTimezone`, `ErrMissingCoordinates`; tomorrow always offline, in-memory, adjusted, never cached; Isha ≤ Maghrib moved to next day; cache JSON uses PascalCase field names (`DailyPrayerServiceTests`) | same | same | verified |
| D4 | AlAdhan URL `https://api.aladhan.com/v1/timings/{dd-MM-yyyy}?latitude=…&longitude=…&method=…&school=…&latitudeAdjustmentMethod=…`; 10 s timeout → `ErrApiTimeout`; non-2xx / bad JSON / code ≠ 200 / wrong date / wrong timezone / invalid time / out-of-order times → `ErrApiInvalidResponse`; network → `ErrNoInternet`; high-latitude rule allows Isha before Maghrib; ` (GMT)` suffix stripped; caller cancellation propagated (`ApiProviderTests`) | `app-core/src/aladhan.rs` | `crates/app-core/tests/aladhan.rs` | verified (pure parser + URL) / implemented (live HTTP through ureq; fake transport in tests) |
| D5 | Open-Meteo URL `https://geocoding-api.open-meteo.com/v1/search?name=…&count=20&language={en|ar}&format=json`; items need name, numeric lat/lon, non-empty timezone; coords rounded 5; country preference filter keeps all when none match; top 10; empty city → empty success without HTTP; errors → `ErrNoInternet`/`ErrApiInvalidResponse`/`ErrApiTimeout`; manual validation replaces `,` with `.`, ranges, timezone check, specific `ErrInvalidTimezone` (`LocationServiceTests`) | `app-core/src/location.rs` | `crates/app-core/tests/location.rs` | verified (pure parsing/validation + URL) / implemented (live HTTP) |
| D6 | Display name `Name, Region, Country` skipping empties; confirmation `DisplayName — Timezone` | `app-core/src/location.rs` | `location.rs` | verified |

## Planner and scheduler

| # | Behaviour (evidence) | Rust destination | Verification | Status |
|---|---|---|---|---|
| P1 | Next event = earliest strictly-future prayer or reminder among Fajr/Dhuhr/Asr/Maghrib/Isha today and tomorrow Fajr; Sunrise never scheduled; reminder only when minutes > 0 and due > now; equal time keeps prayer (`PrayerPlannerTests`) | `app-core/src/planner.rs` | `crates/app-core/tests/planner.rs` | verified |
| P2 | `FindNextPrayer` returns first strictly-future obligatory prayer today then tomorrow Fajr; late-night Isha stored next calendar day stays scheduled | same | same | verified |
| P3 | Scheduler arms single event timer + midnight timer at next local 00:01; fires only `due ≤ now ≤ due + 90 s`; dedup key `Prayer|yyyy-MM-dd HH:mm|prayer|reminder`; after fire recomputes from `now + 500 ms`; late > 90 s skipped; recalculate on resume/time change skips past events; day rollover raises event and rearms; dispose cancels timers and ignores late callbacks (`PrayerSchedulerTests`) | `app-core/src/scheduler.rs` | `crates/app-core/tests/scheduler.rs` | verified (logic, fake timers) / implemented (real OS timers in shell) |

## Audio

| # | Behaviour (evidence) | Rust destination | Verification | Status |
|---|---|---|---|---|
| A1 | Supported extensions `.wav`, `.mp3` (case-insensitive); custom path resolves only if file exists and extension supported; `ResolveBuiltInPath` ends in `chime.wav` (`AudioServiceTests`) | `app-core/src/audio.rs` | `crates/app-core/tests/audio.rs` | verified |
| A2 | Import copies into audio dir as `{safeStem≤40}-{8 hex}{ext}`, `safeStem` keeps letters/digits/`-`/`_` else `_`, empty → `sound`; deletes older supported files; missing/unsupported → `InvalidAudioFile`; source deletion does not break copied sound | same | same | verified |
| A3 | Play plan: reminder → chime; Custom missing/unsupported → chime + `CustomSoundNotFound`; Custom playback failure → chime + `CustomSoundNotFound`; built-in failure → `SoundPlaybackFailed`; single player stops previous sound | `app-core/src/audio.rs` (`plan_play`, `PlaybackOutcome`) + `audio-windows` (rodio sink replacement on one worker thread) | `audio.rs` | verified (policy) / implemented (device playback) |
| A4 | `PlayAsync` missing/empty path returns false without throwing | policy + `audio-windows` | `audio.rs` | verified |

## Localization

| # | Behaviour (evidence) | Rust destination | Verification | Status |
|---|---|---|---|---|
| L1 | English and Arabic catalogs have identical key sets, > 100 keys, no empty values | `resources/locales/{en,ar}.ftl` + `localization` | `crates/localization/tests/catalog.rs` | verified |
| L2 | Arabic values are Arabic for user-facing sample; all `Prayer_*`, `Method_*`, `HighLat_*` and error keys exist | same | same | verified |
| L3 | Argument formatting: `NotificationBody` + `Dhuhr` / `الظهر` produce `It is time for Dhuhr prayer.` / `حان وقت صلاة الظهر.`; numbers stay Western digits | same | same | verified |
| L4 | Language change applies live to tray menu, tooltip, widget, popup and open windows; Arabic layout flows right-to-left | `apps/prayer-app`, `ui-windows`, `shell-windows` | manual smoke checklist (`ACCEPTANCE_MATRIX.md`) | implemented |

## App shell, tray, startup

| # | Behaviour (evidence) | Rust destination | Verification | Status |
|---|---|---|---|---|
| W1 | Single instance via mutex `Local\SalahTray.SingleInstance`; second launch signals event `Local\SalahTray.SecondLaunch`, exits; first instance opens onboarding (if not configured) or Settings | `shell-windows/src/single_instance.rs`, `apps/prayer-app/src/app.rs` | smoke test (`ACCEPTANCE_MATRIX.md`) | implemented |
| W2 | Hidden message window; tray icon `Shell_NotifyIconW` v4, tooltip `SalahTime` default, `TrayTooltipNext` (`Next: {prayer} at {time}`) or `NoSchedule`, truncated to 60 chars | `shell-windows/src/tray.rs`, `apps/prayer-app` | unit test for tooltip truncation (`apps/prayer-app` tests) | implemented |
| W3 | Left click tray → Settings; right-click menu: `TrayShowSchedule`, `TrayRefresh`, `TrayTestSound`, separator, `TraySettings`, `TrayAbout`, `TrayExit`; RTL when Arabic; Segoe UI 9 | `shell-windows/src/tray.rs`, `apps/prayer-app` | manual smoke | implemented |
| W4 | Startup: HKCU `Software\Microsoft\Windows\CurrentVersion\Run` value `SalahTray` = `"<exe>" --minimized`; updated at launch when enabled; failure key `StartupEntryFailed` | `shell-windows/src/startup.rs` | unit test `build_command`; manual registry check | implemented |
| W5 | Onboarding shown when `!IsConfigured || !HasValidCoordinates`; closing without finishing exits; failed initial refresh retries after 1, 5, 15 min | `apps/prayer-app/src/app.rs` | manual smoke | implemented |
| W6 | Launch arguments: `--minimized` starts hidden; normal launch opens the Schedule window, except when `StartMinimized` is enabled in Settings (`startMinimizedArg || Settings.StartMinimized`), which keeps the app in the tray | `apps/prayer-app/src/main.rs`, `controller.rs` | manual smoke | implemented |
| W7 | Settings Save: apply theme/accent/corners, live language refresh, `ShowInTaskbar`, widget on/off, schedule identity change → force refresh, otherwise `SetSchedules`; inline `SettingsSaved`; window stays open | `apps/prayer-app`, `ui-windows` | manual smoke | implemented |
| W8 | Minute timer updates tray tooltip, widget and Schedule window; countdown display ticks every second | `apps/prayer-app` | manual smoke | implemented |
| W9 | Power resume → `Recalculate` + refresh; clock change → `Recalculate` + UI update; midnight → refresh; exit stops audio, disposes tray/widget/windows, releases mutex | `apps/prayer-app` | manual smoke | implemented |
| W10 | Logs at `%LocalAppData%\SalahTime\logs\salah.log`, 256 KB rotation to `.old`, never logs secrets | `shell-windows/src/log.rs` | unit test rotation | implemented |

## Screens

| # | Screen (evidence) | Rust destination | Verification | Status |
|---|---|---|---|---|
| U1 | Schedule (Prayer Times) 780×500 fixed, left next-prayer hero + right daily list, Sunrise sub-line, source + updated status, Settings/Close buttons, countdown tick, next-prayer highlight | `ui-windows/src/screens/schedule.rs` | manual smoke + layout unit tests | implemented |
| U2 | Settings 940×680 (min 780×520), 216 px sidebar with General / Prayer Times / Notifications / Appearance / About; Save + Cancel; stays open after Save; localized live | `ui-windows/src/screens/settings.rs` | manual smoke | implemented |
| U3 | Onboarding 700×820 (min 620×560): language, location (search + manual), calculation, preferences, sample schedule, Finish setup | `ui-windows/src/screens/onboarding.rs` | manual smoke | implemented |
| U4 | Notification toast 360 px wide, topmost, non-activating, gold border, prayer icon, click to dismiss, auto-hide 25 s, bottom-right placement | `ui-windows/src/screens/notification.rs` | manual smoke | implemented |
| U5 | About window 640 px wide auto height (Esc closes); About page in Settings; star artwork, version 2.1.2, GitHub + Credits buttons (Credits dialog) | `ui-windows/src/screens/about.rs` | manual smoke | implemented |
| U6 | Location dialog 600 px wide auto height (modal, OK/Cancel, error text) and embedded Location panel | `ui-windows/src/screens/location.rs` | manual smoke | implemented |
| U7 | Appearance live updates, themes/accent palettes, rounded vs square corners, DWM dark title bar | `ui-windows/src/theme.rs`, `window.rs` | manual smoke + palette unit tests | implemented |
| U8 | RTL: Arabic flow direction, mirrored layouts, Arabic designators and logical-order compact countdown | `ui-windows/src/widgets`, `screens` | manual smoke (Arabic) | implemented |

## Taskbar widget

| # | Behaviour (evidence) | Rust destination | Verification | Status |
|---|---|---|---|---|
| T1 | 196×48 widget placed in free taskbar slot, left-edge docking, Windows 11 build ≥ 26100 only; older Windows works tray-only | `taskbar-host/src/*`, `ui-windows/src/widget.rs` | unit tests (geometry, measurement selection), manual smoke on Win11 | implemented |
| T2 | Islamic pill: one line `[icon] Dhuhr | 1h 23m`, gold border, emerald hover wash, chevron flips while popup open; popup row of six prayers incl. Sunrise, next highlighted green with gold border, dimmed icons for others, Escape closes | `ui-windows/src/widget.rs`, `ui-windows/src/popup.rs` | manual smoke | implemented |
| T3 | Windows 11 style: flat transparent button, `[icon] Fajr | 10h 29m` (or time with display=PrayerTime), rounded 4 px hover, pressed dim; popup glass-like rounded tinted panel, header with outline sun/moon + `NEXT PRAYER` + name + large countdown + `remaining`, six tiles with coloured icons; follows system light/dark + accent live | same | manual smoke | implemented |
| T4 | Click widget → toggle popup above widget; right-click → compact themed menu (`StripMenuToday`, `TrayRefresh`, `TraySettings`, `StripMenuHide`); tooltip not shown over widget; `StripMenuHide` persists `ShowTaskbarStrip=false` like the original `HideTaskbarStrip` | `ui-windows/src/widget.rs`, `apps/prayer-app` | manual smoke | implemented |
| T5 | Settings change of style does not recreate the taskbar host; hiding closes/discards the widget window so re-enabling creates a clean one; Explorer restart triggers recreate; failure → tray-only degraded mode + log + one-time notice | `taskbar-host`, `apps/prayer-app` | unit tests (state machine), manual smoke | implemented |
| T6 | Lifecycle robustness: a failed attach keeps the (hidden) widget and retries once per second (six attempts); `TaskbarCreated`, `WM_SETTINGCHANGE` and `WM_DISPLAYCHANGE` re-discover the taskbar, re-attach and re-add the tray icon; the widget re-asserts its topmost z-order each second (skipped while the popup is open or a fullscreen window is foreground) and re-measures the free slot once a minute to follow taskbar layout changes | `taskbar-host`, `shell-windows/src/system.rs`, `apps/prayer-app` | manual smoke (simulated `TaskbarCreated`) | implemented |

## Packaging and validation

| # | Behaviour | Rust destination | Verification | Status |
|---|---|---|---|---|
| K1 | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace`, `cargo build --release --locked` | workspace | `scripts/verify.ps1` | fmt/clippy/test/release verified (332 workspace tests; see `TEST_BASELINE.md`) |
| K2 | No .NET runtime dependency in shipped output; pinned toolchain (`rust-toolchain.toml`) and `Cargo.lock` | repo root | inspection | implemented |
| K3 | Per-user Inno Setup installer, same AppId, `%LocalAppData%\Programs\SalahTime`, Start menu/optional desktop shortcut, uninstall keeps user data | `installer/SalahTime.iss` | compile with ISCC if available | implemented |
| K4 | Licenses/notices for bundled crates, fonts not bundled, chime CC0; Deskband11Lib notice retained as historical credit, no DLL shipped | `THIRD_PARTY_NOTICES.txt`, `docs/*` | inspection | implemented |
