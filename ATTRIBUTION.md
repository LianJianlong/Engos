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
