Below is a ready-to-save specification and agent runbook. Put the main document at `docs/IMPLEMENTATION_SPEC.md` and the agent instructions at `AGENTS.md` or `docs/AGENT_RUNBOOK.md`.

I could not obtain a reliable repository file tree through the repository fetch/search, so the paths below are a **proposed structure**, not a claim about the current code. The agent must inspect the repository before moving or replacing anything.

---

# SalahTime implementation specification

## 1. Purpose

SalahTime is an offline-capable Windows prayer-time application focused on:

1. Explainable and verifiable prayer-time calculations.
2. Reliable notifications across sleep, restart, timezone changes, and schedule updates.
3. Explicit schedule provenance: local calculation, online provider, cache, or mosque import.
4. Privacy-preserving location handling.
5. Accessible, responsive Windows UI with tray and taskbar fallback behavior.
6. Crash-safe persistence and predictable upgrades.

This is a multi-phase project. **Do not implement the entire specification in one branch or prompt.**

---

## 2. Non-negotiable product invariants

The agent must preserve these rules throughout implementation:

1. **Never silently substitute one schedule source for another.**
   - A provider failure must not silently become a local calculation.
   - A discrepancy must not silently overwrite either source.
   - Any configured fallback must be visibly labeled.

2. **Adhan and iqamah are different concepts.**
   - Calculated times are normally adhan times.
   - Mosque imports may contain adhan, iqamah, or both.
   - Never infer iqamah by applying a hidden offset.

3. **Store instants in UTC, but calculate by location civil date.**
   - A schedule request is for a location, timezone, and local civil date.
   - Resolve that date using the location’s IANA timezone.
   - Store resulting prayer instants as UTC plus the resolved local timestamp.
   - Never add a fixed UTC offset to an entire month; DST can change within it.

4. **Every displayed schedule must have a receipt.**
   - Imported schedules display “Mosque timetable” rather than pretending a calculation method was used.
   - Missing values must be explained, not filled with invented times.

5. **The app must remain useful offline.**
   - Local calculation cannot depend on a provider.
   - No feature may require an account.
   - Strict Offline Mode must block every outbound request, including time checks and geocoding.

6. **No notification storms.**
   - Old reminders are skipped after sleep or restart.
   - Replanning must not cause an already-delivered occurrence to fire again.

7. **Windows shell integration must be isolated.**
   - Taskbar attachment failure must not crash or block the main application.
   - Unsupported configurations fall back to tray mode.
   - Never automatically restart Explorer.

8. **Privacy is structural, not just a logging convention.**
   - Network access goes through one audited gateway.
   - Diagnostics use typed redaction, not only regular expressions.
   - Journal content and precise coordinates are excluded from diagnostics by default.

9. **No unverified claims of correctness.**
   - Calculation fixtures need provenance and independent review.
   - Provider agreement alone does not prove correctness.
   - The agent must not mark Windows manual tests as passed unless they were actually run.

---

# Part A — Agent execution rules

## 3. Phase 0: repository reconnaissance

Before production changes, the agent must run or inspect:

```bash
git status --short
git branch --show-current
cargo metadata --no-deps --format-version 1
cargo test --workspace
```

It must locate:

- Existing binaries, libraries, and workspace members.
- UI framework and application entry point.
- Current prayer calculation implementation and its source.
- Current location and timezone representation.
- Settings persistence and migrations.
- Existing providers and networking.
- Notification scheduling and Windows integration.
- Current tests, fixtures, CI, installer, and release workflow.
- Existing user data formats that require backward compatibility.

Produce:

```text
docs/
  CURRENT_ARCHITECTURE.md
  FEATURE_TRACEABILITY.md
  TEST_BASELINE.md
  adr/
    0001-calculation-engine.md
    0002-time-and-timezones.md
    0003-storage.md
    0004-ui-framework.md
    0005-windows-notification-identity.md
    0006-taskbar-integration.md
```

Rules:

- Do not overwrite uncommitted user work.
- Do not run destructive Git commands.
- Do not rewrite the UI framework as a side effect of a feature.
- Do not replace working persistence without a migration and rollback plan.
- Document pre-existing test failures rather than hiding them.
- If an ADR requires a product decision, stop and ask instead of guessing.

## 4. Pull-request workflow

Each task must:

1. Name the phase and task ID, such as `P1B — calculation engine`.
2. State its scope and explicit non-goals.
3. Add or update tests before claiming completion.
4. Keep calculations independent of UI and networking.
5. Update `FEATURE_TRACEABILITY.md`.
6. Run the relevant quality gates.
7. Report:
   - Files changed.
   - Behavior implemented.
   - Tests run and their results.
   - Manual tests still required.
   - Known limitations.
   - Exact next task.

Avoid large PRs containing unrelated persistence, UI, and Windows shell changes.

## 5. Definition of done

A feature is done only when:

- Happy path and failure path are implemented.
- Loading, empty, offline, stale, and error states are handled where applicable.
- User-visible errors explain recovery actions.
- Data survives application restart.
- Relevant cache invalidation and scheduler replanning are implemented.
- Privacy and offline behavior are tested.
- No `todo!()`, `unimplemented!()`, fake provider, placeholder test, or hard-coded demonstration result remains.
- Formatting, linting, and automated tests pass.
- Documentation and traceability matrix are updated.
- Manual-only tests are clearly labeled **Not run**, not assumed successful.

---

# Part B — Architecture

## 6. Logical module structure

Adapt this to the existing repository. A single crate with these modules is preferable to premature workspace splitting.

```text
src/
  main.rs
  app.rs

  domain/
    mod.rs
    location.rs
    prayer.rs
    schedule.rs
    source.rs
    adjustment.rs
    reminder.rs
    event.rs
    settings.rs
    warning.rs

  calculation/
    mod.rs
    engine.rs
    methods.rs
    solar.rs
    asr.rs
    high_latitude.rs
    rounding.rs
    compare.rs
    fingerprint.rs

  schedules/
    mod.rs
    service.rs
    selection.rs
    freshness.rs
    coverage.rs

  imports/
    mod.rs
    model.rs
    csv.rs
    json.rs
    ics.rs
    paste.rs
    preview.rs

  scheduling/
    mod.rs
    planner.rs
    repository.rs
    dispatcher.rs
    resume_policy.rs
    sound.rs

  persistence/
    mod.rs
    database.rs
    migrations.rs
    schedule_cache.rs
    settings_store.rs
    recovery.rs

  providers/
    mod.rs
    gateway.rs
    normalized.rs
    provider_name.rs

  platform/
    mod.rs
    windows/
      mod.rs
      notifications.rs
      power.rs
      timezone.rs
      audio.rs
      startup.rs
      taskbar.rs
      tray.rs
      display.rs

  ui/
    mod.rs
    state.rs
    view_model.rs
    tokens.rs
    pages/
      today.rs
      calendar.rs
      comparison.rs
      receipt.rs
      imports.rs
      settings.rs
      locations.rs
      playground.rs
      diagnostics.rs
      privacy.rs

tests/
  calculation_golden.rs
  calculation_properties.rs
  timezone_transitions.rs
  schedule_sources.rs
  imports.rs
  scheduler_restart.rs
  scheduler_resume.rs
  privacy_redaction.rs
  settings_recovery.rs

fixtures/
  calculation/
  imports/
  provider_responses/
```

### Dependency direction

```text
UI ───────────────┐
Windows platform ─┼──> application services ───> domain
Providers ────────┤             │
Persistence ──────┘             └──> calculation engine
```

The calculation engine must not import:

- UI types.
- Windows APIs.
- HTTP clients.
- SQLite.
- System clock singletons.

Use injected clocks and traits for external effects.

## 7. Suggested dependency categories

Use maintained versions selected during Phase 0 and pin them through the lockfile:

- Serialization: `serde`, `serde_json`.
- Time: `chrono`, `chrono-tz`; consider ICU4X for localization where appropriate.
- IDs: `uuid`.
- Errors: `thiserror` in libraries, `anyhow` at application boundaries.
- Database: `rusqlite` with bundled SQLite, unless the repository already uses another store.
- Async/runtime: existing runtime, otherwise `tokio`.
- HTTP: `reqwest` with rustls, behind a provider gateway.
- CSV: `csv`.
- Logging: `tracing` with redacting adapters.
- Windows: `windows` or existing Win32 bindings, restricted to platform modules.
- Property testing: `proptest`.

Do not add an ICS parser, UI framework, or astronomical library without recording the choice and evaluating maintenance, license, accuracy, and Windows compatibility.

---

# Part C — Data model

## 8. Core Rust types

These types are scaffolding, not a requirement to discard existing compatible models.

```rust
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash,
    Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Prayer {
    Fajr,
    Sunrise,
    Dhuhr,
    Asr,
    Maghrib,
    Isha,
}

impl Prayer {
    pub const NOTIFIABLE: [Self; 5] = [
        Self::Fajr,
        Self::Dhuhr,
        Self::Asr,
        Self::Maghrib,
        Self::Isha,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fajr => "fajr",
            Self::Sunrise => "sunrise",
            Self::Dhuhr => "dhuhr",
            Self::Asr => "asr",
            Self::Maghrib => "maghrib",
            Self::Isha => "isha",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AsrSchool {
    Standard,
    Hanafi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HighLatitudeRule {
    None,
    MiddleOfNight,
    SeventhOfNight,
    AngleBased,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IshaParameter {
    AngleDegrees(f64),
    MinutesAfterMaghrib {
        normal_minutes: u16,
        ramadan_minutes: Option<u16>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MethodSpec {
    pub id: String,
    pub display_name: String,
    pub fajr_angle_degrees: f64,
    pub isha: IshaParameter,
    pub method_offsets_minutes: BTreeMap<Prayer, i16>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub id: Uuid,
    pub display_name: String,
    pub latitude: f64,
    pub longitude: f64,
    /// IANA name, for example "Europe/London".
    pub timezone: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalculationConfig {
    /// Store the complete snapshot, not just a mutable method name.
    pub method: MethodSpec,
    pub asr_school: AsrSchool,
    pub high_latitude_rule: HighLatitudeRule,
    pub global_offsets_minutes: BTreeMap<Prayer, i16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ScheduleSource {
    LocalCalculated {
        engine_version: String,
        calculated_at: DateTime<Utc>,
    },
    Provider {
        provider_id: String,
        retrieved_at: DateTime<Utc>,
        provider_schedule_id: Option<String>,
    },
    MosqueImport {
        import_id: Uuid,
        mosque_name: String,
        imported_at: DateTime<Utc>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedAdjustment {
    pub rule_id: Option<Uuid>,
    pub label: String,
    pub prayer: Prayer,
    pub minutes: i16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleReceipt {
    pub schedule_fingerprint: String,
    pub location_id: Uuid,
    pub timezone: String,
    pub civil_date: NaiveDate,
    pub calculation: Option<CalculationConfig>,
    pub adjustments: Vec<AppliedAdjustment>,
    pub source: ScheduleSource,
    pub generated_at: DateTime<Utc>,
    pub rounding: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrayerTime {
    pub prayer: Prayer,
    /// Unrounded result is retained for diagnostics when available.
    pub raw_utc: Option<DateTime<Utc>>,
    /// Rounded effective instant used by display and notification planning.
    pub effective_utc: DateTime<Utc>,
    pub effective_local: NaiveDateTime,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    pub id: String,
    pub civil_date: NaiveDate,
    pub timezone: String,
    pub times: BTreeMap<Prayer, PrayerTime>,
    pub receipt: ScheduleReceipt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderRule {
    pub id: Uuid,
    pub prayer: Prayer,
    /// Negative means before, zero means at, positive means after.
    pub offset_minutes: i32,
    pub enabled: bool,
    pub sound: SoundSpec,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum SoundSpec {
    Default,
    Silent,
    BuiltIn { id: String },
    UserFile {
        media_id: Uuid,
        original_name: String,
    },
}
```

### Validation requirements

- Latitude: finite and within `-90..=90`.
- Longitude: finite and within `-180..=180`.
- Timezone: valid IANA zone, with an explicit Windows-zone mapping layer.
- Method angles: finite, positive, and within documented valid ranges.
- Offsets: bounded and validated before saving.
- Sunrise cannot be configured as a normal five-prayer reminder.
- Empty or incomplete schedules must retain their partial/failure state.
- Location names, paths, and coordinates must not be automatically logged.

## 9. Persistent storage

Use SQLite for mutable relational state and delivery history. Settings may remain versioned JSON if already present.

Minimum tables:

```text
schema_migrations
locations
calculation_profiles
schedules
schedule_times
adjustment_rules
mosque_profiles
imports
import_rows
custom_events
reminder_rules
notification_events
playback_state
network_audit
journal_entries
application_metadata
```

Important schedule indexes:

```text
schedule fingerprint: unique
location_id + civil_date + source identity: indexed
schedule coverage: location_id + first_date + last_date
```

Important notification constraint:

```sql
CREATE TABLE notification_events (
    event_id             TEXT PRIMARY KEY,
    occurrence_id        TEXT NOT NULL,
    rule_id              TEXT NOT NULL,
    scheduled_utc_ms     INTEGER NOT NULL,
    plan_generation      INTEGER NOT NULL,
    status               TEXT NOT NULL CHECK (
        status IN (
            'pending', 'claimed', 'delivered', 'dismissed',
            'skipped', 'superseded', 'failed'
        )
    ),
    claim_token          TEXT,
    claim_expires_utc_ms INTEGER,
    delivered_utc_ms     INTEGER,
    last_error           TEXT
);

CREATE INDEX notification_due_idx
ON notification_events(status, scheduled_utc_ms);

CREATE INDEX notification_occurrence_idx
ON notification_events(occurrence_id);
```

Do not delete delivered history during ordinary replanning. Retain it for a bounded period and use it to suppress duplicates.

---

# Part D — Calculation and trust features

## 10. Calculation engine contract

### 10.1 Method definitions

Implement methods as data, not scattered conditional branches. Initially support only methods whose parameters can be documented and tested.

Each method definition must record:

- Stable ID and display name.
- Fajr angle.
- Isha angle or interval.
- Method-specific offsets.
- Special Ramadan behavior, if any.
- Source/reference and implementation version.

The method comparison UI must use the same:

- Date.
- Coordinates.
- Timezone.
- Asr school.
- High-latitude rule.
- Manual adjustments.
- Rounding policy.

Only the selected methods may vary unless the user explicitly changes another comparison control.

### 10.2 Calculation pipeline

For each requested local civil date:

1. Validate coordinates, timezone, method, and configuration.
2. Resolve the date in the location timezone.
3. Compute solar parameters using the documented astronomical algorithm.
4. Calculate Dhuhr from solar noon.
5. Calculate sunrise and sunset using the documented refraction/elevation convention.
6. Calculate Fajr and angle-based Isha from the selected twilight angles.
7. Calculate interval-based Isha from effective Maghrib where applicable.
8. Calculate Asr using:
   - Standard shadow factor: 1.
   - Hanafi shadow factor: 2.
9. Select the correct night intervals and apply the configured high-latitude policy.
10. Apply method offsets.
11. Apply global and seasonal adjustments.
12. Round deterministically to the displayed/scheduling minute.
13. Convert every result to both UTC and local timestamp.
14. Validate ordering and flag unusual or cross-midnight results.
15. Return a schedule, trace, warnings, and receipt.

Persist unrounded values for diagnostics where available. Use effective rounded values consistently for display and reminders.

**Do not ask the agent to invent solar equations from memory.** Port or wrap a documented implementation, record its provenance and license, and verify it with independent fixtures.

### 10.3 High-latitude rules

For Fajr, use the night from previous sunset to current sunrise. For Isha, use current sunset to next sunrise.

Night portions:

- Middle of Night: `1/2`.
- Seventh of Night: `1/7`.
- Angle Based: `prayer_angle / 60`.

Boundary times:

```text
fajr_boundary = sunrise - portion * previous_night_duration
isha_boundary = sunset + portion * following_night_duration
```

Apply a boundary only when:

- The raw twilight solution is unavailable; or
- The valid raw solution’s angular-night separation exceeds the permitted portion.

For interval-based Isha, preserve and document the interval behavior rather than inventing an angle.

The trace must contain:

- Raw result or “no solar solution”.
- Relevant sunset and sunrise.
- Night duration.
- Selected portion.
- Boundary result.
- Whether the boundary was applied.
- Final adjustments and rounded result.

If no defensible result exists, return a structured calculation failure. Do not fabricate a plausible time.

## 11. “Why this time?” receipt

The receipt UI has two levels:

### Summary

Example:

> Fajr 05:12 — calculated on this device using the selected method. A +3 minute seasonal adjustment was applied.

### Technical details

Show:

- Location display name.
- Coordinates only when privacy settings permit.
- Civil date and IANA timezone.
- UTC offset on that date.
- Method and complete parameter snapshot.
- Asr school.
- High-latitude rule and whether it changed the raw result.
- Global, seasonal, and method adjustments separately.
- Rounding rule.
- Source and import/provider identity.
- Retrieved, calculated, or imported timestamp.
- Engine version.
- Cache/freshness state.
- Warnings and unresolved prayers.

For mosque imports, calculation fields display “Not applicable — imported official timetable”.

## 12. Method comparison

UI behavior:

- Allow two or more methods.
- First selected method is the delta baseline.
- Rows: Fajr, Sunrise, Dhuhr, Asr, Maghrib, Isha.
- Columns: method, local time, signed difference from baseline.
- Show `—` with an explanation for unresolved values.
- Changing comparison controls does not change active settings.
- Require an explicit **Use this method** action.
- Offer receipt and export actions without exposing precise coordinates by default.

## 13. Online/offline discrepancy detector

For every common prayer:

```text
delta_seconds = provider_effective_utc - local_effective_utc
```

Before comparison, check compatibility of:

- Location and civil date.
- Timezone.
- Method parameters.
- Asr school.
- High-latitude rule.
- Adjustments.
- Rounding/precision.

Behavior:

- Show all deltas, including zero.
- Default warning threshold: absolute delta of at least 120 seconds, configurable.
- If metadata differs, label the result **Not like-for-like** and list the differing fields.
- Do not claim the provider or local result is automatically correct.
- Offer:
  - Keep current source.
  - Explicitly use provider schedule.
  - Explicitly use local schedule.
  - Open verification playground.
- Explain possible reason codes such as method mismatch, Asr mismatch, high-latitude handling, adjustment, or rounding. Present these as possible causes, not certainties.

## 14. Offline calendar and freshness

### Cache fingerprint

Include:

- Exact internal coordinates.
- IANA timezone and relevant timezone database version.
- Civil date or coverage range.
- Complete method parameters.
- Asr school.
- High-latitude rule.
- Global and seasonal adjustments.
- Engine version.
- Rounding policy.

### Generation

- Generate month or year in a background worker.
- Calculate each date using its own timezone offset.
- Show progress and support cancellation.
- Commit a coverage range only after all dates succeed.
- Preserve partial results as incomplete, never as a valid full month/year.
- Reuse valid fingerprints.
- Invalidate affected ranges when configuration or engine version changes.

### Freshness labels

- **Online**: selected provider response came from the latest successful refresh and is within its freshness policy.
- **Cached**: restored from persistent storage, stale, or currently used while offline.
- **Calculated on device**: locally calculated, with calculation timestamp.
- **Mosque timetable**: imported, with mosque and import timestamp.

Always show the exact last provider refresh time where applicable. Cached data must never receive a green “online” badge merely because the application has network connectivity.

## 15. Mosque timetable import

Support CSV, JSON, ICS, and pasted tables through a shared pipeline:

```text
Bytes/text
  -> parser
  -> normalized rows
  -> validation
  -> mapping preview
  -> duplicate/conflict resolution
  -> single database transaction
  -> cache invalidation
  -> scheduler replan
```

Each normalized row contains:

```text
mosque profile
civil date
timezone
prayer or custom event
time kind: adhan | iqamah | event
local time or UTC instant
source row/reference
```

Requirements:

- CSV/JSON header mapping must be previewable.
- ICS recurrence expansion must be bounded.
- Local times require a timezone.
- Reject ambiguous or nonexistent DST local times unless the user resolves them.
- Enforce file-size, row-count, field-length, and recurrence-expansion limits.
- Default duplicate behavior: do not silently overwrite; ask per import or apply an explicit selected policy.
- Show valid, warning, and error counts before commit.
- Roll back the entire import on unexpected failure.
- Default import mode is strict: imported days do not silently fill missing times with calculations.
- Optional calculated fallback must be explicitly enabled and labeled per prayer.

## 16. Seasonal adjustments

An adjustment rule contains:

```text
ID
name
enabled
location/calculation profile scope
date selector
priority
per-prayer minute offsets
created/updated timestamps
```

Date selectors:

- Inclusive Gregorian start/end range.
- Named summer/winter/custom preset, still stored as explicit dates.
- Ramadan range:
  - Prefer explicit confirmed start/end dates.
  - Automatic Hijri-derived ranges are optional and must display the conversion/adjustment used.

Resolution algorithm:

1. Apply method offsets.
2. Apply global profile offsets.
3. Find enabled seasonal rules containing the civil date.
4. Apply the highest-priority valid rule.
5. Reject overlapping same-priority rules affecting the same prayer at save time, or require explicit resolution.
6. Record every applied rule in the receipt.
7. Recompute affected cache ranges and replan notifications.

Provide a before/after preview over representative dates, including a DST transition.

## 17. High-latitude assistant and clock doctor

### High-latitude assistant triggers

Trigger on behavior, not latitude alone:

- Missing solar solution.
- High-latitude boundary applied.
- Extremely short night.
- Unusually short Fajr-to-sunrise or Maghrib-to-Isha interval.
- Invalid ordering or unexpected cross-midnight result.

UI:

- Visual sunset-to-sunrise timeline.
- Raw and adjusted values.
- Plain-language explanation of each rule.
- “Confirm with your local mosque” recommendation.
- No automatic permanent settings change.

### Clock and timezone doctor

Checks:

- Windows timezone versus selected location timezone.
- Upcoming DST transitions.
- Location/timezone combinations that appear unusual, as warnings only.
- Imported ambiguous/nonexistent local times.
- Large wall-clock changes.
- Optional user-initiated network time comparison.

Never:

- Change the Windows clock automatically.
- Change timezone automatically.
- Perform network time checks in Strict Offline Mode.
- Treat a geolocation heuristic as certain.

## 18. Verification playground

Inputs:

- Civil date.
- Coordinates.
- IANA timezone.
- One or more local methods.
- Asr school.
- High-latitude rule.
- Adjustments.
- Optional provider.

Outputs:

- Raw and effective times.
- UTC and local representations.
- Per-prayer deltas.
- Metadata compatibility.
- Warnings and high-latitude traces.
- Engine/provider versions.

Exports:

- JSON for investigation.
- CSV for spreadsheets.
- Redacted by default.
- Precise coordinates require an explicit export option.
- Playground inputs never modify active settings unless the user selects **Apply**.

---

# Part E — Notifications and scheduling

## 19. Reminder behavior

Each of the five prayers has independent rules. Examples:

```text
Fajr: -20 minutes, -5 minutes, at prayer
Dhuhr: at prayer
Asr: -10 minutes, silent
Maghrib: at prayer, custom sound
Isha: +15 minutes
```

The matrix is a summary editor; multiple reminder rows provide full editing.

Each rule supports:

- Enabled/disabled.
- Prayer.
- Signed offset.
- Sound.
- Optional action behavior.
- Per-location profile if notifications are enabled for that profile.

Validate missing sound files before saving and during watchdog checks.

## 20. Stable event identities

```text
occurrence_id = location_id / civil_date / prayer
event_id      = occurrence_id / reminder_rule_id
```

The event ID must not include the generation number or scheduled timestamp.

That ensures:

- Changing a reminder’s time updates the same pending event.
- Replanning does not duplicate it.
- Once delivered, a schedule refresh does not deliver it again.
- A new civil date creates a new occurrence.

Pure planning scaffold:

```rust
use chrono::{DateTime, Utc};
use crate::domain::{ReminderRule, Schedule};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedEvent {
    pub event_id: String,
    pub occurrence_id: String,
    pub scheduled_for_utc: DateTime<Utc>,
    pub plan_generation: u64,
}

pub fn plan_schedule(
    schedule: &Schedule,
    rules: &[ReminderRule],
    generation: u64,
) -> Vec<PlannedEvent> {
    let mut events = Vec::new();

    for rule in rules.iter().filter(|rule| rule.enabled) {
        let Some(prayer_time) = schedule.times.get(&rule.prayer) else {
            continue;
        };

        let occurrence_id = format!(
            "{}:{}:{}",
            schedule.receipt.location_id,
            schedule.civil_date,
            rule.prayer.as_str()
        );

        events.push(PlannedEvent {
            event_id: format!("{occurrence_id}:{}", rule.id),
            occurrence_id,
            scheduled_for_utc: prayer_time.effective_utc
                + chrono::Duration::minutes(i64::from(rule.offset_minutes)),
            plan_generation: generation,
        });
    }

    events.sort_by_key(|event| {
        (event.scheduled_for_utc, event.event_id.clone())
    });
    events
}
```

Missing prayer times should produce planning diagnostics, not silently disappear without explanation.

## 21. Atomic replanning

Replan after:

- Startup.
- Resume from sleep/hibernate.
- Windows time or timezone change.
- Location change.
- Calculation setting change.
- Seasonal rule change.
- Mosque import.
- Provider schedule acceptance.
- Reminder rule change.
- DST-relevant coverage update.

Algorithm:

1. Acquire the active profile revision.
2. Build the complete next planning horizon in memory.
3. Start one SQLite transaction.
4. Insert new pending events.
5. Update existing pending events with the same IDs.
6. Leave delivered/dismissed history intact.
7. Supersede obsolete pending events within the affected scope.
8. Store the new active generation.
9. Commit.
10. Wake the dispatcher.

Do not delete all events and recreate them outside a transaction.

The dispatcher waits until the next due event or a wake signal. It must respond to Windows power/time messages rather than poll continuously.

## 22. Dispatch and resume policy

At dispatch:

1. Begin an immediate transaction.
2. Select the next eligible event.
3. Check current wall-clock time and active generation.
4. Apply lateness policy.
5. Claim it with a unique claim token and lease.
6. Commit before making the external Windows call.
7. Record the result.

Default lateness policy:

- Before/after reminders more than 60 seconds late: skip.
- At-prayer reminders within a configurable two-minute grace period: allow at most one catch-up notification.
- After sleep/resume, catch-up is silent by default.
- Older at-prayer reminders: skip.
- Collapse simultaneous stale reminders so only the most relevant one can be shown.
- List skipped events in an in-app activity view without producing toasts.
- Always plan the next future event.

Use stable Windows toast tag/group values derived from `event_id`.

Actions:

- **Snooze**: create a child event such as `event_id:snooze:attempt`, with persisted attempt count.
- **Dismiss**: mark the occurrence dismissed.
- **Open schedule**: deep-link to its location and civil date.
- **Stop sound**: stop active playback without modifying prayer settings.

Exactly-once visual delivery across a process crash at the operating-system boundary cannot be guaranteed absolutely. The implementation must nevertheless guarantee stable identities, transactional state, duplicate-timer suppression, and best-effort Windows toast deduplication.

## 23. Audio and notification watchdog

Audio requirements:

- Per-prayer and per-reminder sound.
- Silent option.
- User-selected files validated through the actual playback backend.
- Prefer copying imported media into application-managed storage.
- Only one adhan playback at a time.
- Stop sound on user action.
- Missing file produces a repair prompt, not repeated errors.

Watchdog checks:

- Windows notifications disabled.
- Focus Assist or relevant interruption mode, where detectable.
- Startup registration failure.
- Missing or unsupported audio.
- Scheduler heartbeat stale.
- Repeated notifier errors.
- Portable path changes.
- Notification identity/AUMID problems.

Repairs may include:

- Open Windows notification settings.
- Test notification.
- Re-register startup with consent.
- Choose or reimport audio.
- Restart only the application scheduler.
- Open diagnostics.

---

# Part F — UI, personalization, and Windows integration

## 24. Main-window behavior

### Calendar views

- Today, previous/next day, date picker.
- Week and month views.
- Prominent **Return to today**.
- Source/freshness indicator on every view.
- Navigating dates must not require networking if locally cached.
- Month generation occurs off the UI thread.

### Required UI states

| State | Required behavior |
|---|---|
| First run | Guided location and timezone setup |
| Loading | Skeleton only when no usable schedule exists |
| Cached startup | Render immediately; refresh in background |
| Offline | Nonblocking banner with source and last refresh |
| Empty cache | Offer local calculation, import, or provider setup |
| Invalid location | Field-level errors; disable invalid schedule activation |
| Stale cache | Amber label with age and retry |
| Provider discrepancy | Comparison action; never silently switch |
| Calculation failure | Show affected prayer as unavailable with receipt/warning |
| Notification disabled | Warning, test action, and Windows settings link |
| Partial import | Show missing times and selected fallback policy |

Do not replace the entire window with an error when part of a schedule remains useful.

## 25. Design tokens and responsive layouts

Centralize:

- Font families and sizes.
- Spacing scale.
- Corner radii.
- Colors and semantic state colors.
- Icon sizing.
- Elevation/shadows.
- Animation durations.
- Card dimensions.
- Compact/comfortable/wide breakpoints.

Mica/Acrylic:

- Optional and capability-detected.
- Must have an opaque fallback.
- Must not reduce text contrast.
- Disabled when unnecessary for battery or high contrast.

Layouts:

- Compact: next prayer and essential schedule.
- Comfortable: schedule, source, and calendar navigation.
- Wide: schedule, calendar, details, and optional dashboard cards.

Respect reduced-motion settings. Avoid animating the once-per-second countdown.

## 26. Personalization and accessibility

Implement:

- Theme/layout presets.
- Hide/reorder/resize dashboard cards.
- Reset to default layout.
- Simple, Standard, and Advanced preference presets.
- Western or Arabic-Indic numerals through locale-aware formatting.
- Localized Gregorian dates.
- Optional Hijri date with user adjustment.
- Optional Islamic-day label after Maghrib.

The after-Maghrib option changes the Islamic-day label only. It must not relabel or recalculate the civil-date prayer schedule.

Arabic typography:

- Bundle only open-licensed fonts with license files.
- Use the UI framework’s shaping/fallback support.
- Test diacritics, mixed Arabic/Latin text, and RTL alignment.
- Never position Arabic by manually reversing strings.

Accessibility gates:

- Complete keyboard navigation.
- Visible focus.
- Narrator labels and sensible reading order.
- Text scaling at 200%, 300%, and 400%.
- High-contrast themes.
- Minimum 4.5:1 normal-text contrast and 3:1 meaningful UI graphics where applicable.
- Status never conveyed by color alone.
- Touch targets approximately 44 logical pixels where practical.
- No clipped text or horizontal scrolling in core schedule workflows.

## 27. Locations and special calendar features

### Saved locations and travel

- Each saved location has its own calculation profile.
- Travel Mode requires explicit activation.
- Travel Mode stores only current temporary location and optional expiry.
- No hidden travel history.
- Ending Travel Mode restores the previous profile and replans notifications.

### Privacy

- Precise coordinates hidden in ordinary UI by default.
- Logs and diagnostics redact coordinates, full URLs containing coordinates, personal paths, mosque names where sensitive, and journal content.
- Shared cards omit coordinates by default.
- Screenshot capture exclusion may be offered as best-effort Windows functionality, not guaranteed privacy.

### Multi-location comparison

- Two locations side by side.
- Each column displays timezone and date.
- Clarify that columns may represent different local dates.
- Notifications remain tied to explicitly enabled profiles.

### Mosque, Ramadan, and events

- Separate mosque adhan and iqamah profiles.
- Jumu‘ah sermon and iqamah fields.
- Friday-specific labels.
- Optional Suhoor/Iftar countdowns.
- Taraweeh and other custom events.
- Duha reminders as custom events, not one of the five prayer calculations.
- Printable calendars use the same effective schedule and receipt metadata.
- Private journal entries remain local and are excluded from diagnostics and ordinary exports.
- No accounts, cloud upload, public statistics, or guilt-based streaks.

Educational content should explain methods, twilight angles, Asr schools, and high-latitude rules in neutral language and recommend local mosque confirmation where appropriate.

## 28. Taskbar, popup, and tray

Taskbar adapter states:

```text
Unsupported
Discovering
Measuring
Attaching
Attached
Degraded
Failed
TrayFallback
```

Features:

- Countdown-only, time-only, name+countdown, schedule summary, and minimal icon templates.
- Measure actual rendered text, including Arabic and scaled fonts.
- Recompute on DPI, monitor, theme, template, or locale change.
- Avoid unnecessary layout passes.
- Configurable appearance and click behavior.
- Monitor preference where supported.
- Full quick schedule and controls in tray fallback.

Health center exposes:

- Discovery result.
- Measurements and available width.
- Attachment result.
- Last layout error.
- Windows/Explorer version information.
- DPI and monitor.
- Safe retry.
- Switch to tray.
- Export redacted diagnostics.

Explorer restart requires separate informed user confirmation and is never part of routine repair.

---

# Part G — Delivery phases

## 29. Implementation phases

| Phase | Work | Exit gate |
|---|---|---|
| **P0 — Baseline** | Reconnaissance, ADRs, current architecture, feature matrix, baseline tests | Existing behavior documented; no unknown destructive migration |
| **P1 — Trust core** | Domain types, method data, calculation engine, Asr, rounding, high-latitude traces, receipts, method comparison | Golden/property/DST tests pass; engine works without UI/network |
| **P2 — Persistence and offline schedules** | SQLite migrations, crash-safe settings, cache fingerprints, cached startup, month/year generation, freshness | Airplane-mode month/year works; interrupted writes recover |
| **P3 — Providers and imports** | Network gateway, normalized providers, discrepancy detector, CSV/JSON/ICS/paste imports, seasonal adjustments, source selection | No silent fallback; malformed imports roll back; discrepancies explain metadata |
| **P4 — Reliable notifications** | Reminder matrix, multiple reminders, durable planner, audio, sleep/resume policy, actions, watchdog | Restart/resume/replan tests produce no duplicate storm |
| **P5 — Main-window UX** | Design tokens, intentional UI states, today/week/month views, responsive layouts, cached startup rendering | All required states demonstrable; UI never blocks on network |
| **P6 — Locations and calendar features** | Saved locations, Travel Mode, mosque/iqamah, multi-location, Ramadan, Jumu‘ah, custom events, journal, education | Travel and imports replan correctly; journal/location privacy tests pass |
| **P7 — Personalization and accessibility** | Themes, dashboard, Arabic fonts, numerals/dates/Hijri labels, presets, scaling/contrast | Accessibility checklist completed on Windows |
| **P8 — Taskbar and tray** | Templates, adaptive layout, click actions, monitor support, health center, tray parity | Failure injection always reaches usable tray mode |
| **P9 — Diagnostics and hardening** | Clock doctor UI, playground, privacy dashboard, redacted diagnostics, performance/network tuning | Offline-mode zero-network test and redaction tests pass |
| **P10 — Distribution** | Installer/portable builds, upgrades, signing, dependency scanning, SBOM, release verification | Clean install/upgrade/uninstall/portable matrix passes |

### Recommended task subdivision

Do not issue an entire phase as one prompt. For example:

```text
P1A: Domain validation and time representation
P1B: Method registry and basic calculation
P1C: Asr, rounding, and receipt traces
P1D: High-latitude policies and assistant data
P1E: Comparison service and UI

P2A: Database migrations and repositories
P2B: Settings recovery and atomic writes
P2C: Schedule fingerprint and cache
P2D: Background month/year generation
P2E: Cached startup and freshness UI

P4A: Reminder settings
P4B: Pure event planner
P4C: Transactional dispatcher
P4D: Windows notifier and actions
P4E: Resume/power integration
P4F: Audio and watchdog
```

---

# Part H — Verification and quality gates

## 30. Automated quality gates

Run after every task:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

On Windows CI, also build the actual Windows feature set. Do not let `cfg(windows)` code remain uncompiled on all CI jobs.

Release additions:

```bash
cargo audit
cargo deny check
```

Generate a CycloneDX or SPDX SBOM using a pinned release tool. Dependency failures must be reviewed, not merely hidden with broad allowlists.

## 31. Calculation test gates

Fixtures must include:

- Makkah.
- Karachi.
- London.
- New York.
- A southern-hemisphere location.
- High-latitude summer and winter cases.
- Polar day/night or unresolved-solar-solution cases.
- Dates around DST start and end.
- Month and year boundaries.
- Both Asr schools.
- Angle-based and interval-based Isha.
- Positive and negative adjustments.

Rules:

- Never generate expected golden values from the code under test and call that independent verification.
- Record fixture source, method parameters, coordinates, timezone, date, expected rounding, and review notes.
- Separate exact regression fixtures from external-reference fixtures with documented tolerances.
- Property tests must reject NaN/infinite input and verify UTC/local consistency.
- Normal-location ordering tests may assert expected prayer order; extreme cases must assert explicit warnings rather than forcing false order.
- A timezone database update must trigger fixture review.

## 32. Scheduler test gates

Use fake clock, fake notifier, fake audio, and temporary SQLite databases.

Required scenarios:

1. Two timers receive the same event: only one dispatch is accepted.
2. Application restarts with pending events: no duplication.
3. Replanning changes an undelivered time: pending event moves.
4. Replanning after delivery: no second alert.
5. One hundred reminders become overdue during sleep: no notification burst.
6. At-prayer event inside grace period: at most one catch-up.
7. Old before/after reminders: skipped.
8. Snooze survives restart and fires once.
9. Dismiss survives replanning.
10. Timezone change replans affected occurrences.
11. Import replaces pending times without deleting delivery history.
12. Process termination during every database transaction leaves a recoverable state.

## 33. Import, privacy, and recovery tests

Imports:

- Empty files.
- Duplicate rows.
- Missing headers.
- Invalid dates/times.
- DST gaps and overlaps.
- Excessive rows and recurrence expansion.
- Unexpected ICS properties.
- Partial schedules.
- Transaction rollback after injected failure.

Settings:

- Malformed JSON.
- Partial temporary file.
- Unsupported future schema version.
- Failed migration.
- Recovery from last-known-good backup.
- Atomic replacement on NTFS.
- Portable path relocation.

Privacy:

- Strict Offline Mode results in zero gateway calls.
- Network audit contains endpoint templates, not coordinate-bearing query strings.
- Diagnostics do not contain test coordinates, usernames, personal paths, audio paths, mosque names marked private, or journal text.
- Raw playground export requires explicit coordinate inclusion.

## 34. Windows manual test matrix

The agent must provide a checklist, but a human or Windows test environment must execute it:

- Supported Windows versions.
- Installed and portable modes.
- Sleep, hibernate, resume, restart.
- Windows notifications disabled/enabled.
- Focus Assist where relevant.
- One and multiple monitors.
- Monitor removal.
- 100%, 200%, 300%, and 400% scaling.
- Mixed-DPI monitors.
- Light, dark, and high contrast.
- Arabic and long prayer/location names.
- Narrator and keyboard-only navigation.
- Explorer/taskbar attachment failure.
- Upgrade with existing schedules and delivery history.

## 35. Performance budgets

Measure and record reference hardware before enforcing exact numbers.

Initial targets:

- Cached schedule data available to the UI within 100 ms after database open.
- No network request on the UI thread.
- Year calculation runs in a worker with progress and cancellation.
- Countdown updates at most once per second and does not rewrite the database.
- Hidden windows stop nonessential visual work.
- No taskbar layout pass unless text, DPI, available space, theme, or template changes.
- Provider requests are batched by coverage range and use connection reuse, caching, timeouts, and conditional requests where supported.
- Failures use capped exponential backoff with jitter.
- No constant location or provider polling.

---

# Part I — Privacy, diagnostics, and release

## 36. Network gateway and privacy dashboard

Every provider and time check must use the same gateway.

The gateway enforces:

- Strict Offline Mode.
- Allowed provider list.
- HTTPS policy.
- Timeout and response-size limits.
- Cancellation.
- Backoff.
- Audit event.
- Coordinate-safe logging.

Privacy dashboard shows:

- Provider name and hostname.
- Purpose of connection.
- Last contact time.
- Success/failure status.
- What data category was sent.
- Strict Offline toggle.
- Clear cached provider data action.

Do not log full request URLs when coordinates appear in query parameters.

## 37. Diagnostics bundle

Include by default:

- App/engine version.
- Windows version.
- Enabled feature flags.
- DPI and monitor metadata.
- Taskbar state machine status.
- Scheduler health.
- Sanitized error codes.
- Sanitized settings.
- Recent network hostnames and timestamps without sensitive queries.

Exclude by default:

- Precise coordinates.
- Journal entries.
- Custom event notes.
- Personal file names and paths.
- Audio paths.
- Full imported timetable contents.
- Authentication or signing material.

Use typed sanitization before serialization and then run a defense-in-depth string scan.

## 38. Settings and installer recovery

Settings requirements:

- Versioned schema.
- Sequential, tested migrations.
- Validation before activation.
- Atomic replacement.
- Last-known-good backup.
- Malformed files quarantined rather than overwritten.
- Visible recovery banner.
- Database backup before risky migrations.

Installer/portable requirements:

- Per-user installation by default.
- Clear upgrade behavior.
- Code signing when release credentials are available.
- Published checksums.
- Optional settings retention on uninstall.
- Portable data rooted in an explicit portable data directory.
- No accidental writes beside an installed executable.
- Startup registration tested in both modes.
- Existing notification delivery history retained across upgrades.

---

# Copy-paste agent controller prompt

Use this with the coding agent, replacing the task ID:

```text
You are implementing SalahTime, a Windows Rust application.

Read:
- docs/IMPLEMENTATION_SPEC.md
- docs/CURRENT_ARCHITECTURE.md
- docs/FEATURE_TRACEABILITY.md
- relevant ADRs
- existing source and tests

Work on exactly this task:
[TASK ID AND NAME]

Do not implement later phases. Do not rewrite unrelated modules or change the
UI framework. Do not overwrite uncommitted work.

Before editing:
1. Explain which existing files and behavior are affected.
2. List the public data contracts and failure modes.
3. State which tests will prove the task complete.
4. Identify any required product decision. Stop and ask if the specification
   does not determine it.

Implementation constraints:
- Calculation logic remains independent of UI, networking, and Windows APIs.
- Store instants in UTC while preserving civil date and IANA timezone.
- Never silently switch schedule source.
- Adhan and iqamah remain separate.
- Strict Offline Mode must block all outbound networking.
- Use stable notification event IDs and transactional replanning.
- Do not log precise coordinates or personal paths.
- No placeholders, fake providers, hard-coded demonstration schedules, or
  disabled tests.
- Do not claim manual Windows tests passed unless actually executed.

After implementation:
1. Run cargo fmt, clippy, and the relevant tests.
2. Update docs/FEATURE_TRACEABILITY.md.
3. Report changed files, behavior, test results, limitations, and manual tests.
4. Stop after this task and recommend the next task ID.
```

## Recommended first implementation prompt

Start with **P0 only**, then **P1A**. The first production milestone should be:

> Given a validated location, civil date, timezone, and method, calculate one schedule offline and display a complete receipt and comparison table, backed by reviewed fixtures.

That creates the trustworthy foundation needed by offline calendars, imports, notifications, calendar views, taskbar displays, and every later feature.