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
    if entity.property_overrides.contains_key(eng_bim::VERTICAL_TANK_KEY)||eng_bim::legacy_vertical_tank(entity){return Err("立罐壳体不适用实心梁/板筛查 / Tank shell outside solid beam/plate screening".into());}
    if entity.property_overrides.contains_key(eng_bim::BOX_GIRDER_KEY)||eng_bim::legacy_box_girder(entity){return Err("空心或待核箱梁不适用实心梁/板筛查 / Hollow or unverified box girder is outside solid beam/plate screening".into());}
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

/// A dynamics export requires verified physical geometry, mass/inertia, joints,
/// supports and solver evidence. No such verified adapter is supplied here.
pub fn export_mujoco_mjcf(_project_name:&str,_entities:&[EngineeringEntity])->Result<String,String>{
    Err("未核验MuJoCo动力学模型、质量惯量或约束；未生成动力学文件".into())
}

/// Static visualization only, deliberately non-colliding worldbody geoms.
/// MuJoCo XML reference: box size is half-size; zero contype and conaffinity
/// disable contact eligibility. No joint, actuator, mass/inertia or solver run.
pub fn export_mujoco_visual_envelopes(project_id:&str,revision:u32,entities:&[EngineeringEntity])->Result<(String,eng_bim::ModelEnvelopePreview),String>{
    let p=eng_bim::model_envelope_preview(project_id,revision,entities)?;
    let mut xml=format!("<mujoco model=\"ENGOS_STATIC_ENVELOPES_{}\">\n  <!-- STATIC ENVELOPE VISUAL ONLY; NOT SOLID, COLLISION GEOMETRY OR DYNAMICS -->\n  <custom>\n    <text name=\"engos_scope\" data=\"STATIC_ENVELOPE_VISUAL_ONLY|NOT_SOLID|NO_COLLISION|NO_DYNAMICS|m\"/>\n    <text name=\"engos_model_revision\" data=\"{}\"/>\n",sanitize(project_id),revision);
    for e in &p.envelopes{
        let id=e.source_uuid.simple();
        xml.push_str(&format!("    <text name=\"source_{id}\" data=\"uuid={};sha256={};source_kind={};reference={}\"/>\n",e.source_uuid,e.source_sha256,e.source_kind,e.reference));
    }
    xml.push_str("  </custom>\n  <worldbody>\n");
    for e in &p.envelopes{
        let half=e.size_mm.map(|v|v/Decimal::from(2000));
        let center=std::array::from_fn::<_,3,_>(|i|e.origin_mm[i]/Decimal::from(1000)+half[i]);
        let xyz=|v:[Decimal;3]|v.map(|d|d.normalize().to_string()).join(" ");
        let rgba=if e.reference{"0.95 0.60 0.15 0.35"}else{"0.25 0.55 0.85 0.35"};
        xml.push_str(&format!("    <geom name=\"envelope_{}\" type=\"box\" pos=\"{}\" size=\"{}\" contype=\"0\" conaffinity=\"0\" group=\"2\" rgba=\"{rgba}\"/>\n",e.source_uuid.simple(),xyz(center),xyz(half)));
    }
    xml.push_str("  </worldbody>\n</mujoco>\n");Ok((xml,p))
}
