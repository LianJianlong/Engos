#![deny(clippy::float_arithmetic)]

//! Multi-Physics Simulation & Dynamics Engine (100% Zero-Float `rust_decimal::Decimal`).
//!
//! - Phase 2 (Physical First — FieldCraft Compatible):
//!     * Structural Static Bending / Axial Stress / Deflection (Euler-Bernoulli)
//!     * Steady-State Thermal Conduction & Heat Flux
//!     * Exports unexecuted solver input templates and MuJoCo MJCF assembly XML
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
mod beam;
pub use beam::{StructuralTrace,BeamStation,StructuralLoadKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SimulationDomain {
    PhysicalStructural,
    PhysicalThermal,
    ChemicalCorrosion,
    ElectromagneticEmc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimulationRequest {
    pub entity_id: Uuid,
    pub domain: SimulationDomain,
    /// Applied uniform load (kN/m2) for structural, delta-T (K) for thermal,
    /// ambient pH for chemical, or frequency (MHz) for EM.
    pub load_param: Decimal,
    /// run_case: deflection ratio denominator, ambient °C, design years or shielding target dB.
    pub secondary_param: Decimal,
    #[serde(default)]
    pub structural_load_kind: StructuralLoadKind,
    /// Optional downward point load: center for simple/fixed, free tip for cantilever (kN).
    #[serde(default)]
    pub structural_point_kn:Decimal,
    #[serde(default="default_screen_factor")]
    pub structural_screen_factor:Decimal,
}
fn default_screen_factor()->Decimal{dec!(1.5)}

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
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub structural:Option<StructuralTrace>,
}

fn rdp(v: Decimal, dp: u32) -> Decimal {
    v.round_dp_with_strategy(dp, RoundingStrategy::MidpointAwayFromZero)
}

/// Executes simulation on an entity using its exact dimensions and Multi-Domain Property Library.
pub fn run_simulation(entity:&EngineeringEntity,prop_lib:&PropertyLibrary,req:&SimulationRequest)->Result<SimulationResult,String>{
    run_case(entity,prop_lib,req,Support::Simple,true,10)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize,Deserialize)]
pub enum Support {Simple,Cantilever,FixedEnds}

/// Uniform line load on a prismatic rectangular beam. Samples are analytic
/// stations, not a finite-element mesh. Validate user inputs before calling.
pub fn run_case(
    entity: &EngineeringEntity,
    prop_lib: &PropertyLibrary,
    req: &SimulationRequest,
    support: Support,
    gravity: bool,
    stations: u32,
) -> Result<SimulationResult,String> {
    if req.entity_id!=entity.id{return Err("算例目标与构件ID不一致".into());}
    let prop_id=entity.property_id.as_deref().ok_or("构件未绑定材料")?;
    let mat=prop_lib.get(prop_id).ok_or("绑定的材料不存在")?;
    if mat.id!=prop_id{return Err("材料库键与材料身份不一致".into());}
    if req.domain==SimulationDomain::PhysicalStructural{return beam::run(entity,mat,req,support,gravity,stations);}
    // Remaining legacy domains are simplified estimates; no material fallback.
    let stations=stations.clamp(2,100);
    let dimensions=[entity.dims.length,entity.dims.width,entity.dims.height];
    if dimensions.iter().any(|d|d.as_nm()<20_000_000||d.as_nm()>100_000_000_000){return Err("旧版解析估算几何超出20mm–100m范围".into());}
    let [l_m,w_m,h_m]=dimensions.map(|d|d.to_decimal_m());
    let _=l_m;
    if req.load_param.abs()>dec!(1000000)||req.secondary_param.abs()>dec!(1000000){return Err("旧版估算输入超出范围".into());}
    match req.domain {
        SimulationDomain::PhysicalStructural=>unreachable!(),
        SimulationDomain::PhysicalThermal => {
            if req.load_param<dec!(1)||req.secondary_param<dec!(-273.15)||(mat.physical.thermal_conductivity_w_mk<=Decimal::ZERO||mat.physical.thermal_conductivity_w_mk>dec!(1000000)){return Err("无效热传导估算输入".into());}
            let delta_t = req.load_param;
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

            Ok(SimulationResult {
                entity_id: entity.id,
                entity_name: entity.name.clone(),
                domain: req.domain,
                solver_backend: "Legacy simplified thermal estimate (not FEM; review pending)".into(),
                primary_metric_name: "Conductive Heat Flux".into(),
                primary_value: rdp(q_flux, 2),
                primary_unit: "W/m2".into(),
                allowable_limit: limit_flux,
                safety_factor: rdp((limit_flux / q_flux.max(dec!(0.01))).min(dec!(99)), 2),
                secondary_metric_name: "Legacy surface temperature / k/t (not system U-value)".into(),
                secondary_value: rdp(t_max, 2),
                secondary_unit: format!("°C (k/t={} W/m²K)", rdp(u_val, 2)),
                passed,
                summary: format!(
                    "LEGACY simplified conduction; assumed threshold 120 W/m²; k={} W/mK over {}mm | Flux={} W/m² | Peak={}°C",
                    k,
                    rdp(thickness * dec!(1000), 0),
                    rdp(q_flux, 2),
                    rdp(t_max, 1)
                ),
                contour_samples: contour,
                deck_filename: format!("{}_thermal_nastran.bdf", sanitize(&entity.name)),
                solver_deck_preview: deck,
                structural:None,
            })
        }
        SimulationDomain::ChemicalCorrosion => {
            if !(Decimal::ZERO..=dec!(14)).contains(&req.load_param)||req.secondary_param<Decimal::ONE||(mat.chemical.corrosion_rate_mm_yr<Decimal::ZERO||mat.chemical.corrosion_rate_mm_yr>dec!(10000)||mat.chemical.ph_min<Decimal::ZERO||mat.chemical.ph_max>dec!(14)||mat.chemical.ph_min>mat.chemical.ph_max){return Err("无效腐蚀估算输入".into());}
            let env_ph = req.load_param;
            let years = req.secondary_param;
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

            Ok(SimulationResult {
                entity_id: entity.id,
                entity_name: entity.name.clone(),
                domain: req.domain,
                solver_backend: "Legacy empirical corrosion estimate (review pending)".into(),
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
                    "LEGACY empirical estimate, not ISO 12944 verification; stored class {} | {} | {} mm loss in {} yrs ({})",
                    mat.chemical.iso12944_corrosion_class,
                    if ph_in_range {
                        "pH within stored range"
                    } else {
                        "heuristic multiplier 4.5x (not validated)"
                    },
                    rdp(total_loss_mm, 3),
                    rdp(years, 0),
                    if passed {
                        "within assumed threshold"
                    } else {
                        "outside assumed threshold; needs independent evidence"
                    }
                ),
                contour_samples: contour,
                deck_filename: format!("{}_openfoam_chem.dict", sanitize(&entity.name)),
                solver_deck_preview: deck,
                structural:None,
            })
        }
        SimulationDomain::ElectromagneticEmc => {
            if req.load_param<dec!(0.001)||req.secondary_param<Decimal::ONE||mat.electromagnetic.electrical_conductivity_s_m<dec!(0.0001)||mat.electromagnetic.relative_permeability<Decimal::ONE||mat.electromagnetic.electrical_conductivity_s_m>dec!(1000000000000)||mat.electromagnetic.relative_permeability>dec!(1000000)||mat.electromagnetic.shielding_effectiveness_db<Decimal::ZERO||mat.electromagnetic.shielding_effectiveness_db>dec!(10000){return Err("无效电磁估算输入".into());}
            let freq_mhz = req.load_param;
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

            Ok(SimulationResult {
                entity_id: entity.id,
                entity_name: entity.name.clone(),
                domain: req.domain,
                solver_backend: "Legacy simplified EM estimate (review pending)".into(),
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
                    "LEGACY heuristic (assumed 2 mm shield, not actual geometry) | SE = {} dB (target >= {req_se_db} dB) | Skin depth δ = {} mm | {}",
                    rdp(total_se_db, 1),
                    rdp(skin_depth_mm, 4),
                    if passed {
                        "within assumed threshold"
                    } else {
                        "outside assumed threshold; needs independent evidence"
                    }
                ),
                contour_samples: contour,
                deck_filename: format!("{}_elmer_em.sif", sanitize(&entity.name)),
                solver_deck_preview: deck,
                structural:None,
            })
        }
    }
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// Deprecated legacy formatter lacks section, material and support validation.
pub fn generate_abaqus_inp(_e:&EngineeringEntity,_mat_name:&str,_youngs_mpa:&Decimal,_poisson:&Decimal,_pressure_kn_m2:Decimal)->String{
    "** Legacy incomplete request deliberately not exported. Use validated run_case for structural input.\n".into()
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
