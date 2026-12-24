# ADR-0002: Time representation, timezones and religious dates

- **Status:** Accepted
- **Date:** 2026-12-22
- **Context:** Prayer times are civil-date events in a location's local calendar but must be
  compared, persisted and scheduled as absolute instants. The specification requires storing
  instants in UTC with civil date and IANA timezone, and explicit handling of DST gaps,
  overlaps, travel and Hijri-based features.

## Decision

1. **Instants and civil dates.** Every schedule/receipt keeps `civil_date: NaiveDate`,
   `timezone: String` (an IANA id validated through `prayer_engine::find_timezone`, which accepts
   chrono-tz ids and `windows-timezones` CLDR mappings per D-15), and prayer times as UTC
   instants (`DateTime<Utc>` / millisecond timestamps). Local wall-clock values are derived, never
   stored as the primary time.
2. **Timezones.** Use `chrono` + `chrono-tz`; there is no custom offset database. Unknown or
   malformed IANA ids are rejected with an error (`CalcError` / `ErrorKeys::INVALID_TIMEZONE`),
   never defaulted to UTC.
3. **DST policy.**
   - Import conversion resolves wall-clock times against the IANA zone: times inside a spring
     DST gap are rejected with a specific error; times inside an autumn overlap resolve to the
     **earlier** instant.
   - Travel windows (`TravelWindow::from_local_dates`) apply the same rule: gap → error,
     overlap → earlier instant, and windows are half-open and non-overlapping in UTC.
   - Doctor/DST lookups (`next_dst_transition`, `local_time_status`) are accurate to one second
     over a 370-day horizon.
4. **Hijri dates.** `app_core::hijri` implements the tabular (Kuwaiti) calendar arithmetically.
   It is an estimate, flagged `estimated: true` on occasions and documented as such; moon
   sighting/local authority differences are not fabricated away. Ramadan ranges are derived
   from the same tabular calendar and used by `RamadanRange`/`RamadanDayPlan`.
5. **Scheduling.** Reminder plans and ledgers key on concrete UTC instants plus stable event
   fingerprints (see ADR-0005), so timezone/DST changes replan from source data rather than
   patching stale local times.
6. **Numerals/formatting.** Baseline formatting (ASCII digits, D-16) stays as documented in
   `OPEN_DECISIONS.md`; the detailed engine's `RoundingPolicy` (nearest minute, default for
   receipts; truncate available) is explicit and recorded in receipts.

## Consequences

- Any UI or export that shows local times must resolve through the schedule's IANA zone; ICS
  export emits UTC `DTSTART` deliberately.
- Tabular Hijri dates may differ by a day from local moon-sighting calendars; the `estimated`
  flag and labels must remain visible where these dates are surfaced.
- Changing zone data (dependency update) should trigger fixture review (spec §31).
