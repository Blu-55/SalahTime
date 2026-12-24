# ADR-0004: Retained Direct2D UI framework and incremental screen changes

- **Status:** Accepted (extends D-20, D-24, D-25, D-27)
- **Date:** 2026-12-22
- **Context:** The Windows app renders every surface with a custom retained view layer
  (`ui-windows`): a `Painter` over Direct2D/DirectWrite, a `Theme`, a single-pass-per-frame
  `Interaction` registry, and explicit RTL mirroring. The new specification asks for receipts,
  UI states, a design-system token layer, responsiveness, themes, accessibility and more
  Windows surfaces.

## Decision

1. **Keep the retained custom-drawn view layer.** No XAML/WinUI/WebView is introduced
   (reinforces D-20). New UI is added as screens/modals painted with the same `Painter`,
   `TextStyle` and theme tokens.
2. **One-pass input contract.** `Interaction` continues to expire clicks, keys and wheel input
   after one paint pass (D-24). Modal overlays (credits, and now the receipt dialog) consume
   clicks by registering `Id::new("<name>_dismiss")` on the full-window backdrop and resetting
   their open flag on click; `Esc`/`Enter` also dismiss.
3. **Receipt UI.** The Schedule footer gains a "Why this time?" button that opens an in-window
   modal (`paint_receipt_modal`) listing per-prayer `ScheduleReceipt::summary` lines and the
   technical provenance rows from `technical_details(false)` (coordinates hidden). The lines
   come solely from `Snapshot.receipt`, built in the controller from the currently displayed
   schedule; with no receipt the dialog says so (`ReceiptNoData`) and invents nothing. RTL
   mirrors the layout and title alignment.
4. **Settings UI.** Settings → General gains a Strict Offline Mode checkbox bound to
   `draft.StrictOfflineMode` with the `StrictOfflineHint` explanation; it takes effect when the
   existing Save action flushes settings through the controller.
5. **Tokens.** The existing theme/palette/radius tokens remain the single source of colours and
   corner radii; new screens must consume them rather than hard-code colours. A broader design
   token system (spacing, typography scale, shadows, Mica/Acrylic) and responsive/adaptive
   layouts are not implemented in this pass.
6. **Localization.** Every new label is added to both `en.ftl` and `ar.ftl`; parity is enforced
   by the localization test suite. New screens use `shared.text(key)` and must mirror under
   `rtl`.

## Consequences

- Window size constants changed: Schedule is now 780×560 (was 780×500) and the Settings
  General card grew to fit the new row; `SCREEN_CONTRACTS.md` is updated accordingly.
- Accessibility features beyond existing keyboard handling / high-contrast manual checks
  (font scaling, Narrator labels, reduced motion) remain pending and are tracked in
  `FEATURE_TRACEABILITY.md`; no claims of passing them are made.
- Tests for new screen logic live in the screenshot-free unit-test style already used by
  `ui-windows` (e.g. `receipt_lines_list_prayer_summaries_and_technical_details`).
