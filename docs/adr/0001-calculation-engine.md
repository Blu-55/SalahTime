# ADR-0001: Explainable calculation engine beside the legacy calculator

- **Status:** Accepted
- **Date:** 2026-12-22
- **Context:** The specification (P1) asks for a verifiable calculation engine with explicit
  method parameters, Asr schools, rounding, high-latitude traces, warnings and receipts. The
  existing `prayer_engine::calculate` / `calculate_timings` implementation is the parity
  baseline for the WPF port and is covered by existing fixture tests; replacing it in place
  would risk silent behaviour changes to the shipped v2.1.2 schedule.

## Decision

1. Keep `calculate` / `calculate_timings` and their `DailySchedule` types untouched.
2. Add `prayer_engine::advanced` with:
   - `MethodSpec` registry (`method_spec`, `all_method_specs`) describing every supported
     method's Fajr/Isha angles, interval rules and parameters, plus `IshaRule` variants;
   - `CalcRequest` carrying date, coordinates, IANA timezone, method, Asr school, high-latitude
     rule, adjustments and `RoundingPolicy`;
   - `calculate_detailed` returning `DetailedCalculation` with UTC instants, per-prayer
     `PrayerTimeDetail` (raw solutions, applied high-latitude `BoundaryDecision`, warnings),
     `PrayerTrace`/`HighLatitudeTrace` records, `CalcWarning` and `ENGINE_VERSION`
     (`prayer-engine-<pkg>+detail1`);
   - typed `CalcError` and rounded-to-minute vs truncated rounding policies.
3. Verify the detailed engine reproduces the legacy calculator across the supported methods,
   both Asr schools and Isha rules on fixture locations; retain that as regression coverage.
4. Build `app_core::trust::ScheduleReceipt` from settings plus the produced schedule so the
   "Why this time?" dialog and future comparison views read one provenance model.

## Consequences

- Two calculation entry points coexist; new code should use the detailed engine and receipts,
  while the Windows controller's live refresh still uses the legacy schedule path.
- Extra changes to shared method parameters must be made in `advanced.rs` and, where parity
  requires it, the legacy calculator.
- `MethodSpec` keys are snake_case (`muslim_world_league`); receipts/tests rely on that
  spelling.
- The legacy behaviour and all previous fixture tests remain valid.
