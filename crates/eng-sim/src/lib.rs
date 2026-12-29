#![deny(clippy::float_arithmetic)]

//! Multi-Physics Simulation & Dynamics Engine (100% Zero-Float `rust_decimal::Decimal`).
//!
//! - Phase 2 (Physical First — FieldCraft Compatible):
//!     * Structural Static Bending / Axial Stress / Deflection (Euler-Bernoulli)
//!     * Steady-State Thermal Conduction & Heat Flux
//!     * Exports genuine Abaqus `.inp`, Nastran `.bdf`, MuJoCo MJCF `.xml`
//! - Phase 3 (Chemical & Electromagnetic — Containerized Solver Adapters):
//!     * Chemical: Corrosion Wall-Loss Lifetime, pH Compatibility + OpenFOAM/Cantera Case Deck
//!     * Electromagnetic: Shielding Effectiveness (SE dB), Skin Depth, Attenuation + Elmer `.sif` Deck

use eng_bim::EngineeringEntity;
use eng_core::EXACT_PI;
use eng_props::PropertyLibrary;
use rust_decimal::prelude::*;
use rust_decimal::{Decimal, MathematicalOps};
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SimulationDomain {
    PhysicalStructural,
    PhysicalThermal,
    ChemicalCorrosion,
    ElectromagneticEmc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulationRequest {
    pub entity_id: Uuid,
    pub domain: SimulationDomain,
    /// Applied uniform load (kN/m2) for structural, delta-T (K) for thermal,
    /// ambient pH for chemical, or frequency (MHz) for EM.
    pub load_param: Decimal,
    /// run_case: deflection ratio denominator, ambient °C, design years or shielding target dB.
    pub secondary_param: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContourSample {
    pub normalized_pos: Decimal,
    pub value: Decimal,
    pub ratio_to_limit: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulationResult {
    pub entity_id: Uuid,
    pub entity_name: String,
    pub domain: SimulationDomain,
    pub solver_backend: String,
    pub primary_metric_name: String,
    pub primary_value: Decimal,
    pub primary_unit: String,
    pub allowable_limit: Decimal,
    pub safety_factor: Decimal,
    pub secondary_metric_name: String,
    pub secondary_value: Decimal,
    pub secondary_unit: String,
    pub passed: bool,
    pub summary: String,
    pub contour_samples: Vec<ContourSample>,
    pub deck_filename: String,
    pub solver_deck_preview: String,
}

fn rdp(v: Decimal, dp: u32) -> Decimal {
    v.round_dp_with_strategy(dp, RoundingStrategy::MidpointAwayFromZero)
}

/// Executes simulation on an entity using its exact dimensions and Multi-Domain Property Library.
pub fn run_simulation(
    entity: &EngineeringEntity,
    prop_lib: &PropertyLibrary,
    req: &SimulationRequest,
) -> SimulationResult {
    let mut legacy = req.clone();
    match req.domain {
        SimulationDomain::PhysicalStructural => legacy.secondary_param = dec!(250),
        SimulationDomain::ElectromagneticEmc => legacy.secondary_param = dec!(60),
        SimulationDomain::PhysicalThermal => legacy.secondary_param = dec!(22),
        _ => {}
    }
    run_case(entity, prop_lib, &legacy, Support::Simple, true, 10)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Support {
    Simple,
    Cantilever,
    FixedEnds,
}

/// Uniform line load on a prismatic rectangular beam. Samples are analytic
/// stations, not a finite-element mesh. Validate user inputs before calling.
pub fn run_case(
    entity: &EngineeringEntity,
    prop_lib: &PropertyLibrary,
    req: &SimulationRequest,
    support: Support,
    gravity: bool,
    stations: u32,
) -> SimulationResult {
    let stations = stations.clamp(2, 100);
    let prop_id = entity.property_id.as_deref().unwrap_or("mat-steel-s355");
    let mat = prop_lib
        .get(prop_id)
        .cloned()
        .unwrap_or_else(|| prop_lib.profiles.values().next().unwrap().clone());

    let l_m = entity.dims.length.to_decimal_m().max(dec!(0.05));
    let w_m = entity.dims.width.to_decimal_m().max(dec!(0.02));
    let h_m = entity.dims.height.to_decimal_m().max(dec!(0.02));

    match req.domain {
        SimulationDomain::PhysicalStructural => {
            let load_kn_m2 = req.load_param.max(dec!(0.1));
            let e_mpa = mat.physical.youngs_modulus_mpa.max(dec!(100));
            let e_pa = e_mpa * dec!(1000000);
            let rho = mat.physical.density_kg_m3;
            let fy_mpa = mat.physical.yield_strength_mpa.max(dec!(0.1));

            // Distributed line load w (N/m) = load_kn_m2 * 1000 * w_m + self-weight
            let w_line = load_kn_m2 * dec!(1000) * w_m
                + if gravity {
                    rho * dec!(9.81) * w_m * h_m
                } else {
                    Decimal::ZERO
                };
            let h2 = h_m * h_m;
            let h3 = h2 * h_m;
            let ix = (w_m * h3) / dec!(12);
            let (moment_divisor, deflection_factor) = match support {
                Support::Simple => (dec!(8), dec!(5)),
                Support::Cantilever => (dec!(2), dec!(48)),
                Support::FixedEnds => (dec!(12), dec!(1)),
            };
            let m_max = (w_line * l_m * l_m) / moment_divisor;
            let sigma_max_mpa = if ix > Decimal::ZERO {
                ((m_max * (h_m / dec!(2))) / ix) / dec!(1000000)
            } else {
                Decimal::ZERO
            };

            let l4 = l_m * l_m * l_m * l_m;
            let denom = dec!(384) * e_pa * ix;
            let defl_mm = if denom > Decimal::ZERO {
                (deflection_factor * w_line * l4 / denom) * dec!(1000)
            } else {
                Decimal::ZERO
            };
            let ratio = req.secondary_param.max(Decimal::ONE);
            let allow_defl_mm = (l_m * dec!(1000)) / ratio;
            let sf = if sigma_max_mpa > dec!(0.0001) {
                (fy_mpa / sigma_max_mpa).min(dec!(99.9))
            } else {
                dec!(99.9)
            };

            let contour: Vec<ContourSample> = (0..=stations)
                .map(|i| {
                    let xi = Decimal::from(i) / Decimal::from(stations);
                    let shape = match support {
                        Support::Simple => dec!(4) * xi * (Decimal::ONE - xi),
                        Support::Cantilever => (Decimal::ONE - xi) * (Decimal::ONE - xi),
                        Support::FixedEnds => {
                            (dec!(6) * xi * (Decimal::ONE - xi) - Decimal::ONE).abs()
                        }
                    };
                    let s = shape * sigma_max_mpa;
                    ContourSample {
                        normalized_pos: rdp(xi, 2),
                        value: rdp(s, 2),
                        ratio_to_limit: rdp((s / fy_mpa).min(dec!(1.5)), 3),
                    }
                })
                .collect();

            let passed = sf >= dec!(1.5) && defl_mm <= allow_defl_mm;
            let restraints = match support {
                Support::Simple => "1, 1, 4\n2, 2, 3",
                Support::Cantilever => "1, 1, 6",
                Support::FixedEnds => "1, 1, 6\n2, 1, 6",
            };
            let deck=format!("*HEADING\nEngos beam template SI - {support:?}\n*NODE\n1,0,0,0\n2,{l_m},0,0\n*ELEMENT,TYPE=B31,ELSET=EALL\n1,1,2\n*MATERIAL,NAME=MAT\n*ELASTIC\n{e_pa},{}\n*BEAM SECTION,SECTION=RECT,ELSET=EALL,MATERIAL=MAT\n{w_m},{h_m}\n0,1,0\n*BOUNDARY\n{restraints}\n*STEP\n*STATIC\n*DLOAD\nEALL,PZ,-{w_line}\n*END STEP\n",mat.physical.poisson_ratio);

            SimulationResult {
                entity_id: entity.id,
                entity_name: entity.name.clone(),
                domain: req.domain,
                solver_backend: "FieldCraft Pure-Rust Exact-Decimal Structural Solver".into(),
                primary_metric_name: "Peak bending stress".into(),
                primary_value: rdp(sigma_max_mpa, 2),
                primary_unit: "MPa".into(),
                allowable_limit: mat.physical.yield_strength_mpa,
                safety_factor: rdp(sf, 2),
                secondary_metric_name: format!("Peak deflection (Limit L/{ratio} = {} mm)", rdp(allow_defl_mm, 1)),
                secondary_value: rdp(defl_mm, 2),
                secondary_unit: "mm".into(),
                passed,
                summary: format!(
                    "{support:?} | gravity={gravity} | Material: {} | SF = {} (req >=1.50) | Deflection = {} mm / {} mm | {}",
                    mat.name,
                    rdp(sf, 2),
                    rdp(defl_mm, 2),
                    rdp(allow_defl_mm, 1),
                    if passed { "PASS" } else { "FAIL - Increase section depth or upgrade material" }
                ),
                contour_samples: contour,
                deck_filename: format!("{}_fieldcraft_abaqus.inp", sanitize(&entity.name)),
                solver_deck_preview: deck,
            }
        }
        SimulationDomain::PhysicalThermal => {
            let delta_t = req.load_param.max(dec!(1));
            let k = mat.physical.thermal_conductivity_w_mk;
            let thickness = w_m.min(h_m);
            let q_flux = (k * delta_t) / thickness;
            let u_val = k / thickness;
            let t_ambient = req.secondary_param;
            let t_max = t_ambient + delta_t;
            let limit_flux = dec!(120);

            let contour: Vec<ContourSample> = (0..=stations)
                .map(|i| {
                    let xi = Decimal::from(i) / Decimal::from(stations);
                    let temp = t_ambient + delta_t * (Decimal::ONE - xi);
                    ContourSample {
                        normalized_pos: rdp(xi, 2),
                        value: rdp(temp, 2),
                        ratio_to_limit: rdp((temp / dec!(80)).min(dec!(1.5)), 3),
                    }
                })
                .collect();

            let passed = q_flux <= limit_flux;
            let deck = thermal_template(
                entity,
                &mat.name,
                &mat.physical.thermal_conductivity_w_mk,
                t_max,
            );

            SimulationResult {
                entity_id: entity.id,
                entity_name: entity.name.clone(),
                domain: req.domain,
                solver_backend: "FieldCraft Pure-Rust Exact-Decimal Steady Thermal Solver".into(),
                primary_metric_name: "Conductive Heat Flux".into(),
                primary_value: rdp(q_flux, 2),
                primary_unit: "W/m2".into(),
                allowable_limit: limit_flux,
                safety_factor: rdp((limit_flux / q_flux.max(dec!(0.01))).min(dec!(99)), 2),
                secondary_metric_name: "Peak Surface Temperature / U-Value".into(),
                secondary_value: rdp(t_max, 2),
                secondary_unit: format!("°C (U={} W/m²K)", rdp(u_val, 2)),
                passed,
                summary: format!(
                    "Thermal k={} W/mK over {}mm | Flux={} W/m² | Peak={}°C",
                    k,
                    rdp(thickness * dec!(1000), 0),
                    rdp(q_flux, 2),
                    rdp(t_max, 1)
                ),
                contour_samples: contour,
                deck_filename: format!("{}_thermal_nastran.bdf", sanitize(&entity.name)),
                solver_deck_preview: deck,
            }
        }
        SimulationDomain::ChemicalCorrosion => {
            let env_ph = req.load_param;
            let years = req.secondary_param.max(dec!(1));
            let base_rate = mat.chemical.corrosion_rate_mm_yr;
            let ph_in_range = env_ph >= mat.chemical.ph_min && env_ph <= mat.chemical.ph_max;
            let accel = if ph_in_range { dec!(1.0) } else { dec!(4.5) };
            let total_loss_mm = base_rate * accel * years;
            let allow_loss_mm = dec!(2.0);
            let sf = if total_loss_mm > dec!(0.0001) {
                (allow_loss_mm / total_loss_mm).min(dec!(99))
            } else {
                dec!(99)
            };
            let passed = ph_in_range && total_loss_mm <= allow_loss_mm;

            let contour: Vec<ContourSample> = (0..=stations)
                .map(|i| {
                    let yr_frac = Decimal::from(i) / Decimal::from(stations);
                    let loss = total_loss_mm * yr_frac;
                    ContourSample {
                        normalized_pos: rdp(yr_frac, 2),
                        value: rdp(loss, 3),
                        ratio_to_limit: rdp((loss / allow_loss_mm).min(dec!(1.5)), 3),
                    }
                })
                .collect();

            let deck = format!(
                "/* OpenFOAM / Cantera Isolated Chemical Worker Case */\nFoamFile {{ version 2.0; format ascii; class dictionary; object chemicalTransportDict; }}\nentity          \"{}\";\nmaterial        \"{}\";\ncomposition     \"{}\";\niso12944Class   \"{}\";\nambientPH       {};\nserviceYears    {};\ncorrosionRate   {}; // mm/yr\n",
                entity.name, mat.name, mat.chemical.composition, mat.chemical.iso12944_corrosion_class, env_ph, years, rdp(base_rate * accel, 4)
            );

            SimulationResult {
                entity_id: entity.id,
                entity_name: entity.name.clone(),
                domain: req.domain,
                solver_backend: "Analytical corrosion estimate".into(),
                primary_metric_name: format!("{}-Year Cumulative Corrosion Loss", rdp(years, 0)),
                primary_value: rdp(total_loss_mm, 3),
                primary_unit: "mm".into(),
                allowable_limit: allow_loss_mm,
                safety_factor: rdp(sf, 2),
                secondary_metric_name: "pH Chemical Stability Window".into(),
                secondary_value: env_ph,
                secondary_unit: format!(
                    "pH (Safe {}-{})",
                    mat.chemical.ph_min, mat.chemical.ph_max
                ),
                passed,
                summary: format!(
                    "ISO 12944 {} | {} | {} mm loss in {} yrs ({})",
                    mat.chemical.iso12944_corrosion_class,
                    if ph_in_range {
                        "pH Compatible"
                    } else {
                        "pH ATTACK ACCELERATED 4.5x"
                    },
                    rdp(total_loss_mm, 3),
                    rdp(years, 0),
                    if passed {
                        "PASS"
                    } else {
                        "FAIL - Upgrade to 316L or C5 coating"
                    }
                ),
                contour_samples: contour,
                deck_filename: format!("{}_openfoam_chem.dict", sanitize(&entity.name)),
                solver_deck_preview: deck,
            }
        }
        SimulationDomain::ElectromagneticEmc => {
            let freq_mhz = req.load_param.max(dec!(0.001));
            let freq_hz = freq_mhz * dec!(1000000);
            let sigma = mat
                .electromagnetic
                .electrical_conductivity_s_m
                .max(dec!(0.0001));
            let mu_r = mat.electromagnetic.relative_permeability.max(dec!(1));
            // mu_0 = 4 * pi * 1e-7
            let mu_0 = dec!(4) * EXACT_PI * dec!(0.0000001);
            // omega * mu * sigma = 2 * pi * f * mu_0 * mu_r * sigma (compute in scaled safe units to prevent overflow)
            let denom_scaled =
                (dec!(2) * EXACT_PI * freq_mhz) * (mu_0 * dec!(1000000)) * mu_r * sigma;
            let skin_depth_m = if denom_scaled > Decimal::ZERO {
                (dec!(2) / denom_scaled).sqrt().unwrap_or(dec!(0.001))
            } else {
                dec!(0.01)
            };
            let skin_depth_mm = skin_depth_m * dec!(1000);
            let wall_t_m = dec!(0.002);
            let absorption_db =
                (dec!(8.686) * (wall_t_m / skin_depth_m.max(dec!(0.000001)))).min(dec!(90));
            let base_se = mat.electromagnetic.shielding_effectiveness_db;
            let total_se_db = (base_se * dec!(0.65) + absorption_db * dec!(0.55)).min(dec!(125));
            let req_se_db = req.secondary_param.max(Decimal::ONE);
            let passed = total_se_db >= req_se_db;

            let contour: Vec<ContourSample> = (0..=stations)
                .map(|i| {
                    let depth_frac = Decimal::from(i) / Decimal::from(stations);
                    let exponent =
                        -(depth_frac * (wall_t_m / skin_depth_m.max(dec!(0.00001))).min(dec!(6)));
                    let atten = exponent.exp() * dec!(100);
                    ContourSample {
                        normalized_pos: rdp(depth_frac, 2),
                        value: rdp(atten, 2),
                        ratio_to_limit: rdp((atten / dec!(100)).min(Decimal::ONE), 3),
                    }
                })
                .collect();

            let deck = format!(
                "! Elmer FEM Isolated Electromagnetic Solver Input File (.sif)\nHeader\n  Mesh DB \".\" \"{}\"\nEnd\nSimulation\n  Simulation Type = Steady state\n  Angular Frequency = {}\nEnd\nMaterial 1\n  Name = \"{}\"\n  Electric Conductivity = {}\n  Relative Permeability = {}\n  Relative Permittivity = {}\nEnd\nSolver 1\n  Equation = \"WhitneyAVHarmonicSolver\"\n  Procedure = \"MagnetoDynamics\" \"WhitneyAVHarmonicSolver\"\nEnd\n",
                sanitize(&entity.name),
                rdp(dec!(2) * EXACT_PI * freq_hz, 2),
                mat.name,
                mat.electromagnetic.electrical_conductivity_s_m,
                mat.electromagnetic.relative_permeability,
                mat.electromagnetic.relative_permittivity
            );

            SimulationResult {
                entity_id: entity.id,
                entity_name: entity.name.clone(),
                domain: req.domain,
                solver_backend: "Analytical EM estimate".into(),
                primary_metric_name: format!(
                    "EMC Shielding Effectiveness @ {} MHz",
                    rdp(freq_mhz, 1)
                ),
                primary_value: rdp(total_se_db, 1),
                primary_unit: "dB".into(),
                allowable_limit: req_se_db,
                safety_factor: rdp(total_se_db / req_se_db, 2),
                secondary_metric_name: "Electromagnetic Skin Depth (δ)".into(),
                secondary_value: rdp(skin_depth_mm, 4),
                secondary_unit: "mm".into(),
                passed,
                summary: format!(
                    "SE = {} dB (target >= {req_se_db} dB) | Skin depth δ = {} mm | {}",
                    rdp(total_se_db, 1),
                    rdp(skin_depth_mm, 4),
                    if passed {
                        "PASS (estimate)"
                    } else {
                        "FAIL - Add Copper/Steel EMC Shield"
                    }
                ),
                contour_samples: contour,
                deck_filename: format!("{}_elmer_em.sif", sanitize(&entity.name)),
                solver_deck_preview: deck,
            }
        }
    }
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

pub fn generate_abaqus_inp(
    e: &EngineeringEntity,
    mat_name: &str,
    youngs_mpa: &Decimal,
    poisson: &Decimal,
    pressure_kn_m2: Decimal,
) -> String {
    format!(
        "*HEADING\nEngCraft -> FieldCraft / Abaqus Structural Deck: {}\n*NODE\n1, {}, {}, {}\n2, {}, {}, {}\n*ELEMENT, TYPE=B31, ELSET=EALL\n1, 1, 2\n*MATERIAL, NAME={}\n*ELASTIC\n{}, {}\n*STEP, NAME=STATIC_LOAD\n*STATIC\n*DLOAD\nEALL, PZ, {}\n*END STEP\n",
        e.name,
        e.origin.x.to_decimal_m(),
        e.origin.y.to_decimal_m(),
        e.origin.z.to_decimal_m(),
        e.origin.x.to_decimal_m() + e.dims.length.to_decimal_m(),
        e.origin.y.to_decimal_m(),
        e.origin.z.to_decimal_m(),
        sanitize(mat_name),
        youngs_mpa,
        poisson,
        rdp(-pressure_kn_m2 / dec!(1000), 4)
    )
}

pub fn generate_nastran_bdf(
    e: &EngineeringEntity,
    mat_name: &str,
    k_thermal: &Decimal,
    delta_t: Decimal,
) -> String {
    thermal_template(e, mat_name, k_thermal, dec!(22) + delta_t)
}

fn thermal_template(
    e: &EngineeringEntity,
    mat_name: &str,
    k_thermal: &Decimal,
    peak: Decimal,
) -> String {
    format!(
        "$ EngCraft -> FieldCraft / Nastran Thermal Deck: {}\nSOL 153\nCEND\nTITLE = {}\nBEGIN BULK\nMAT4, 1, {}\nTEMP, 10, 1, {}\nENDDATA\n",
        e.name,
        mat_name,
        k_thermal,
        rdp(peak, 2)
    )
}

/// Generates a MuJoCo MJCF XML assembly file for multibody dynamics & robotics simulation.
pub fn export_mujoco_mjcf(project_name: &str, entities: &[EngineeringEntity]) -> String {
    let mut xml = format!(
        "<mujoco model=\"{}\">\n  <compiler angle=\"degree\" coordinate=\"local\"/>\n  <option gravity=\"0 0 -9.81\" timestep=\"0.002\"/>\n  <worldbody>\n    <light pos=\"0 0 20\" dir=\"0 0 -1\"/>\n",
        sanitize(project_name)
    );
    for e in entities {
        let cx = e.origin.x.to_decimal_m() + e.dims.length.to_decimal_m() / Decimal::from(2);
        let cy = e.origin.y.to_decimal_m() + e.dims.width.to_decimal_m() / Decimal::from(2);
        let cz = e.origin.z.to_decimal_m() + e.dims.height.to_decimal_m() / Decimal::from(2);
        let hx = e.dims.length.to_decimal_m() / Decimal::from(2);
        let hy = e.dims.width.to_decimal_m() / Decimal::from(2);
        let hz = e.dims.height.to_decimal_m() / Decimal::from(2);
        xml.push_str(&format!(
            "    <body name=\"{}\" pos=\"{} {} {}\">\n      <geom type=\"box\" size=\"{} {} {}\"/>\n    </body>\n",
            sanitize(&e.name), cx, cy, cz, hx, hy, hz
        ));
    }
    xml.push_str("  </worldbody>\n</mujoco>\n");
    xml
}
