# UI04A command-icon coverage / 图标操作覆盖清单
This is an incremental review, not a declaration that all 12 modules have been converted. UI04A converts shared controls and selected actual 01–03 actions. `UI_ACTION_HELP.tsv` is the authoritative bilingual help registry: stable original command label, English name, function, operation steps and concrete example. The registry explicitly lists 135 keys (some are shared across modules). Unsupported/unreviewed Ribbon actions retain the previous labels until their own review. Menu entries, tree navigation, numeric inputs, status values, source names and field labels remain readable text; menu labels are not treated as an icon-only action row.
本批已改的操作图标不持续显示名称；悬停显示名称，悬停保持 Shift 或 Alt（macOS Option 对应的 egui Alt 修饰位）显示功能、操作指南、功能示例。无点击不执行。保留现有业务检查、禁用状态、键盘快捷键、聚焦描边和 egui Button 语义名称；未声称实际屏幕阅读器或 macOS 原生验收。

| Workspace | UI04A actual coverage | Pending review (not converted or not exhaustively audited) |
|---|---|---|
| Shared | Standard top icons, AI task opener, workflow complete/skip/back/reopen/save, industry shortcut/flyout, viewport HUD, task/manager pane icon rails, bottom language/unit/grid/snap toggles. Existing textual menu and tree navigation preserved. | File/dialog panels, generic proposal/manager/delivery/recovery and welcome windows, secondary small actions, dynamic buttons, remaining icon duplicates and screen-reader OS test. |
| 01 Sketch | Primary Ribbon: sketch pick, dimension, line/rectangle/centre rectangle/circle/arc/slot/polygon/spline/text/reference point/trim, advanced curves flyout, relations, fillet/chamfer/offset/extend/split/mirror/pattern, convert, apply/finish, extrusion preview, DXF. CAD panel: profile diagnostic, apply/finish, extrude/cut, discard. | Advanced curve submenu remains textual menu. Control point and equation editors, parameter add/delete, undo/redo within sketch pane, dimensions, library actions and other modal/secondary controls. |
| 02 Model | Main Ribbon feature/section-array commands, undo/redo, sketch/history/reference/preset/export flyouts; main feature confirm/cancel actual buttons with disabled check. | Model history panel, rebuild dialogs, auxiliary feature options, component tree context menus retained; secondary action panes. |
| 03 Drawings | Main Ribbon new page, standard/projection/section/detail/quad views, dimension and annotation tools, tables/palette, DXF/return to 3D. Actual palette review/check/export/save, issue preview/confirm/cancel/export/verify. | Remaining auxiliary palette operations, canvas tool controls, title/revision controls, note placement and context dialogs. |
| 04 Properties | Common shell only. | All module-specific Ribbon, material binding/clear/classification and batch review/confirm/audit controls. |
| 05 Analysis | Common shell only. | Case setup, run/stale status, result export and boundary controls. |
| 06 Assembly | Common shell only. | Insertion, independent occurrence/transform/preview/confirm, mate and collision controls. |
| 07 4D | Common shell only. | Imported schedule, activity/paths, reviewed rebind, simulation and static/dynamic collision actions. |
| 08 QTO | Common shell only. | Rules, commercial quantity/rounding, composite, preview/confirm/audit and pagination actions. |
| 09 Costing | Common shell only. | Fee/tax/FX/standards, BOQ export and risk/maintenance actions. |
| 10 Audit | Common shell only. | Thresholds, evidence, audits, frozen snapshots, internal delivery actions. |
| 11 Variations | Common shell only. | Baseline, VO, alternatives and comparison/report actions. |
| 12 Collaboration | Common shell only. | Account, version/share, task/comment, local coordination, conflict workflows. |

Next review batches: finish remaining 01–03 panels and dialogs, then 04–06, 07–09, 10–12 and final all-surface audit. Do not equate static label inventory to actual executed behavior; verify real pointer click + hover/Shift/Alt, cancellation/locks/disable and source preservation in each batch.
