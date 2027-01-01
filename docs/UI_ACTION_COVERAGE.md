# UI04A–E command-icon coverage / 图标操作覆盖清单
This is an incremental review, not a declaration that all 12 modules have been converted. UI04A converted shared controls and initial 01–03 actions. UI04B extended reviewed 01–03 secondary panels and the 04–06 main ribbons and transaction controls. UI04C extends 07–09 ribbons, sidebar actions, transaction and export buttons and the shared delivery preview. UI04D extends reviewed 10–12 primary/secondary workflows and shared candidate, recovery and welcome operations. UI04E extends secondary controls, actual welcome interaction, industry and quick-fee flyout icon rows, display/task panels, model export and form operations. `UI_ACTION_HELP.tsv` is the authoritative bilingual help registry: stable original command label, English name, function, operation steps and concrete example. The registry explicitly lists 653 keys as of R17R (some are shared across modules). Unsupported/unreviewed Ribbon actions retain the previous labels until their own review. Menu entries, tree navigation, numeric inputs, status values, source names and field labels remain readable text; menu labels are not treated as an icon-only action row.
已改的操作图标不持续显示名称；悬停显示名称，悬停保持 Shift 或 Alt（macOS Option 对应的 egui Alt 修饰位）显示功能、操作指南、功能示例。无点击不执行。保留现有业务检查、禁用状态、键盘快捷键、聚焦描边和 egui Button 语义名称；未声称实际屏幕阅读器或 macOS 原生验收。

| Workspace | UI04A–B actual coverage | Pending review (not converted or not exhaustively audited) |
|---|---|---|
| Shared | Standard top icons, AI task opener, workflow complete/skip/back/reopen/save, industry shortcut/flyout, viewport HUD, task/manager pane rails, bottom language/unit/grid/snap. B adds project settings apply, manager edit/copy/delete confirmation, report copy, tree visibility/source/history actions and context-aware names. | C adds delivery working/internal export, refresh/cancel and shared table expansion/playback; D adds shared proposal choice/confirm/cancel/undo/redo, guard return, recovery create/restore, welcome workspace actions and generic confirmation. E adds parameter row apply, task close/display pane toggles, task view palette, library item identity, save-as/open form and custom fields; actual welcome widget exercised. Screen-reader OS test remains. File/context-menu entries remain text intentionally. |
| 01 Sketch | Primary Ribbon + B actual secondary panel actions: profile check, edit apply/cancel, undo/redo/fit, reset XY, rename, save/delete parameter, bind/unbind, delete, new sketch, main apply/finish/extrude/cut/discard. Named sketch and parameter rows remain readable selectors. Distinct Sketch workspace/extend/split glyphs. | Audit command/dialog routes outside reviewed panels; contextual menus remain textual, selectable/list entries preserve identity. |
| 02 Model | Main Ribbon and feature confirm/cancel; B start-at-top, cancel-to-sketch, rebuild preview/commit/cancel, selected history restore and source navigation, component action icons. | E adds model DXF/view palette and reference DXF reconstruction, import/open and save-as controls. File format menu entries remain readable text. |
| 03 Drawings | Main Ribbon and review/check/export/save/issue actions; B fit/zoom/undo/redo/select, current scope button, section/detail generation, remove auxiliary, annotation placement, repick/reassociate with target, move/delete, add revision, paging. | Audit other dynamic candidate/dialog surfaces; text mode selectors, projection/table choices, numeric inputs and menu entries remain. |
| 04 Properties | B primary Ribbon, main legacy paired-tag/clear/assign, material edit preview/confirm/cancel/discard, batch scope/rule preview/refresh/confirm/cancel. | B also converts locate-draft, custom material/key add/remove, rule priority/add and partial-tag test. Audit other shared dialogs; textual menu commands/field selectors retained. |
| 05 Analysis | B primary Ribbon, run/clear, selection of supported analysis domains, current result and historical case export buttons. | E adds analysis drawer export icons; menu examples and numeric selectors remain text. |
| 06 Assembly | B primary Ribbon both source/instance modes, actual source placement preview/confirm/cancel, instance rotation/group/insert/copy/move/rebind/fix/suppress/delete/mate preview, transaction confirm/cancel and undo/redo/export. | B also converts source clearance condition add/delete/export. E adds persistent pattern start/preview/cancel and source clearance refresh; menu entries and field selectors remain. |
| 07 4D | C source/compatibility ribbons; P6/MS Project preview, action/path editing, explicit reviewed rebinding, timeline, static and dynamic scan/seek/export; compatibility independent activity edit/preview/confirm/cancel/baseline/progress and legacy timing/actuator reference actions. | External real schedule is not replaced by compatibility plan; text schedule/waypoint inputs, source selection, named bookmarks and menu entries remain. E iconifies legacy dependency-replan action without changing imported schedule. |
| 08 QTO | C main measurement ribbon, export/recalc/paging/isolate, opening rule/physical-commercial traces, manual batches, composite external evidence, precision policy previews/confirm/cancel/exports. | Audit any additional shared dialogs/report windows; text measurement policy selectors/labels retained. |
| 09 Costing | C main Ribbon including distinct standard-package glyphs, fixed-risk and maintenance estimate help; CBS/custom fees, cost refresh, pricing/FX basis and fee dependency-rule editor, preview/confirm/cancel/audit export and shared delivery release buttons. | E converts five quick-fee flyout operations to icons with no direct commit; currency codes, fee names, rate fields and menu entries remain text. |
| 10 Audit | D threshold editor, preview/confirm/cancel, evidence freeze and export, findings navigation, issue assignment/submit/return/verify, report/review and Ribbon. | Audit residual shared dialogs and repeated glyph distinction. Threshold labels, evidence and status remain text. |
| 11 Variations | D baseline candidate and archive, VO compare/freeze/export, material evidence/alternatives/selection/sort and Ribbon. | Residual task windows and contextual routes. Actual candidate/material names and numeric input remain text. |
| 12 Collaboration | D local account login/register/logout, share/pull/compare/lease/commit/backup, task and reply/submit/return/close transactions and Ribbon. | Shared menu items remain text; no network collaboration or OS-level accessibility certification. |

UI04E residual sweep: all direct static/dynamic Ribbon keys reviewed against registry; remaining direct text button calls occur in menu/flyout command listings (CAD operation and history lists, properties/analysis examples, assembly/template menus, file/format/OBJ menus, manager context menus, viewport orientation menus, sync menu), intentionally readable text. Selection lists, checkboxes, menu titles and identities remain textual. Industry icon rows now explicitly identify legacy draft rectangles/outer dimensions; geometry, QTO formulas and review rules unchanged. R14A replaces legacy box-girder outline entry with explicit X-axis open-ended, uniform-wall rectangular geometry preview/confirmation; old records remain pending. R14B replaces all legacy vertical-tank template routes with Z-axis, flat-bottom/open-top 256-facet shell preview and explicit separate capacity; other template physical claims remain later work. Further residual review: repeated glyph distinction and any generated controls not found by inventory; screen-reader and macOS native verification not done. Do not equate static label inventory to executed behavior or claim complete platform-wide coverage.

R17I: 09 scoped NRM2 group quote table: generate, preview, confirm, cancel and existing export use semantic icon controls; hover/Shift/Alt use localized help entries. Actual native Mac Option not verified.

R17J 11 scoped NRM2 valuation baseline, comparison, freeze, cancel and export use semantic icon controls with bilingual action help.

R17K 10 scope review preview, freeze, cancel and scoped package export use semantic icon controls and bilingual guidance.

- R17L 12C: project membership ribbon/tree, enable preview, member change preview, confirmation and cancel use icon-only bilingual help. Existing shared operation controls retain transaction checks; membership restrictions are scoped to local SQLite, not direct file access.

- R17M 12D: separate icon-only ribbon, send/receive preview, confirm/cancel; local path and SHA fields are explicit text inputs, sender/receiver mode selectors are named; prior history/task panel layout retained.

- R17N: 01/02/04/08 NRM2 beam and square-column choices are named selectors (not action text); existing preview/confirm/cancel/export icon controls and bilingual help reused. New faces available only for beam/column targets.

- R17O 07: existing dynamic scan/export icons now report distinct sampled and bounded continuous translation evidence; no new text action.
- R17P 03: fixed-X and fixed-Y vertical section actions use distinguishable section/plane icon controls and independent bilingual detailed help.
- R17Q 09: RFQ export and returned-CSV preview icon controls; same existing semantic quote confirm/cancel; local path and codes remain explicit field text.
- R17R 11: independent alternative new-copy, preview, confirm/cancel and export are icon-only with bilingual detailed help; alternative names and history selection remain readable text.

R18A adds 8 explicit bilingual keys: group, 4 independent sketch transforms and their preview/confirm/cancel. Actual original vector action controls; standard hover / Shift or Alt (Option mapping) help. Selection and numeric labels remain text. Old registry 653 -> 661 keys; not a business completion count.

R18B adds 5 explicit bilingual keys: line boundary edit group, two-line fillet/chamfer and finite-boundary extend/trim. Uses original vector controls and R18A protected preview/confirm/cancel. Registry 661 -> 666, not completion percentage.

R18C adds 5 explicit bilingual keys: selection-set group and 4 actions (move/copy/arbitrary-line mirror/rectangular array). 666 -> 671. Selection checkboxes are explicit geometry selection, not hidden actions; local numeric labels remain readable.

R18D adds 2 explicit bilingual keys: actual solid intersection and confirm/consume. 671 -> 673. Actual original vector action controls and standard hover / Shift or Alt help; source-coordinate physical evidence separate from formal BOQ.

R18H–K add fourteen explicit bilingual actions for independent layout, PDF export/archive, physical paper size and exact linked leader notes (including apply/cancel/reselect). Each uses icon-only controls with ordinary hover and Shift/Alt detailed help. Selection labels and physically meaningful numbers stay readable; not a claim of full CAD drawing capability.

R18L adds five original icon-only bilingual action-help entries for the genuine optional local FreeCAD TechDraw compute/review/cancel pipeline and explicit native projection restoration. The current supported end-to-end business scope is one verified native solid; no blanket claim of complete FreeCAD functionality.

R19A adds eight icon-only bilingual help entries for actual optional local FreeCAD Sketcher/PlaneGCS global line-constraint editing, driving parameters, solve/confirm/cancel. True DOF, UUID conflict reporting and independent residual checks, not a blanket global CAD capability.

### R19B (candidate) — actual FreeCAD Part solids
New explicit opt-in kernel action and compute/confirm/cancel help; closed straight-line single material face (including explicitly closed interior holes if validated), Z prism or complete axis-aligned radial rectangle on one side of world X for full revolution; original native feature workflow preserved. Actual BRep is stored with source sketch UUID/version/hash, backend version, digest, valid solid count, independently reconciled area/volume/surface/bounds/readback. Native equivalent controls engineering quantity and IFC; STEP and TechDraw reopen persisted BRep. No arbitrary BRep, sweep or loft claim. Native geometry mutation that invalidates evidence blocks formal quantities/exchange; changing source marks feature stale, existing stored proof remains. Kernel parametric replay not implemented in this stage. No runtime fallback, no automatic installation.

### R19C — genuine FreeCAD Assembly fixed-frame solve
Independent occurrence workspace, actual native Assembly solver, one grounded verified full rectangular solid and one free full rectangular solid; zero world-Z orientation, explicit local origin frames and exact relative offset, no general rotational/kinematic solver claim. Source UUID/hash and version checks, stable joint UUID, actual returned status and world poses, independent exact coordinate and material-volume checks. Candidate collisions block commit, source locks/stale state refuse, explicit release preserves poses and audit; mutations cannot silently bypass a fixed relation. Source design and BOQ unchanged, imported motion scene sees the new independent occurrence world positions. FreeCAD module/Ext directories must be available; no automatic installation.

### R19D — actual FEM screening
Optional FreeCAD FemMesh and Fem mechanical result object, real scikit-fem/SciPy 3D tetrahedral linear elasticity, verified full rectangular native or equivalent straight-line Part solid; fixed X-min face and uniformly distributed positive axial traction on X-max face, explicit user-supplied E, Poisson ratio, material basis and displacement limit, small strain. Real node/connectivity, displacement vectors, integrated material volume, reactions/residuals, source geometry/material/version and solver identities independently validated. Actual 2D top mesh from 3D solved nodes, no fabricated stress/contour, no general load/contact/plasticity/certification claim. Freeze valid under-limit or over-limit result, stale/failed candidate blocks completion/current audit, prior results immutable; explicit archival event with reason; original JSON export. Direct local optional FreeCAD and scikit-fem dependencies, no automatic install or solver fallback; CalculiX not claimed. Current source change, missing environment, or unsupported shape refuse. Linux tests only.

### R20A module 04
- Material library: blank JSON template, preview/confirm/cancel additive catalog, exact source digest, duplicate and reserved-authority refusal.
- Working component register: locate by UUID and non-overwriting JSON export; current project source attributes, not formal BQ.
- Both language tool labels and Shift/Alt help use shared icon semantics; original material assignment transaction remains separate.

### R20B module 04
- Add/remove typed field drafts, preview and confirm immutable project attribute template, preview and confirm scoped descriptive assignments, cancel.
- Text/exact decimal/unit and Boolean required values, locked/reference/stale candidate refusal, ECP and report metadata; no physical material, model parameter or NRM2 rule changes.
- Scope current source/storey/group/category; shared icon and bilingual modifier help. Formal IFC property set mapping, layered constituent materials and additional authoritative data remain separate.

### R20C module 04
- Catalog add/review revision mode: explicit source and prior audit SHA, distinct per-material version, affected source scope, complete field differences, actual mass/direct estimate/carbon review, lock/reference/stale and repeated-version refusal.
- Shared preview/confirm/cancel icon semantics; no new authority inheritance, no automatic assignment or category/measurement-unit changes.

### R21A–C module 05
- Actual Tet4 element stress tensors, von Mises and normalized shape quality verified independently; unaveraged actual top-face stress plot, explicit optional stress limit.
- Any verified rectangular full end face fixed, opposing signed normal pressure in MPa or resultant in N; independently checked area/displacement/reaction and strain, no free rigid-body or general transverse/contact claims.
- Independent named current FEM case history, explicit two-mesh sensitivity preview/confirm/cancel/export with same-source and matching-input checks, stale or failed review guard; not convergence proof. Actual bilingual icon modifier help.

R22A: New Sketch now opens the real workplane page with XY/XZ/YZ choice for new empty sketches, explicit missing-axis offset, in-plane U/V origin and rotation. Existing sketch identities/plane remain locked. Standard Extrude on XZ/YZ routes to genuine FreeCAD normal solid candidate, complete axis-aligned vertical rectangles only; native legacy horizontal features refuse non-XY sources. DXF actual WCS linework and old XY unchanged. See R22A_ORTHOGONAL_SKETCH_PLANES.md.

R22B: Existing fixed-frame compute/confirm/cancel and targeted release actions now perform shared-ground simultaneous fixed-frame solve, exact prior-relation checks, duplicate mover/loop refusal and separately retained history for the selected ground component. Not general mechanisms/DOF. See R22B_SHARED_GROUND_FIXED_FRAME_SCOPE.md.

R22C: All-active independent instance clearance (2–64) explicit positive threshold; compute, cancel, freeze, export immutable JSON, explicit reasoned retirement. Distinguishes exact box, numerical layer and bounds-only REVIEW; current review stale/failure blocks 06 and fresh 10, without changing QTO or imposing default requirement. See R22C_BATCH_CLEARANCE_SCOPE.md.

- R23A: 07 external plan revision, batch retain unchanged or reviewed per-action retain/remove, preview/confirm/cancel; bilingual icon help, no automatic name/UID remap.

- R23B: one external UID → 2–32 explicitly selected target UUIDs, install/remove or relative displacement path resolved per world origin; atomic preview/confirm/cancel, duplicate and conflict gates, bilingual icon help, no scheduling/name mapping.

- R24A: module 08 WS15 scoped fabrication mapping (selected member, preview, confirm, cancel, member UUID locate, editable export); action help in Chinese and English. Work group collapse labels, quantity and text inputs remain text. Broader WS15 geometry/erection/pricing are not supported.
- R24B: module 08 WS11 BBS file import, blank editable TSV export, explicit file evidence detach; existing confirm/cancel controls remain. Original UTF-8 bytes + SHA and UUID verified on reopened ECP. Arbitrary spreadsheets/macros/other file schemas are not supported.
- R25A: module 09 independent WS15 quote rows, preview/confirm/cancel/export. Actual explicit all-in or four-component direct rate and source/date/currency/quantity binding; no implied amount, incomplete scope and formal WS11 boundaries stay separate.
- R25B: local original WS15 RFQ TSV export/returned candidate preview; strict file/project/registered scope/member quantity/hash validation, confirm/cancel via existing WS15 actions. Historical price-only comparison on identical current quantity basis, not contractual VO.

R26A: 10 WS15 independent scoped review tree; preview, freeze, cancel, export with bilingual name/function/guide/example. Scope evidence only, not whole-project release.

R26B: offline WS15 scope verifier, independently provided manifest SHA, strict file list, actual ECP and frozen-date quantity/rate replay; no project replacement.

R27A: 11 WS15 independent estimate baseline and grouped change difference, original confirmed quote events; preview/cancel/acknowledge/freeze/export; no contractual approval.

R27B: 11 local WS15 change-review register, add/submit/return/revise/review, current-source safeguards, immutable history, local export and bilingual actions; non-additive, non-contractual.

R28A: 12 offline task review request with current submitted task, creator/access checks, complete hash-linked task history and up to 8 actual source ECPs; receiver validates independent SHA and saves receipt without replacing active project. Engos-specific, no BCF/API/identity claim.

R28B: detached local recipient review recommendation and SHA-anchored response; originating task creator previews/confirms attachment to separate review evidence table, validates issued request/current task and source version; no automatic task mutation/closure or identity claim.
