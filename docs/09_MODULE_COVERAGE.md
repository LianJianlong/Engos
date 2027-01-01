# 09 Costing core coverage ledger — 09A/B local candidates
| Business control | State / evidence |
|---|---|
| QTO → BOQ, source entity/CBS/unit/rate audit | Implemented and tested; quantity source and manual commercial override from 08B. |
| Standard pack switch | Mapping implemented; project rates/fees preserved; legacy multiplier shown as unconfirmed. Mapping table is a limited project helper, not full verified NRM/GB/CSI compliance library. |
| L/M/P/S Decimal rates, regional adjustment and currency | Implemented with project factor and explicit FX basis/date, strict conversion and partial pricing warnings; vendor rates remain user inputs, no live market feed. |
| Fixed / daily / direct / running-subtotal / final-tax-subtotal / explicit fee dependencies | Implemented, exact examples 09A; cycles/invalid references all-or-nothing refused. Fixed/day USD by declared basis, not automatically current imported P6 dates. |
| Fee/FX edit and approval | Actual isolated preview/confirm, evidence, stale rejection, ECP audit, fee previous-version restore. Unconfirmed drafts omitted from committed save with warning. |
| Quantity/cost/FX and carbon distinction | Implemented 08B/09B; carbon estimate original measured + material allowance × factor with separate line provenance; FX does not erase existing carbon estimate. No product EPD claim. |
| CSV BOQ, fee/price audit JSON, notes | Implemented and tested; old column positions preserved, source currency/rate/factor/FX appended; 26 columns per row. |
| Budget threshold and uncertainty | Incomplete pricing refuses budget confirmation. Fixed-factor risk estimates are not statistical P80/P90. Project-configured thresholds/audit are next module 10 work. |
| Remaining | Verified standard item library, contract-specific measured and procurement quantities, actual supplier quotation/import/revision matching, tax law validation by user, date/rate source verification, detailed risk distribution and lifecycle/OPEX modeling, imported P6 billing-day contract linkage, native Mac/Windows interaction verification. |

R17Q closes the bounded local supplier-return matching gap for reviewed NRM2 WS11 groups: blank RFQ CSV with full IDs, quantities and version digests, explicit user-entered quote/withdrawal, replay refusal after group or quote-register revision change, actual file SHA rechecked at confirmation. Source records remain historical. No outbound supplier interaction, automatic live pricing, complete work-section library or tender certification.
