# Source Inventory — SalahTime (C#/WPF 2.1.2) → Rust

This inventory maps every source area of the original `src/SalahTime` project and its tests to a
Rust destination inside `rust-app/`. Nothing in the original tree is modified; the .NET project is
kept only as a development oracle for golden fixtures.

Status legend: **ported** (behaviour reimplemented in Rust), **replaced** (OS/library facility
replaced by a native Rust/Windows equivalent with the same observable behaviour), **dropped**
(intentionally not carried over, see `OPEN_DECISIONS.md`), **dev-only** (not part of the shipped
application).

## Application shell and lifecycle

| Original source | Responsibility | Original deps | Rust destination | Status | Risk |
|---|---|---|---|---|---|
| `App.xaml` | Design system: brushes, styles, control templates, fonts, corner radii, theme swapping via `ThemeCatalog` | WPF | `crates/ui-windows/src/theme.rs` (palette structs, six themes incl. light Daylight, eight accents, rounded/square switch) + Direct2D painters | replaced | Medium — visuals are custom-drawn, pixel values re-derived from XAML |
| `App.xaml.cs` | Startup, single-instance mutex + event, tray creation, onboarding gate, settings save pipeline, live language/theme refresh, scheduler wiring, minute timer, retry backoff 1/5/15 min, taskbar widget recreation, shutdown | WPF, WinForms `NotifyIcon`, `Microsoft.Win32` | `apps/prayer-app/src/main.rs` + `app.rs` (controller) | replaced | High — largest behavioural surface; see `PARITY_MATRIX.md` |
| `app.manifest` | `asInvoker`, PerMonitorV2 DPI awareness, supported OS | — | `apps/prayer-app/app.manifest` embedded with `embed-resource`/`winresource` | replaced | Low |
| `SalahTime.csproj` | Build metadata: `SalahTime.exe`, version 2.1.2, satellite languages en/ar, content `Assets/Audio/*.wav` → `Audio/` | MSBuild | `Cargo.toml` workspace + `apps/prayer-app/build.rs`, `assets/Audio/chime.wav` copied next to exe as `Audio/chime.wav` | replaced | Low |
| `Localization/Loc.cs` | Runtime string lookup, `LanguageChanged` event, culture switching, RTL flow direction | .NET resources | `crates/localization` (Fluent bundles for `en`/`ar`, `Localizer` with change notification) | replaced | Low |
| `Resources/Strings.resx`, `Strings.ar.resx` | 209 UI strings each | .resx | `resources/locales/en.ftl`, `ar.ftl` generated verbatim (keys preserved; `{0}` → `{ $arg1 }`); 209 keys in both | ported | Low |

## Models

| Original source | Responsibility | Rust destination | Status |
|---|---|---|---|
| `Models/Enums.cs` | `PrayerName`, `CalculationMethod` (19), `AsrSchool`, `HighLatitudeRule`, `TimeFormatPreference`, `NextPrayerDisplay`, `SoundChoice` (incl. legacy `BuiltInAdhan`), `TaskbarWidgetStyle`, `TaskbarStripPlacement` (legacy values kept), `ScheduleOrigin` | `crates/prayer-engine/src/types.rs` | ported |
| `Models/AppSettings.cs` | `PrayerAdjustments`, `AppSettings` defaults, `HasValidCoordinates`, `Clone` | `crates/settings/src/lib.rs` | ported |
| `Models/MethodCatalog.cs` | 19 methods → `(AlAdhanId, FajrAngle, IshaAngle, IshaIntervalMinutes)` | `crates/prayer-engine/src/method.rs` | ported |
| `Models/ThemeCatalog.cs` | Theme names `DarkGreenGold`, `MidnightBlueGold` (extended with `DarkAmber`, `DarkPlum`, `DarkSlate`, `Daylight`); accents `Emerald`, `Blue`, `Gold`, `Teal` (extended with `Cyan`, `Violet`, `Rose`, `Amber`); normalisation | `crates/settings/src/theme.rs` | ported |
| `Models/DailySchedule.cs` | Today's local wall-clock times, `Origin`, `FromCache`, `RetrievedUtc`, result type | `crates/prayer-engine/src/schedule.rs` | ported |
| `Models/DailyTimesCache.cs` | `today.json` schema v1 (`Date`, coordinates, config, six `HH:mm` strings, `Origin`, `RetrievedUtc`) | `crates/settings/src/cache.rs` | ported |
| `Models/ProviderModels.cs` | Error keys, `ProviderTimings`, `ProviderResult`, provider interface | `crates/prayer-engine/src/types.rs`, `crates/app-core/src/provider.rs` | ported |
| `Models/LocationSelection.cs` | Resolved/manual location record | `crates/prayer-engine/src/types.rs` | ported |

## Services

| Original source | Responsibility | Rust destination | Status | Risk |
|---|---|---|---|---|
| `Services/PrayerCalculator.cs` | Astronomical calculation (sun declination, equation of time, Asr shadow factor, high-latitude rules, DST-aware local conversion, second-based rounding) | `crates/prayer-engine/src/calculator.rs` | ported | Low — formula preserved step-for-step |
| `Services/TimeZoneHelper.cs` | Resolve IANA or Windows zone ids; reject unknown/empty | `crates/prayer-engine/src/tz.rs` (chrono-tz + `windows-timezones` CLDR mapping) | replaced | Medium — depends on CLDR mapping table |
| `Services/OfflinePrayerTimeProvider.cs` | Offline provider returning `ProviderTimings` | `crates/prayer-engine/src/calculator.rs` (`calculate_timings`) | ported | Low |
| `Services/ApiPrayerTimeProvider.cs` | AlAdhan URL construction, 10 s timeout, strict response validation, error key mapping | `crates/app-core/src/aladhan.rs` (ureq HTTP + pure `parse` function) | replaced | Medium — TLS via rustls (ureq) instead of WinHTTP/SChannel |
| `Services/LocationService.cs` | Open-Meteo city search, country preference filter, top 10, manual coordinate validation | `crates/app-core/src/location.rs` | replaced | Medium |
| `Services/DailyPrayerService.cs` | `today.json` cache validity, priority cache → online → offline, forced refresh keeps valid cache, tomorrow in-memory, adjustments, Isha wrap | `crates/app-core/src/daily.rs` | ported | Medium — file I/O injected so tests run without real paths |
| `Services/PrayerPlanner.cs` | Next event (prayer/reminder), strictly future, Sunrise never scheduled, tomorrow Fajr only, next prayer for display | `crates/app-core/src/planner.rs` | ported | Low |
| `Services/PrayerScheduler.cs` | Single event timer + midnight (00:01) timer, 90 s fire grace, dedup key, skip missed events, recalc on resume/clock change | `crates/app-core/src/scheduler.rs` (policy + generic driver trait) + `crates/shell-windows/src/timer.rs` (real timer) | replaced | High — threading and wall-clock jumps |
| `Services/SettingsService.cs` | JSON (comments, trailing commas, case-insensitive, string enums), Migrate v1→v2, Normalize, atomic save, corrupt backup, `ScheduleIdentityEquals` | `crates/settings/src/service.rs` | ported | Medium — serde leniency for enums/numbers |
| `Services/TimeFormatter.cs` | 12/24/System time, countdown `H:MM`, compact `Xh Ym`, `HH:MM:SS`; Western digits only | `crates/prayer-engine/src/format.rs` | ported | Low |
| `Services/AudioService.cs` | Single-player policy, custom audio import/naming/cleanup, fallback to chime, warning keys | policy: `crates/app-core/src/audio.rs`; playback: `crates/audio-windows` (rodio) | replaced | Medium — MediaPlayer vs rodio decoding support |
| `Services/StartupService.cs` | HKCU `Run` value `SalahTray` = `"exe" --minimized` | `crates/shell-windows/src/startup.rs` | replaced | Low |
| `Services/TrayService.cs` | Tray icon, 60-char tooltip truncation, context menu labels, RTL | `crates/shell-windows/src/tray.rs` + `apps/prayer-app` | replaced | Medium — raw `Shell_NotifyIconW` vs WinForms wrapper |
| `Services/AppPaths.cs` | `%LocalAppData%\SalahTray\{settings.json, today.json, audio, logs\salah.log}`; built-in audio at `<exe>\Audio\chime.wav` | `crates/shell-windows/src/paths.rs` | replaced | Low — the app now uses `SalahTime` and migrates the legacy folder once |
| `Services/AppInfo.cs` | Version `2.1.2`, `GitHubUrl` `https://github.com/`, compact countdown helper | `crates/app-core/src/info.rs` | ported | Low |
| `Services/Log.cs` | `%LocalAppData%\SalahTime\logs\salah.log`, rotates at 256 KB to `salah.log.old` | `crates/shell-windows/src/log.rs` | replaced | Low |

## Views (WPF → Direct2D/DirectWrite retained view layer in `crates/ui-windows`)

| Original source | Rust destination | Status |
|---|---|---|
| `Views/ScheduleWindow.xaml(.cs)` | `ui-windows/src/screens/schedule.rs` | replaced |
| `Views/SettingsWindow.xaml(.cs)` | `ui-windows/src/screens/settings.rs` | replaced |
| `Views/OnboardingWindow.xaml(.cs)` | `ui-windows/src/screens/onboarding.rs` | replaced |
| `Views/NotificationWindow.xaml(.cs)` | `ui-windows/src/screens/notification.rs` (custom-drawn topmost toast, 25 s auto-hide) | replaced |
| `Views/AboutWindow.xaml(.cs)`, `AboutContent.xaml(.cs)` | `ui-windows/src/screens/about.rs` | replaced |
| `Views/LocationWindow.xaml(.cs)`, `LocationPanel.xaml(.cs)` | `ui-windows/src/screens/location.rs` | replaced |
| `Views/TaskbarStripWindow.xaml(.cs)` | `ui-windows/src/widget.rs` (Islamic pill + Windows 11 flat style, 196×48, hover/press animation, popup) + `crates/taskbar-host` (discovery, measurement, attach, layout, detach, clip, recreate) | replaced |
| `Views/IslamicArt.cs`, `PrayerIcons.cs`, `Win11Icons.cs` | `ui-windows/src/art.rs` (code-drawn eight-point star, tessellation, diamond divider; per-prayer sun/moon icons; coloured Windows 11 icons) | replaced |
| `Views/Theme.cs` | `ui-windows/src/window.rs` (DWM dark title bar attribute 20/19, DPI, system theme + accent change watcher) | replaced |
| `Views/Win11Style.cs` | `ui-windows/src/theme.rs` (system light/dark + accent palette) | replaced |
| `Views/UiHelpers.cs` | `ui-windows/src/widgets/mod.rs` (combo, toggle, radio, slider, text field selection, RTL helpers) | replaced |
| `App.xaml` styles | `ui-windows/src/theme.rs` + `ui-windows/src/widgets` | replaced |

## Taskbar hosting

| Original dependency | Rust destination | Status |
|---|---|---|
| `Deskband11Lib.Wpf 1.6.2` / `Deskband11Lib.Core` (NuGet, MIT) | `crates/taskbar-host` — strict Rust mode: `Discover → Measure → Attach → UpdateLayout → Detach → Recreate → ShutDown` against `Shell_TrayWnd` / `Shell_SecondaryTrayWnd` with UIA measurement, borderless non-activating window, `SetWindowPos`, clipping, DPI/monitor/Explorer-restart handling, degraded tray-only fallback | replaced (independent Rust reimplementation; the NuGet package is **not** bundled or referenced) |

## Tests (development oracle only — never shipped)

| Original test | Rust mirror |
|---|---|
| `OfflineCalculationTests.cs` | `crates/prayer-engine/tests/offline_calculation.rs` + `tests/golden/*.json` |
| `TimeFormatterTests.cs` | `crates/prayer-engine/tests/time_formatter.rs` |
| `SettingsServiceTests.cs` | `crates/settings/tests/settings_service.rs` |
| `LocalizationTests.cs` | `crates/localization/tests/catalog.rs` |
| `DailyPrayerServiceTests.cs` | `crates/app-core/tests/daily_prayer_service.rs` |
| `PrayerPlannerTests.cs` | `crates/app-core/tests/planner.rs` |
| `PrayerSchedulerTests.cs` | `crates/app-core/tests/scheduler.rs` |
| `ApiProviderTests.cs` | `crates/app-core/tests/aladhan.rs` |
| `LocationServiceTests.cs` | `crates/app-core/tests/location.rs` |
| `AudioServiceTests.cs` | `crates/app-core/tests/audio.rs` |

## Assets, docs, installer

| Original | Rust destination | Status |
|---|---|---|
| `Assets/Audio/chime.wav` (211 724 bytes, CC0, synthesized C6–E6–G6) | `assets/Audio/chime.wav` (copied byte-for-byte, shipped next to the exe) | ported |
| App icon (drawn in code in the original: emerald disc `#09231F`, gold eight-point star `#EAB84A`) | `assets/salah-time.ico` (generated asset) + runtime-drawn tray HICON | replaced |
| `docs/AUDIO_LICENSES.md`, `docs/THIRD_PARTY_NOTICES.md` | `docs/AUDIO_LICENSES.md`, `docs/THIRD_PARTY_NOTICES.md`, `THIRD_PARTY_NOTICES.txt` (shipped) | ported/updated |
| `installer/SalahTime.iss` | `installer/SalahTime.iss` (per-user, `%LocalAppData%\Programs\SalahTime`, same AppId, keeps user data on uninstall) | ported |
| `scripts/publish.ps1`, `scripts/generate-audio.ps1`, `build.bat` | `scripts/build-release.ps1`, `build.bat` | replaced |
| `docs/MANUAL_TEST_CHECKLIST.md` | `docs/ACCEPTANCE_MATRIX.md` | replaced |

## Unclassified source areas

None. Every `.cs`, `.xaml`, `.resx`, `.csproj`, manifest, asset, doc, installer and test file has a
row above or is covered by the "Application shell" rows.
