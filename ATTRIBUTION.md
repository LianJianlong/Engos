# EngCraft Attribution & Brand Isolation Policy

## Brand Independence
EngCraft is an independent engineering lifecycle platform. It uses **zero** logos, icons, artwork, or brand assets from SolidCraft (`LICENSE-BRAND`) or FieldCraft (`solidcraft-look`). All UI icons in `apps/web-shell` are original SVG primitives or MIT-licensed Lucide icons.

## Upstream Ecosystem Interoperability
- **SolidCraft** (`tangency-labs/solidcraft`, MIT OR Apache-2.0): Interoperable via JSON Command Scripts (`eng_core::solidcraft_bridge`) and decoupled `.ecp` project bundles.
- **FieldCraft** (`tangency-labs/fieldcraft`, MIT OR Apache-2.0): Interoperable via native FEA job recipes and Abaqus/Nastran/LS-DYNA solver decks (`eng-sim`).
- **Out-of-process Isolated Cloud Solvers** (never statically linked into Rust core):
  - OpenFOAM / Cantera (Chemical simulation worker containers)
  - Elmer FEM / OpenEMS (Electromagnetic simulation worker containers)
  - IfcOpenShell (Optional server-side IFC validation container)

## R16A material carbon source data
Finnish Environment Institute (Syke), CO2data building construction emissions database, official freely available JSON: https://co2data.fi/api/co2data_construction.json (release 1.01.012, published 2026-12-15; SHA256 248f8e8bbe9888d25f3e4b7957ccf44ddbf6482033c2aa2ba3c5869af27c2466). Database integration and use: https://www.syke.fi/en/environmental-data/calculators-and-tools/co2data-service. Resource field definitions: https://www.syke.fi/sites/default/files/documents/Environmental%20impact%20resource%20file%20specification%20for%20building%20construction.pdf.
Only factual selected records are embedded in the code: resource 7000000297 v1.01.008 derived conservative 3 kgCO2e/kg load-bearing steel (Steel R01.02 report), and 7000001107 v1.01.007 conservative 0.14 kgCO2e/kg with official conversion 2400 kg/m³, 336 kgCO2e/m³ ordinary ready-mix C35/45 (Concrete R01.06 report). These are generic Finnish material-stage estimates, not product EPDs or full building LCA. A1-A3 applies installed physical material; source specification treats construction waste under A5, not included. No automatic updates or retroactive replacements.
