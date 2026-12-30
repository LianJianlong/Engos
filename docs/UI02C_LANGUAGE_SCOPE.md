# UI02C – Construction simulation, collision and quantity takeoff

This independent stage follows UI02B and does not change calculation algorithms,
imported dates, source identities, path coordinates, project quantity or exported
historical document content. It localizes app-owned display labels and known
generated diagnostics; raw task names, source WBS, record IDs, user evidence, file
paths and exact quantities are intentionally not translated.

- 07 Construction simulation: P6 XER and Microsoft Project XML import/confirmation,
  read-only external date table, active task/model list, path waypoint fields,
  model action preview and confirmation, timeline controls, separate static and
  dynamic collision controls, geometry basis and sampled check limits. Legacy
  activity scheduling remains a compatibility branch, not the primary workflow;
  its major visible captions and generated diagnostics are also localized.
  Proprietary MPP not supported; no rescheduling. The sampled dynamic check is
  not a continuous clearance guarantee. Bounds-only candidates are explicitly
  labeled upper overlap bounds rather than proved solid intersections.
- 08 Quantity takeoff: summary, selections, classification redirect, rule and
  evidence forms, native wall/slab orientation, physical gross/net and commercial
  net quantities, opening depth and individual deductions, preview/confirm, rule
  staleness and errors, trace and CSV/JSON controls. Known QTO engine-generated
  diagnostics preserve raw component name/UUID. No blanket NRM2 claim or
  invented material/price. CAD net quantity already includes the committed void.
- Actual UI acceptance uses English and Chinese egui widgets with exact source
  data and synthetic known-answer geometry, not a native macOS GUI. Older
  regression suites preserve numeric behavior, source version integrity and ECP
  roundtrips. The interface locale is not a request to change exported document
  language, source record names or imported dates.

Remaining: 09–12 deeper UI, shared tool panels and file/OS dialogs, rare conditional
paths and generated report bodies. The scan covers known application literals
in 07/08 files, but does not prove every possible UI/OS code path bilingual.
The old 07A schedule remains compatible but is not the default construction
simulation workflow. 08B deeper manual/composite quantity review WIP remains
separate and not included.

## Synthetic acceptance evidence
- P6 planned source dates 2027-01-04 08:00–12:00; Microsoft Project scheduled
  dates match; summary activity skipped in XML. A 0→4000 mm translation yields
  2000 mm at 10:00. Static and 3600 s dynamic samples find one exact solid-box
  overlap of 1 m³ at 10:00, with calculated bounds center (2500,500,500) mm.
  Source schedule bytes, source model, QTO unchanged.
- 10×4×0.2 m wall: physical net 7.128 m³, former legacy commercial quantity
  7.2 m³, confirmed full deduction 7.128 m³. 6×4×0.3 m slab: unsupported
  until explicit XY-through-Z; with project 0.50 m² threshold, physical net
  6.825 m³ and commercial net 6.9 m³, actual opening depth 0.3 m. Both
  combined mass 27906 kg and synthetic direct cost 1402.8 USD.
- Generated diagnostic translations retain user-provided identifiers and
  source names. Tooltip evidence remains exact, with app-owned unconfirmed
  assumption caption translated.
