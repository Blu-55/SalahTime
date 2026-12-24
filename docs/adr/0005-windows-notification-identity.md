# ADR-0005: Durable notification identity and at-most-once alert delivery

- **Status:** Accepted
- **Date:** 2026-12-22
- **Context:** The spec requires durable, idempotent scheduling across sleep, resume, restart,
  replanning and duplicate timers, with no notification storms and per-prayer/multiple
  reminders (before/at/after) and separate sounds. The existing scheduler has a 90 s fire grace
  and skips late events (D-03), but the richer reminder matrix and durable identity are new.

## Decision

1. **Stable alert identity.** An alert's key is
   `{schedule_fingerprint}:{prayer}:{stage}:{offset}` (`reminders::alert_id`), where
   `schedule_fingerprint` identifies the schedule source/inputs. Two timers, a restart or a
   replan for the same logical alert therefore map to the same key; a different schedule or
   source maps to a different key and is never conflated.
2. **Reminder matrix.** `ReminderMatrix` / `PrayerAlertConfig` hold per-prayer before/at/after
   offsets (validated: no duplicates, bounded offsets, Sunrise rejected) and per-prayer sound
   selection (including silent). Existing single-reminder settings translate into the matrix.
3. **Deterministic plan.** `plan_alerts` derives a sorted list of `PlannedAlert`s from a
   schedule and the matrix; prayers without a time are skipped rather than fabricated.
4. **Delivery ledger.** `AlertLedger` records fired alerts by key with timestamps, bounded to
   2000 entries / 30 days, pruneable and recoverable from disk corruption. `process_due`
   returns a `FireDecision`: an alert inside the grace window (default 90 s) and not in the
   ledger is `Fired`; an alert already recorded is suppressed; anything older than the grace
   window is `SkippedTooLate` and is not replayed after sleep or restart.
5. **No storms.** A single pass fires at most `MAX_FIRES_PER_PASS = 1` due alert, so a backlog
   of reminders accrued during sleep can never produce a burst; remaining overdue alerts are
   skipped by the grace rule.
6. **Scope of this pass.** This is implemented and tested as a headless module
   (`app_core::reminders`). The live controller/scheduler, Windows toast actions
   (Snooze/Dismiss/Open/Stop sound), per-prayer sound routing in the audio service and the
   reliability watchdog are not yet wired to it; existing alarm behaviour is unchanged.

## Consequences

- Delivering a new alert requires persisting the ledger entry atomically with/after delivery so
  a crash cannot replay it; the module makes the acceptance decision explicit so callers can
  order persistence correctly.
- A changed schedule fingerprint after replanning is intentionally a new alert identity; old
  delivery history is retained until pruned.
- Tests cover duplicates, sleep/restart skip, grace boundary, storm prevention, ledger bounds
  and pruning (`app_core::reminders` tests, 9 tests).
