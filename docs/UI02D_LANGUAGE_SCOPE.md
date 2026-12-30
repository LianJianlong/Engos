# UI02D 09–10 bilingual controls / operation UI
Base: UI02C. No financial formula/data migration or source export rewriting is intended.
- Cost summary, fees, charging-day controls, standard/currency controls, BOQ notes and cost table headings; fee type/basis units switch without altering user fee names or stored Decimal values.
- Audit rules, navigation/reconciliation, review modal controls; recognized app-owned cost/constraint diagnostics translated. User component names, material IDs, source records and underlying CSV/HTML report bytes preserved. Some legacy/unrecognized engine diagnostic variants, pack descriptions and generated external report narratives remain original; this is not complete software-wide bilingual certification.
- Synthetic example: 1 m³ × USD100/m³, fixed20, 10/day ×10, direct 5%=5, subtotal225, hypothetical tax10%=22.50, total247.50. UI adds user-named 10% direct fee.
- **Unresolved existing business defect**: the custom fee is appended after tax; current running-subtotal tax does not incorporate the added 10, returning 257.50 vs 258.50 if full non-tax subtotal is intended. This is a captured negative acceptance example for subsequent 09 business refinement, not a validated tax estimate. No legal tax rate assumed. UI-only stage leaves existing algorithm unchanged.
- Fixed-factor risk estimates are not statistical P80/P90 simulations. Incomplete pricing blocks cost/carbon threshold confirmation. Project thresholds are user/project settings, not general code compliance.
- Actual offscreen egui UI tests; not native macOS/Windows certification.
