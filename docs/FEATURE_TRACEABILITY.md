# Feature Traceability

Maps every requested feature (from the user's ideas list) to its implementation and tests.
Status legend:

- **Wired** — implemented in a headless module *and* reachable from the Windows app.
- **Headless** — implemented and unit-tested in `prayer-engine` / `app-core` / `settings`,
  but not yet wired into a Windows screen or the controller.
- **Pending** — not implemented.
- **Manual** — implemented (where stated) but requires human verification on Windows.

Test counts are from the last `cargo test --workspace` run (373 tests, see
`docs/TEST_BASELINE.md`).

## 1. Prayer-time accuracy and trust

| Feature | Status | Implementation | Evidence |
|---|---|---|---|
| Calculation-method comparison | **Wired** (Tools -> Verification) | `prayer_engine::advanced::all_method_specs`, `app_core::comparison::{compare_methods, compare_method_definitions, MethodComparison, detect_discrepancies, DiscrepancyPolicy}`; Tools view `ui_windows::screens::tools` | `comparison::tests::*` (5), `playground::tests::comparison_json_and_csv_roundtrip`, `text_table_lists_all_methods`, `screens::tools` helper tests |
| "Why this time?" receipt | **Wired** | `app_core::trust::{ScheduleReceipt, from_display_schedule, schedule_fingerprint, calc_request_from_settings}`; UI modal `ui_windows::screens::schedule::paint_receipt_modal` + `shared::receipt_lines`; controller populates `Snapshot.receipt` | `trust::tests::*` (5), `screens::schedule::tests::receipt_lines_list_prayer_summaries_and_technical_details` |
| Online/offline discrepancy detector | Headless | `app_core::comparison::{detect_discrepancies, DiscrepancyReport, DiscrepancyLevel}` | `comparison::tests::schedule_comparison_separates_minor_major_and_missing`, `provider_model_source_label_is_used` |
| Long-term offline calendar | Headless | `app_core::storage::{OfflineCalendarCache, cache_key, CalendarDay}` (`generate`, `serve`, `month_dates`, `year_dates`) | `storage::tests::generated_month_is_complete_and_served_as_cached`, `cache_roundtrips_through_disk_and_rejects_other_keys` |
| Schedule freshness indicators | **Wired (dialog)** | `app_core::trust::Freshness`; `ScheduleReceipt::from_display_schedule`; shown in the receipt dialog and existing `Source_*`/`SourceFromCache` footer labels | `trust::tests::freshness_labels_are_distinct`, `display_schedule_receipt_reflects_source_freshness_and_additions`; schedule footer tests |
| Mosque timetable import | Headless | `app_core::imports::{parse_import, build_imported_schedules, ImportFormat, ImportPreview}`; `trust::ScheduleReceipt::from_import` | `imports::tests::*` (9), `trust::tests::import_receipt_displays_not_applicable_for_calculation_fields` |
| Seasonal adjustment schedules | Headless | `app_core::seasonal::{SeasonalRule, SeasonalRuleSet, schedule_for_date, plan_range}` | `seasonal::tests::*` (8) |
| High-latitude assistant | Headless (engine + trace) | `prayer_engine::advanced::{HighLatitudeTrace, BoundaryDecision, CalcWarning}`; `seasonal::has_high_latitude_warning` | `prayer_engine` 7 lib tests + `trust::tests::local_receipt_has_full_provenance_and_summary`; high-latitude fixture tests |
| Clock and timezone doctor | **Wired** (Tools -> Health check) | `app_core::doctor::{assess_clock_drift, next_dst_transition, local_time_status, diagnose, DoctorReport}`; Tools view `ui_windows::screens::tools` | `doctor::tests::*` (7), `screens::tools` helper tests |
| Calculation verification playground | **Wired** (Tools -> Verification) | `app_core::playground::{comparison_to_json, comparison_to_csv, cache_to_csv, events_to_ics, comparison_to_text}`; Tools view + CSV/JSON export to the data folder | `playground::tests::*` (5), `screens::tools` helper tests |

## 2. Notifications, reminders, and audio

| Feature | Status | Implementation | Evidence |
|---|---|---|---|
| Per-prayer notification matrix | Headless | `app_core::reminders::{PrayerAlertConfig, ReminderMatrix}` | `reminders::tests::matrix_validation_rejects_duplicates_limits_and_sunrise`, `settings_translate_into_the_matrix` |
| Multiple reminders per prayer | Headless | `ReminderMatrix` (before/at/after lists) + `plan_alerts` | `reminders::tests::planning_is_deterministic_sorted_and_skips_missing_prayers` |
| Per-prayer sounds | Headless (policy) | `app_core::reminders::{PrayerAlertConfig}` (sound choice per prayer, silent option); `prayer_engine::SoundChoice`; `audio-windows` single-player backend | `reminders` tests; existing `audio` tests (17) |
| Sleep and resume protection | Headless + existing scheduler | `reminders::process_due` (`SkippedTooLate`, at most one fire per pass, 90 s grace); existing `app_core::scheduler` recalc on resume | `overdue_alerts_are_skipped_not_replayed_after_sleep_or_restart`, `no_storm_when_several_alerts_are_within_grace_in_one_pass` |
| Actionable notifications (Snooze/Dismiss/Open/Stop) | Partial | Toast buttons Open / Stop sound / Dismiss (`ui_windows::screens::toast::toast_action`); Snooze pending (D-39) | `toast::tests::toast_buttons_map_to_their_actions_and_elsewhere_dismisses` |
| Notification reliability watchdog | **Wired** (Tools -> Health check) | `app_core::watchdog::{evaluate, WatchdogInputs, WatchdogReport, RepairAction, WatchdogCheckId}`; Windows probes `shell_windows::notifications::{toast_permission, user_notification_state, identity_ready}` and `startup::is_enabled`; repair buttons dispatch `UiAction::Repair` in the controller | `watchdog` 10 tests, `screens::tools::every_watchdog_check_and_repair_has_a_distinct_localization_key` |

## 3. Main-window visual design and UX

| Feature | Status | Implementation | Evidence |
|---|---|---|---|
| Week and month views | **Wired** | Month and week views in the main window's Calendar page with week-start preference, Hijri date, prayer times and retry for failed days; week schedules calculate synchronously (off-thread loading pending) | `month_grid_starts_on_monday_and_pads_to_whole_weeks`, `week_start_aligns_to_the_preference`, `civil_week_crosses_month_and_year_boundaries` |
| Polished UI states (loading, offline, empty cache, invalid location, notification-disabled, calculation-failure) | Pending | Only existing loading/error/offline strings + new `ErrStrictOffline` | `screens::schedule` footer tests |
| Modern Windows design system (spacing/typography/colors/radii tokens) | Partial | Existing `ui_windows::theme`/`ui` tokens (6 themes × 8 accents, rounded corners); no shadows/Mica/Acrylic tokens | existing UI tests |
| Responsive layouts (compact/comfortable/wide, reduced motion) | Pending | Fixed-size windows; no responsive layout system | — |

## 4. Taskbar widget, popup, and tray

| Feature | Status | Implementation | Evidence |
|---|---|---|---|
| Widget display templates | **Wired** | `AppSettings.TaskbarTemplate` (schema 5) -> `taskbar::widget_texts` | `screens::taskbar::tests::widget_texts_follow_the_selected_template` |
| Adaptive widget sizing | Partial (existing) | Existing `taskbar-host` gap measurement and tray fallback; no Arabic/large-font adaptive template logic | `taskbar-host` 25 tests |
| Taskbar appearance controls | **Wired** | Settings -> Appearance -> Taskbar widget (template, click action) | `settings_service` 29 tests, ui-windows tests |
| Configurable click actions | **Wired** | `AppSettings.TaskbarClickAction` -> `taskbar::widget_click_action` | `widget_click_action_maps_every_configured_action` |
| Multi-monitor support | Pending | Not added | — |
| Taskbar health center | Partial | Clock/timezone health is in Tools -> Health check; taskbar attach/layout status UI not added | `taskbar-host` tests, `TASKBAR_COMPATIBILITY.md` |
| Full tray-mode parity | Partial (existing) | Tray mode fallback exists when hosting fails or Windows build is unsupported | `taskbar-host` tests, D-09 |

## 5. Personalization, accessibility, and localization

| Feature | Status | Implementation | Evidence |
|---|---|---|---|
| Theme and layout gallery | Partial | Six existing themes × eight accents; preset gallery not added | existing UI tests |
| Modular dashboard | Pending | Not added | — |
| Arabic typography options | Partial | Arabic shaping and RTL via DirectWrite + mirrored rectangles; no font selection | existing UI tests, D-25 |
| Date and numeral preferences | **Wired** | `NumeralStyle` (schema 5) applied at display time in `Snapshot::prayer_time` / `compact_countdown` | `format::tests::digits_are_rewritten_only_for_eastern_arabic_style`, `widget_texts_follow_the_selected_template` |
| Scaling and contrast (200–400%, high contrast, color-blind safe) | Partial | Light Daylight theme and six accent-aware palettes; the dedicated high-contrast switch was removed (system high-contrast mode still applies); 200-400% scaling and color-blind palettes remain manual/pending | `theme::tests::light_theme_keeps_every_accent_readable_on_white` |
| Guided experience presets (Simple/Standard/Advanced) | Pending | Not added | — |

## 6. Locations, calendars, and travel

| Feature | Status | Implementation | Evidence |
|---|---|---|---|
| Saved locations | Headless | `app_core::personal::{SavedLocation, apply_to}` | `personal::tests::saved_locations_validate_and_apply_without_touching_other_settings`, `location_collection_enforces_caps_and_references` |
| Private Travel Mode | Headless | `app_core::personal::{TravelWindow, travel windows half-open/non-overlapping}` | `personal::tests::travel_windows_are_half_open_non_overlapping_and_dst_safe`, `ambiguous_travel_local_time_uses_earlier_instant` |
| Location privacy controls | Partial | `<redacted>` handling in `DiagnosticReport`; `AuditLog` strips queries; coordinates hidden in `technical_details(false)`; full UI export controls pending | `privacy::tests::typed_diagnostics_never_serialize_sensitive_values`, `trust::tests::display_schedule_receipt_reflects_source_freshness_and_additions` |
| Mosque and iqamah profiles | Headless | `app_core::personal::Mosque`, `imports::build_imported_schedules`, `ScheduleReceipt::from_import` | `personal::tests::mosques_sort_by_distance_and_events_by_time`, import tests |
| Multi-location comparison | Headless (engine) | `comparison::compare_methods` is location-parameterised; no dedicated multi-location view | `comparison` tests |
| Full calendar navigation | **Wired** | Main window -> Calendar page (Tools tabs): month navigation, today, day selection, Hijri/Ramadan labels | `screens::tools` helper tests |
| Ramadan Mode | Partial | `app_core::hijri` + `personal::{ramadan_range_containing, next_ramadan, ramadan_day_plan, RamadanDayPlan}`; Tools -> Calendar marks Ramadan days and shows the Ramadan day number | `hijri::tests::*` (6), `personal::tests::ramadan_helpers_match_tabular_hijri_ranges` |
| Jumu`ah and custom events | Headless | `app_core::personal::{CustomEvent, Mosque}`; Jumu`ah not labeled in UI | `personal` tests |
| Private prayer journal | Headless | `app_core::personal::{PrayerJournal, PrayerStatus}` (Sunrise excluded, qada balance) | `journal_tracks_qada_balance_and_rejects_sunrise_and_overflow` |
| Educational explanations | Headless | `app_core::personal::{EducationTopic, education_topic}` | `education_topics_are_complete_and_addressable` |

## 7. Reliability, performance, privacy, and distribution

| Feature | Status | Implementation | Evidence |
|---|---|---|---|
| Instant cached startup | Partial (existing controller) | Existing `today.json` startup flow unchanged; cache module ready but not composed | existing scheduler/daily tests |
| Durable, idempotent scheduler | Headless (new) + existing scheduler | `app_core::reminders::{alert_id, process_due, AlertLedger}`; existing `scheduler`/`planner` remain active | `reminders::tests::due_alert_fires_once_and_is_never_repeated`, `ledger_is_bounded_pruned_and_recoverable` |
| Immediate replanning | Partial | Existing controller replan on settings/schedule/clock changes; new modules not yet subscribed | existing controller/DailyPrayerService tests |
| Efficient rendering | Partial (existing) | 1 s countdown tick and hidden-window pause exist from baseline; no new optimization work measured | — |
| Network and battery efficiency | Partial | `AuditedGateway` supports timeout/backoff primitives and allowlist; provider agent creation per call unchanged | `privacy` tests, provider tests |
| Crash-safe settings | Wired + tested | `settings` schema 6 migration; `app_core::storage::{write_atomic, load_json_with_recovery}`; personal data backup recovery | `storage::tests::*` (7), `settings_service` 30 tests, `personal_data_roundtrips_validates_and_recovers_backup` |
| Privacy dashboard | **Wired** (Tools -> Privacy) | `app_core::privacy::{runtime_policy, runtime_audit_recent, runtime_audit, privacy_summary, clear_files, clear_runtime_audit}`; Tools view | `runtime_policy_blocks_in_strict_offline_and_audits_attempts`, `privacy_summary_and_clearing_data_files`, `audit_log_is_bounded`, `screens::tools` helper tests |
| Strict Offline Mode | **Wired** | `AppSettings.StrictOfflineMode` (introduced in schema 4), Settings checkbox, controller applies at startup/save, `check_outbound` gates both network entry points | `privacy` tests, `aladhan::strict_offline_blocks_before_network`, `location::search_in_strict_offline_mode_is_blocked_before_network`, settings migration test |
| Supply-chain security (signed releases, SBOM, reproducible builds) | Pending | No SBOM/signing tooling added in this environment | — |
| Redacted diagnostics bundle | **Wired** (Tools -> Privacy) | `app_core::privacy::DiagnosticReport` + `screens::tools::diagnostics_report`; preview modal, redacted JSON saved to the data folder. ZIP packing and a destination picker are pending | `diagnostics_redact_location_and_never_contain_sentinels`, `typed_diagnostics_never_serialize_sensitive_values` |
| Installer and portable experience | Pending/manual | Existing Inno Setup script and packaging assets untouched; no portable-data changes in this pass | `docs/ACCEPTANCE_MATRIX.md` |

## Legend summary

- **Wired:** Strict Offline Mode; "Why this time?" receipt; the unified main window (dashboard,
  Calendar with the Tools tabs, Settings, About); numeral style, high-contrast palette and taskbar
  widget template/click action; toast Open/Stop/Dismiss buttons.
- **Headless-complete:** engine, comparison, discrepancy, offline cache, imports, seasonal rules,
  reminder matrix/planner/ledger, privacy gateway/audit/redaction, doctor, playground, saved
  locations/travel/mosques/events/journal/Ramadan/education.
- **Pending / manual:** saved-locations/travel/journal/Ramadan screens, reminder-matrix UI and
  multiple reminders, toast snooze, week view, theme gallery and scaling presets, taskbar health
  center and multi-monitor, diagnostics ZIP/destination picker, installer/SBOM/signing, and the
  manual Windows verification matrix.
