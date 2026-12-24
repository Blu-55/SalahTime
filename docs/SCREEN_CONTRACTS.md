# Screen Contracts (Rust / Direct2D renderings)

All screens are custom-drawn with Direct2D + DirectWrite inside plain Win32 HWNDs (no XAML, no
WebView). Font family is **Segoe UI** for every window (Arabic shaping included); base font size
13 px. Dialog windows are hidden from the taskbar unless `ShowInTaskbar` is enabled in Settings.
All colours come from the active theme/accent (six themes: `DarkGreenGold` default,
`MidnightBlueGold`, `DarkAmber`, `DarkPlum`, `DarkSlate` and the light `Daylight`; eight accents)
and corner radius is 12 px with `RoundedCorners=true`, 0 otherwise.
All highlight colours (stars, borders, headings, selected items, pattern) follow the chosen
accent. Every window paints the faint eight-point tessellation pattern across its background;
cards sit on top of it, and turning off `ShowCards` hides the card boxes so the pattern shows
through.

## Shared palette (from `App.xaml`)

The table below documents the two original dark themes ported from `App.xaml`; `DarkAmber`,
`DarkPlum`, `DarkSlate` and the light `Daylight` theme follow the same token structure (see
`crates/ui-windows/src/theme.rs` for their exact values).

| Token | DarkGreenGold | MidnightBlueGold |
|---|---|---|
| Window background | `#071315` | `#070D1B` |
| Sidebar / panel | `#0B1B1C` / `#10201F` | `#0B1528` / `#101C33` |
| Card | `#0E1D1D` | `#0E1930` |
| Field / input | `#0A1718` | `#0A1426` |
| Border | `#1D3A38` | `#1D3050` |
| Text primary / secondary / muted | `#ECF5F1` / `#A8C2BC` / `#6F8B86` | `#EAF0FA` / `#A9B8D2` / `#7083A3` |
| Gold (highlights, next-prayer border, star) | `#EAB84A` | `#EAB84A` |
| Accent | `#10B981` (Emerald, default) | accent catalogue below |
| Danger | `#EF5350` | `#EF5350` |

Accent choices: Emerald `#10B981` (default), Blue `#3B82F6`, Gold `#EAB84A`, Teal `#14B8A6`,
Cyan `#06B6D4`, Violet `#8B5CF6`, Rose `#F43F5E`, Amber `#F59E0B`. The accent
tints the selected sidebar item, primary buttons, highlight fills (about 18–22 % alpha) and focus
rings. On the light `Daylight` theme highlights are automatically darkened from the same hue
until they reach 4.5:1 contrast on white, white text is used on accent fills, and selected rows
use a pastel accent tint. Window title bars use DWM immersive dark mode (attribute 20, fallback
19) on dark themes and the normal light title bar on `Daylight`.

RTL (Arabic): each screen mirrors explicitly (`if rtl` rectangle placement, reversed rows and
button order, mirrored icons/chevrons) instead of relying on layout-engine mirroring. `HAlign`
is a physical edge (`Start` = left, `End` = right) regardless of the paragraph direction, and
text is drawn with an RTL reading direction so Arabic shapes correctly (D-25). The compact
countdown keeps logical order (`10س 14د`).

## 1. Schedule window — “Today's prayer times”

- **Size**: 1056 × 704, fixed (non-resizable, shrunk to the work area on small screens), centred on the primary monitor's work area:
  the unified main window with the navigation sidebar (Prayer Times, Calendar/Tools, Settings,
  About). Title from `AppTitle`. Opened by normal launch, tray left-click menu `TrayShowSchedule`, tray double
  click, second launch when already configured.
- **Outer margin** 16 px. Two columns: left hero card 270 px, gap 14 px, right daily list `*`.
- **Left hero** (`Sidebar` brush background, 1 px border, card radius):
  - subtle eight-point tessellation pattern at 10 % opacity (`IslamicArt.CreatePatternBrush`).
  - `NextPrayerHeader` (letter-spaced uppercase, muted, 11 px), then a 150 px eight-point star
    drawn in gold outline with the next prayer's icon (sun/moon) in the centre.
  - next prayer name (localized `Prayer_*`, 26 px semibold, light), countdown in gold 22 px
    (`FormatCountdownCompact`, e.g. `1h 23m remaining` — `Remaining` suffix in muted 13 px).
  - `SunriseLine` (`Sunrise {time}`, muted 12.5 px), diamond divider, status block:
    `StatusNextPrayer` (`Next prayer: {prayer} at {time}`), `SourceLabel` + `SourceFromCache`
    (`{source} (from daily cache)` when applicable), `UpdatedAt` (`Last updated: {time}` or
    `Never`), and error/loading text (`LoadingSchedule`, `NoSchedule`, localized `Err*` key).
  - bottom buttons: `SettingsButton` (accent filled) and `Close` (ghost).
- **Right column**: card with title `ScheduleTitle` and 6 rows in order Fajr, Sunrise, Dhuhr, Asr,
  Maghrib, Isha. Each row: prayer icon (drawn in code), localized name, formatted time
  (`FormatTime`). Sunrise row is condensed/muted (not a prayer). The next obligatory prayer row
  has an emerald-tinted fill and 1 px gold border; other rows use neutral panel fill.
- **Footer**: buttons `WhyThisTime` ("Why this time?"), `RefreshPrayerTimes`, `SettingsButton`,
  `Close`. `WhyThisTime` opens an in-window modal (`ReceiptTitle`) listing per-prayer receipt
  summaries followed by technical provenance rows (method, Asr school, high-latitude rule,
  adjustments, source, freshness, engine version, timezone offset; coordinates shown as
  "Hidden by privacy setting"). Dismissed by click, `Esc` or `Enter`. Without a receipt the
  modal shows `ReceiptNoData`.
- **Ticking**: every second recompute next prayer and countdown; when the next prayer changes the
  star icon, highlight and status update. Clicking a row does nothing. `Esc` closes. `F5` invokes
  refresh.
- **Behaviour**: closing hides to tray (never exits). Shows `Loading…` while the first request is
  in flight. On failure shows the localized error key and keeps the last successful schedule if one
  exists.

## 2. Settings window — “Settings”

- **Size**: 940 × 680; minimum 780 × 520; centred on screen; resizable within limits. Closing returns
  to the tray. Opened by tray left click, tray menu `TraySettings`, second launch.
- **Sidebar 216 px** (left; right in RTL): top brand block (small gold star + `AppTitle`), menu
  items with icons: `NavGeneral`, `NavPrayerTimes`, `NavNotifications`, `NavAppearance`,
  Selected item: accent-tinted rounded fill + accent bar. Bottom action area inside
  the content or sidebar footer: status text (`SettingsSaved` in accent, or error; clears itself
  after 4 seconds), `Save`
  (accent primary), `Cancel`. `Enter` while not editing triggers Save; `Esc` cancels.
- **Content area** (padding 26 px, scrollable vertically with mouse wheel/scrollbar):
  - **General** (`NavGeneral`): cards for `SectionGeneral` (checkboxes `StartWithWindows`,
    `StartMinimized`, `ShowInTaskbar`, `StrictOfflineMode` with hint `StrictOfflineHint`), `TimeFormatLabel` combo (`TimeFormat_System`,
    `TimeFormat_TwelveHour`, `TimeFormat_TwentyFourHour`), `NextPrayerDisplayLabel` combo
    (`Display_Countdown`, `Display_PrayerTime`), `SectionTaskbar` (checkbox `ShowTaskbarStrip`,
    `WidgetPlacementNote`, `TaskbarStyleLabel` combo `TaskbarStyle_Islamic`/`TaskbarStyle_Windows11`,
    `TaskbarStyleHint`, `TaskbarStripHint`, `TaskbarWidgetUnavailable` warning when host not
    supported).
  - **Prayer Times** (`NavPrayerTimes`): `SectionLocationCard` (summary lines `LocationSummary`,
    `LocationCoordinates`, `LocationTimezone`, button `EditLocation` opening the modal Location
    dialog); `SectionCalculationCard` (combos `MethodLabel` ×19 methods, `AsrSchoolLabel`
    (`AsrStandard`, `AsrHanafi`), `HighLatitudeLabel` (`HighLat_None`, `HighLat_MiddleOfNight`,
    `HighLat_OneSeventh`, `HighLat_AngleBased`)); `SectionAdjustmentsCard` (five numeric fields
    Fajr/Dhuhr/Asr/Maghrib/Isha, hint `AdjustmentsHint`; each prayer is a stepper row with its
    value and `-1`/`+1` buttons, clamped to −30..30 so nothing can be typed out of range);
    `SectionDataCard`
    (button `RefreshPrayerTimes`, attribution `ProviderAttribution`, offline status note).
  - **Notifications** (`NavNotifications`): `SectionAlertsCard` (master checkbox
    `NotificationsEnabled` with hint `NotificationsHint`; per-stage checkboxes
    `PreNotificationEnabled` / `AfterNotificationEnabled`, each stage delivered as a native
    Windows notification when both the master switch and the stage checkbox are on;
    `PrayerAlertsLabel` with one compact checkbox per prayer (Fajr..Isha) replacing the old
    single prayer-time switch; `ReminderLabel` combo `Reminder_2/5/10/15/30` minutes before,
    `AfterLabel` combo `After_5/10/15/20/30` minutes after; button `TestNotification`);
    `SectionSoundCard` (checkbox `SoundEnabled`,
    `SoundLabel` radio `Sound_BuiltInChime` / `Sound_Custom`, `CustomSoundFile` or `NoCustomSound`,
    `PrayerSoundsLabel` with one compact checkbox per prayer, checkboxes `PrePrayerSound` /
    `AfterPrayerSound` (sound at the pre/after reminders, timed by the Alerts card),
    `TestSound` / `Stop` buttons, `VolumeLabel` slider 0–100 % step 5 with percentage readout in
    Western digits, `AudioLicenses` as a `!` hint icon). Below both cards, full width:
    `ImportedSounds`, a fixed-height card with its own scrollbar (the page itself never
    scrolls), `Browse` in its header and one row per imported sound, newest first, each with a
    selection circle, `SoundOpenFolder` and `SoundDelete` buttons (opening reveals the file in
    Explorer, deleting moves it to the Recycle Bin and falls back to the built-in chime when it
    was the active sound); `NoImportedSounds` when empty. Importing copies the chosen file into
    the app audio folder, so the original can be moved or deleted without breaking alerts.
  - **Appearance** (`NavAppearance`): `SectionThemeCard`: `ThemeLabel` combo (all six
    `Theme_*` names), `AccentLabel` (eight swatch buttons with `Accent_*` names, laid out in two
    rows of four), checkbox `RoundedCorners`, checkbox `ShowCards` (hide card boxes so the
    background pattern shows through) with `ShowCardsHint`, numerals and week-start combos,
    hint `AppearanceHint`;
    `SectionPreviewCard`: miniature preview of the Schedule hero and widget in the chosen
    colours.
  The Settings page has no About tab: the About section of the main window covers it.
- **Save semantics**: adjustments are already clamped by the steppers; import
  custom sound if a new file was chosen (invalid → `InvalidAudioFile`); persist atomically; apply
  theme/language/widget settings live; show `SettingsSaved`; remain open. Cancel discards drafts
  (including a pending location selection change) and closes.
- **Location dialog** (`LocationWindowTitle`): 600 px wide, auto height, modal over Settings.
  Contains the Location panel: `CitySearchHint`; `CountryLabel` + `CountryBox`, `CityLabel` +
  `CityBox`, `FindCity` (shows `SearchingCity` while busy; error `LocationSearchEmpty`,
  `LocationNotFound`, `LocationSearchFailed`); results list (display name + ` — timezone`) with
  selection → `SelectedLocation`; expander/checkbox `AdvancedLocation` revealing `LatitudeLabel`,
  `LongitudeLabel`, `TimezoneLabel` fields (defaults from the saved location); validation on OK via
  `TryValidateManual` (`ManualLocationInvalid` / `ErrInvalidTimezone`); buttons `Ok` / `Cancel`.

## 3. Onboarding window — “Welcome to SalahTime”

- **Size**: 960 × 700; min 760 × 540; centred; scrollable. Shown once until finished.
- Header: accent vertical bar, `OnboardingTitle` (28 px, gold) + `OnboardingIntro` (muted).
- Two side-by-side columns like the main window (`split_columns`, mirrored in RTL), each a card
  stack, filling the reading order:
  1. `LanguageLabel` radio/segmented choice English / العربية (applies immediately, RTL mirrors
     the window).
  2. `LocationSection`: the Location panel (same contract as the Location dialog; its
     `CitySearchHint` is a `?` hint icon).
  3. `CalculationSection`: `MethodLabel`, `AsrSchoolLabel`, `HighLatitudeLabel` selectors
     (the same scrollable dropdowns as Settings; see D-26 in `OPEN_DECISIONS.md`).
  4. `PreferencesSection`: `StartWithWindows`, `NotificationsEnabled`, `SoundLabel`
     (`SoundEnabled`, `Sound_BuiltInChime`/`Sound_Custom` with `Browse` and `CustomSoundFile`),
     note `SoundOnboardingNote` as a `?` hint icon.
  5. `SampleSchedule`: live preview of the six prayer times for today calculated from the
     onboarding draft (selected location, method, school and high-latitude rule;
     `SampleScheduleHint` when no valid location); clicking refresh recalculates.
  Columns 1-3 sit in the first column, 4-5 in the second; the page scrolls when a column is
  taller than the viewport.
- Visible draggable scrollbar for the scrolling page, matching Settings.
- Hints: short explanations are hidden behind small `?` icons (hover or click shows the text in
  a tooltip drawn above the page, never clipped by cards).
- Footer: error/status text, `FinishSetup` (accent primary). Finish validates location
  (`LocationRequired`) and timezone, saves settings with `IsConfigured=true`, applies startup
  registration (failure → `StartupEntryFailed` warning but still finishes), closes and opens the
  Schedule window (or stays hidden if `--minimized`? original shows Schedule after onboarding).
  Closing without finishing exits the application.

## 4. Notification toast — prayer due / reminder / sound warning

- **Size**: content auto, card width 360 px + 12 px shadow margin, placed at the bottom-right of
  the primary work area, 12 px above the taskbar edge (the window position is not mirrored in
  RTL; only the content is).
- **Window**: borderless layered/topmost, `WS_EX_NOACTIVATE` + `WS_EX_TOOLWINDOW`, transparent
  background, 22 px blurred shadow (drawn as soft rounded rectangles), card background, 1 px gold
  border, corner radius. Clicking empty space dismisses; the action row offers Open, Stop sound and Dismiss; auto-hide
  after 25 s; the window is 152 px tall (400 px wide).
- **Content**: left 5 px accent strip; 56 px star-badge with the prayer icon (sun/moon) or a small
  gold star for generic warnings; title 15 px semibold (`ReminderTitle` or prayer name/`AppTitle`),
  body 13 px wrapped (`NotificationBody` / `ReminderBody` / `CustomSoundNotFound` /
  `SoundPlaybackFailed`), close glyph top-right (mirrored in RTL). Shows without stealing focus;
  re-showing replaces content and restarts the 25 s timer.

## 5. About window & About page

- Stand-alone window 640 px wide, auto height, centred; border 1 px gold, margin 10 px, sidebar
  brush background, card radius. `Esc` closes.
- Content: 150 px gold eight-point star artwork on the left, 10 % pattern behind; right column:
  `AboutAppName` (28 px gold), `VersionLabel` (`Version 2.2.0`, muted), diamond divider,
  `AboutDescription`, `MadeForCommunity`, `ConfirmWithAuthority`; buttons `GitHub` (opens
  `https://github.com/` via ShellExecute) and `Credits` (opens a modal dialog with `CreditsTitle`
  and the multi-line `CreditsBody`).

## 6. Taskbar widget — 196 × 48 (hosted by `taskbar-host`)

- **Islamic design** (default): transparent 196×48 root, inner pill inset horizontally with 7 px
  top/bottom padding, dark panel fill, 1 px gold border at 55 % → 100 % opacity on hover, emerald
  hover wash, radius 14 px (0 if square corners), 150 ms ease. Content one line centred:
  `[prayer icon 16 px] Dhuhr | 1h 23m` (with `Display_PrayerTime`: `Dhuhr | 17:04`); chevron on the
  trailing edge flips 180° while the popup is open. Compact countdown via `FormatCountdownCompact`
  or time via `FormatTime`. Pressing dims fill slightly.
- **Popup (Islamic)**: anchored above the widget (below if no room), width ≈ 372 px: header
  `NextPrayerHeader` + next prayer name + gold countdown; row of six tiles (Fajr, Sunrise, Dhuhr,
  Asr, Maghrib, Isha) with icon, name, time; next prayer tile emerald highlight + gold border +
  gold top indicator; other icons dimmed; closes on Escape, focus loss, click outside, or second
  click on the widget.
- **Windows 11 style**: flat transparent button; content `[coloured icon 16 px] Fajr | 10h 29m` (or
  `Fajr | 17:04`), 4 px rounded hover fill (`SubtleFillColorSecondary` equivalent, ~6 % text
  colour), pressed ~10 %; no border. Colours update live from Windows light/dark mode
  (`AppsUseLightTheme`/`SystemUsesLightTheme`) and accent colour.
  Popup: rounded 8 px tinted gradient panel (opaque “glass”, light: ~`#F3F3F3`, dark: ~`#2B2B2B`
  blended with accent), header with outline sun/moon icon, `NextPrayerHeader`, prayer name,
  large countdown + `Remaining`; divider; 2×3 grid of six tiles with coloured icons (Fajr amber
  sunrise, Sunrise orange, Dhuhr yellow sun, Asr orange sun, Maghrib deep-orange sunset, Isha
  indigo moon), name and time; next prayer tile accent fill (~12 %) + accent border; hover lighten.
- **Context menu** (right click): `StripMenuToday`, `TrayRefresh`, `TraySettings`, separator,
  `StripMenuHide`. Themed compact template: no icon gutter, dark surface, gold hover highlights
  4 px radius, RTL when Arabic, Segoe UI 9.
- **Docking**: always left edge on the left-aligned primary taskbar, or next to the Start/left
  group when taskbar icons are centred (`WidgetPlacementNote`). Never covers pinned apps or tray
  icons; host measures free slots every layout pass. Windows 10 or build < 26100 → widget not
  offered (`TaskbarWidgetUnavailable` note), tray tooltip remains.

## 7. Native dialogs and menus

- Tray context menu, widget context menu and Credits dialog use custom-drawn Win32 menus/toasts for
  consistent theming (native `TrackPopupMenuEx` is used only for the file-open picker via
  `GetOpenFileNameW` with filter `AudioFileFilter`).
- All message boxes and errors are shown inline in the relevant window (no blocking MessageBox).
- Keyboard: Tab/Shift+Tab cycles controls, Space toggles, Enter activates default button, Escape
  closes popups/dialogs/windows, arrow keys move selection in combos/lists, F5 refreshes.

## 8. Tools window - 900 x 640 (resizable, minimum 760 x 520)

The Calendar page has a third mode next to Month and Week, **Diary** (`CalendarDiaryView`):
the private prayer diary. Header `DiaryTitle` + selected civil date, `DiarySubtitle`, one
checkbox per obligatory prayer (with the calculated time), `DiaryRecorded` count, then
`DiaryRecentDays` with a `DiaryFullYear` / `DiaryFewerWeeks` toggle and a GitHub-style activity
grid (one square per civil day; neutral = nothing recorded, sage = some prayers, stronger green
= all five; future days faded and disabled; selected day outlined in the accent). An info line
names the hovered/selected day's recorded prayers, the streak counters (`DiaryCurrentStreak`,
`DiaryBestStreak`, hideable via `DiaryHideStreaks`) sit above one gentle message
(`DiaryAllFive` / `DiaryShowedUp` / `DiaryNewBegin`). Past days stay editable, future days never
are, and a blank day is never labelled "missed". Everything is stored locally in
`diary.json` (atomic write + `.bak` recovery) and is excluded from logs, diagnostics and
ordinary exports; it never changes prayer calculations or notification settings.

- Opened from tray `TrayTools`. Title `ToolsTitle`; four tab buttons (`ToolsTabCalendar`,
  `ToolsTabDoctor`, `ToolsTabPlayground`, `ToolsTabPrivacy`) above a card.
- **Calendar**: `CalendarMonthView` / `CalendarWeekView` toggle, title plus `<` / `CalendarToday`
  / `>` buttons. Month mode: Monday-first grid with
  today outlined in gold, the selected day accent-filled and a gold dot on Ramadan days; below
  it the selected date, the tabular Hijri date (explicitly labelled an estimate), the Ramadan
  day when applicable and the day's prayer times in two columns. Days are calculated on demand
  with `seasonal::schedule_for_date`; an impossible calculation shows `CalendarCannotCalculate`
  plus its reason, never invented times. Week mode: seven civil-date rows (honouring the
  `WeekStart_*` preference) with a prayer-name header, five obligatory times plus Sunrise,
  a textual `CalendarToday` badge on today, selected-day accent fill, click-to-select and a
  `Retry` button when any day failed to calculate.
- **Health check**: `DoctorHint`, overall severity, one row per check (severity label and
  message) and a `DoctorRecalculate` button.
- **Verification**: scrollable method comparison (`comparison_to_text`, wheel scroll);
  `PlaygroundSaveCsv` / `PlaygroundSaveJson` write `playground-report.csv` / `.json` into the
  data folder and show the resulting path.
- **Privacy**: network policy (strict-offline line or the allowed hosts), local data stores with
  present/not-created state, recent outbound attempts, and `PrivacyClearAudit` /
  `PrivacyClearCaches` (caches and alert ledger only, with a scope hint) and
  `PrivacyExportDiagnostics`, which opens a preview modal (`DiagnosticsPreviewTitle`) with the
  redacted report and Save/Cancel; saving writes `diagnostics-<timestamp>.json` to the data
  folder. Sensitive location values appear only as `<redacted>`.
- `Esc` closes the window; Arabic mirrors tab order, grid columns and buttons.
