# UI02A — CAD and drawing localization checkpoint

This is incremental work following the UI01R candidate. It is not a claim that the
whole software is bilingual. The shared UI language setting is independent of the
document, and toggling it must not change engineering calculations, revisions,
saved drawings, quantities, names or imported identifiers.

| Area | UI02A scope | Verification |
|---|---|---|
| 01 Sketch | Sketch library, workplane coordinates, entities and dimensions, parameters, constraints, profile checks and error messages | Real English controls, 100 × 60 mm profile, 6,000 mm², rejected open contour, unchanged document on toggle |
| 02 Model | Extrusion/cut/hole controls, preview and confirm, feature history and controlled rebuild, validation/error messages, stable IDs | Actual English extrusion and feature transaction, 0.000600 m³; previous model regression tests including replay, dependencies, invalid input and ECP |
| 03 Drawings | Sheet controls, explicit view insertion, section/detail, dimension types, GD&T selectors, issue/revision history, preview and export controls | Actual English drawing and issue controls; blank sheet retained; 03A/03B document and export regressions |
| Shared CAD UI | Component manager tree and context labels, viewport navigation and coordinate hints, app-owned CAD diagnostics/status | Real offscreen rendering through the application egui controls and dynamic diagnostic tests |

The static/dynamic term table `CAD_DRAWING_UI_EN.tsv` contains 838 rows including
some repeated keys whose final English wording supersedes earlier wording.
App-generated diagnostic templates preserve captured identifiers, numerical
strings, source names and explicitly nested reasons. User-entered content is
not translated by matching arbitrary names. The rendered engineering sheet,
saved notes/title block, persisted default object names and the source of a
frozen issue are document content; they are not rewritten when UI language
changes. A future explicit drawing-document-language option can be separate.
The present capture harness tests the real egui widgets offscreen, not native
macOS rendering.

## Remaining work — not part of this acceptance
- UI02B: deeper 04 Properties, 05 Analysis, 06 Assembly controls and business
  results/validation, including engineering scope warnings.
- Further staged localization: 07 Construction/Collision, 08 Quantities,
  09 BOQ, 10 Audit, 11 Variations, 12 Collaboration, import/export/file
  dialogs, miscellaneous shared dialogs/welcome screen, command results, and
  app-owned report texts. Retest ordinary and error states, including
  project-insensitive language persistence and source-value preservation.
- Dynamic diagnostics and rare conditional/OS dialog paths are not exhaustively
  tested. No certification of every UI string or native-platform layout.
