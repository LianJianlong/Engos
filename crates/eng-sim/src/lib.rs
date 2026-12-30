#![deny(clippy::float_arithmetic)]

//! Multi-Physics Simulation & Dynamics Engine (100% Zero-Float `rust_decimal::Decimal`).
//!
//! Validated, bounded analytical screening: prismatic steel beams, homogeneous
//! single plates: steady 1D conduction, constant uniform wall-loss, and good
//! conductor internal absorption. No coupled FEM, external solver execution,
//! structural or regulatory certification. Legacy input/results remain readable.

use eng_bim::EngineeringEntity;
use eng_props::PropertyLibrary;
use rust_decimal::prelude::*;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
mod beam;
pub use beam::{StructuralTrace,BeamStation,StructuralLoadKind};
mod plate;
pub use plate::{PlateAxis,PlateBoundary,PlateRequest,PlateTrace,PlateDetail};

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
    /// Applied uniform load (specified unit) for structural, A-side temperature (°C) for thermal,
    /// ambient pH for chemical, or frequency (MHz) for EM.
    pub load_param: Decimal,
    /// Deflection ratio denominator, B-side temperature °C, design years or internal absorption target dB.
    pub secondary_param: Decimal,
    #[serde(default)]
    pub structural_load_kind: StructuralLoadKind,
    /// Optional downward point load: center for simple/fixed, free tip for cantilever (kN).
    #[serde(default)]
    pub structural_point_kn:Decimal,
    #[serde(default="default_screen_factor")]
    pub structural_screen_factor:Decimal,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub plate:Option<PlateRequest>,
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
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub plate:Option<PlateTrace>,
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
    if entity.is_reference_geometry(){return Err("参照几何不能用于实心体解析 / Reference geometry is not a solid".into());}
    let prop_id=entity.property_id.as_deref().ok_or("构件未绑定材料")?;
    let mat=prop_lib.get(prop_id).ok_or("绑定的材料不存在")?;
    if mat.id!=prop_id{return Err("材料库键与材料身份不一致".into());}
    if req.domain==SimulationDomain::PhysicalStructural{return beam::run(entity,mat,req,support,gravity,stations);}
    plate::run(entity,mat,req,stations)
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

/// Deprecated: old formatter lacked actual geometry and boundary conditions.
pub fn generate_nastran_bdf(_e:&EngineeringEntity,_mat_name:&str,_k_thermal:&Decimal,_delta_t:Decimal)->String{
    "$ Deprecated incomplete thermal deck; no solver input generated. Use validated plate result and calculation record.\n".into()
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
