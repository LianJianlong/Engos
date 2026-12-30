# UI02B – Properties, analytical screening, assembly localization

Incremental candidate based on UI02A. This is a staged localization batch, not a
claim that every possible app display is bilingual. The underlying engineering
calculations, units, validation gates, ECP source records, histories and names are
not rewritten when the interface language changes.

| Module | Localized application surfaces | Actual engineering interactions exercised |
|---|---|---|
| 04 Properties | material overview and physical/chemical/electromagnetic/rates/carbon/custom fields, scope selection, paired classification, transaction dialog and rows, library controls, error and provenance captions | 2.4 m³ synthetic component, 2000→2500 kg/m³; 4800→6000 kg, direct cost 10080→12600 USD, 2.016→2.520 tCO₂e. Preview does not commit; actual English confirmation. Scoped 3-record classification preview: 2 updates, 1 locked, 3000 kg after confirmation. |
| 05 Analysis | supported domain/support/sample choices, load and plate boundaries, result metrics, source basis/limits, plots, probe, case history and export controls, analytical scope and unsupported-case diagnostics | Actual English run of 4m beam: 6 MPa, 0.4286 mm; short/deep beam refused, history retained. 1D plate thermal 50 W/m² / 600 W; corrosion loss 6 mm / residual 14 mm; conductor absorption 17.258147 dB. All synthetic screening, not FEM or certified engineering analysis. |
| 06 Assembly | design-position and mate panels, independent group/instance tree, preview and confirm, geometry basis and uncertainty, quantity distinction, collision and result drawer | Actual English insert/duplicate stable instance transaction: source 1 m³, separate instances 2 m³, CAD and project QTO unchanged, zero clashes for 1200 mm separation of 1000 mm boxes. |

App-generated transient batch rows contain deterministic Chinese and English
representations. Both preserve the original component/rule names and source IDs;
the plan equality check is independent of the selected language. Engine names,
scope warnings and source/quantity captions are translated for display when
known; archived engineering record/report payloads, material names, user-entered
assumptions, imported strings, IDs, internal standard codes and expressions
remain exact. A UI localization choice is not a request to modify engineering
documents or exported report language.

Known remaining work: 07–12 deeper UI (including NRM/BOQ and rule reports),
some shared file/OS dialogs, global app-owned report/error strings, and rare
conditional paths; not every string or dropdown permutation is individually
tested. No native macOS GUI verification. Screens shown are actual egui widgets
and model scenes through Linux offscreen test frames; expanded panel widths
illustrate long engineering results. The actual compact layout and business
regression suite remain available.
