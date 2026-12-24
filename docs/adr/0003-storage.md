# ADR-0003: Crash-safe JSON persistence instead of SQLite

- **Status:** Accepted
- **Date:** 2026-12-22
- **Context:** The specification proposes SQLite migrations for schedules, settings, ledgers
  and personal data (P2), plus crash-safe settings and recovery (spec §38). The existing app
  is a per-user desktop tool whose data is small JSON documents (`settings.json`, `today.json`,
  bounded reminder ledger, personal document) in `%LocalAppData%\SalahTime` (migrated once from the legacy `SalahTray` folder). The workspace has
  no SQLite dependency, and adding one would enlarge the unsigned release and migration
  surface for no measurable reliability gain at this data size.

## Decision

1. **No database engine.** Persist each document as atomic JSON using
   `app_core::storage::{write_atomic, save_json_atomic, load_json_with_recovery}`:
   - write to a temporary file in the same directory, flush/close, then atomically replace the
     target;
   - keep the previous valid file as `<name>.bak`;
   - loading returns `LoadState::{Loaded, RecoveredFromBackup, Missing, Unrecoverable}`; a
     corrupt primary is repaired from the backup and no half-written temp files remain.
2. **Settings.** `AppSettings` remains the schema-versioned root (current version 4). Migrations
   are sequential and tested; schema 4 adds `StrictOfflineMode` defaulting to `false` for older
   files. Existing settings validation/normalization and corruption recovery behaviour is kept.
3. **Offline calendar cache.** `OfflineCalendarCache` is a bounded JSON document keyed by
   `cache_key(settings, seasonal_rules)` (a fingerprint of method, school, high-latitude rule,
   coordinates, timezone, offsets and seasonal rules). A cache generated for a different key
   is not served; days without a solution are stored as unavailable rather than fabricated.
4. **Reminder ledger.** Bounded to 2000 entries / 30 days, persisted atomically via the same
   helper, and tolerant of a lost/corrupt file (losing ledger state must not cause a replay of
   old alerts — the 90 s grace and single-fire-per-pass rules still apply).
5. **Personal data.** `PersonalData` is one validated JSON document (saved locations, travel
   windows, mosques, custom events, journal, Ramadan data) with backup recovery; valid JSON
   that fails validation is reported as invalid rather than replaced silently by a backup.
6. Backups are best-effort; `privacy::privacy_summary` knows the canonical data file names
   (`settings.json`, `today.json`, `schedule-cache.json`, `alerts.json`, `locations.json`,
   `personal.json`) and `clear_files` only deletes explicit paths.

## Consequences

- This deliberately deviates from the spec's named SQLite technology while preserving the
  required guarantees (atomic replacement, versioned migrations, last-known-good backup,
  validation, recoverability). If data volumes later outgrow JSON (multi-year caches),
  revisiting a database is a separate ADR.
- All writes are whole-document; bounded sizes (cache range limits, ledger bounds, collection
  caps in `personal.rs`) keep the cost small.
- Tests use isolated per-test temp directories/paths to avoid global state interference.
