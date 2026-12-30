# UI02E: 11 Variation / 12 Local collaboration
Base UI02D. Presentation-only changes: VO baseline/current revision, quantity/cost/carbon summaries and options, spatial statistics, local sign-in/checkout/check-in/pull and conflict/backup messages, known collaboration-history prefixes. Chinese and English toggle preserves imported/user component names, change notes, account identifiers, version IDs, source data and ECP/SQLite records. Legacy engine strings and some task/drawing/general-dialog text remain to be reviewed; no blanket claim that every label or external report is bilingual.

## Verified business workflows
- Synthetic 1 m³ × USD100/m³ at locked baseline → model 2 m³ × USD100/m³; no fees; baseline100/current200/delta100, one modified, source name intact; reopen ECP and recompute same exact result.
- Isolated temporary SQLite with two synthetic test accounts: register via actual English buttons, A checkout, B rejected, A check in V1 with original note, B confirms pull, notes remain exact. No external network or real accounts. Switching language does not modify the project.
- Actual offscreen egui interface; not native macOS/Windows certification.

## Existing limitations to fix in separate 12 business stage
- Current Sync::connect hardcodes LOCALAPPDATA, which is not generally present on macOS/Linux. UI test supplies isolated test SQLite connection; does not establish cross-platform first-run login.
- Current design is local SQLite under one OS user, not distributed multi-device collaboration; no claim of networking.
- The sidebar disallows check-in during uncommitted CAD draft/feature preview, but ribbon/menu publish paths call Sync::run directly. Unify all publish entry points and verify pending edit protections in subsequent 12 business stage. No change to lock/publish semantics in this localization-only stage.
- Some existing VO and material options are bounded estimates rather than design verification; no additional solver or pricing authority claimed here.
