#![deny(clippy::float_arithmetic)]

//! Unified Model-First Engineering Entities:
//! - MEP Modular / Prefabricated Equipment Skids (Primary Focus)
//! - Conventional Building BIM (Columns, Beams, Slabs, Walls with Openings, Curtain Walls)
//! - Lightweight Site & Earthworks (Exact Cut-and-Fill Elevation Grid)

use eng_core::{
    ExactBBox3D, ExactCylinder, ExactDimension3D, ExactOpening, ExactParamStore, FixedLength,
    FixedPoint3D,
};
use eng_tags::TagClassification;
use rust_decimal::prelude::*;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EntityCategory {
    // MEP Modular / Prefab
    MepSkidFrame,
    MepPipe,
    MepDuct,
    MepCableTray,
    MepEquipment,
    // Building BIM
    BimColumn,
    BimBeam,
    BimSlab,
    BimWall,
    BimCurtainWall,
    // Lightweight Site & Earthworks
    SiteEarthworks,
    // Generic Parametric Sketch Extrusion
    SketchExtrusion,
}

impl EntityCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MepSkidFrame => "MepSkidFrame",
            Self::MepPipe => "MepPipe",
            Self::MepDuct => "MepDuct",
            Self::MepCableTray => "MepCableTray",
            Self::MepEquipment => "MepEquipment",
            Self::BimColumn => "BimColumn",
            Self::BimBeam => "BimBeam",
            Self::BimSlab => "BimSlab",
            Self::BimWall => "BimWall",
            Self::BimCurtainWall => "BimCurtainWall",
            Self::SiteEarthworks => "SiteEarthworks",
            Self::SketchExtrusion => "SketchExtrusion",
        }
    }

    pub fn domain_group(&self) -> &'static str {
        match self {
            Self::MepSkidFrame
            | Self::MepPipe
            | Self::MepDuct
            | Self::MepCableTray
            | Self::MepEquipment => "MEP Modular",
            Self::BimColumn
            | Self::BimBeam
            | Self::BimSlab
            | Self::BimWall
            | Self::BimCurtainWall => "Building BIM",
            Self::SiteEarthworks => "Site Earthworks",
            Self::SketchExtrusion => "Parametric CAD",
        }
    }
}

/// 4D Temporal Constraint attached directly to each engineering entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeConstraint {
    pub start_day: i32,
    pub end_day: i32,
    pub predecessors: Vec<Uuid>,
    pub lag_days: i32,
    pub is_temporary: bool,
    pub phase_label: String,
}

impl Default for TimeConstraint {
    fn default() -> Self {
        Self {
            start_day: 1,
            end_day: 30,
            predecessors: Vec::new(),
            lag_days: 0,
            is_temporary: false,
            phase_label: "Construction".to_string(),
        }
    }
}

impl TimeConstraint {
    pub fn duration_days(&self) -> i32 {
        (self.end_day - self.start_day).max(1)
    }

    pub fn is_active_at(&self, day: i32) -> bool {
        if self.is_temporary {
            day >= self.start_day && day <= self.end_day
        } else {
            day >= self.start_day
        }
    }
}

/// Parametric dimension expressions referencing `ExactParamStore`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParametricBindings {
    pub length_expr: Option<String>,
    pub width_expr: Option<String>,
    pub height_expr: Option<String>,
    pub x_expr: Option<String>,
    pub y_expr: Option<String>,
    pub z_expr: Option<String>,
}

/// Core Model-First Engineering Entity (Zero-Float physical coordinates & dimensions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineeringEntity {
    pub id: Uuid,
    pub name: String,
    pub assembly_group: String, // e.g. "Building-Core", "Chiller-Skid-A", "Site"
    pub storey: String,         // e.g. "L00", "L01", "ROOF", "SITE"
    pub category: EntityCategory,
    pub origin: FixedPoint3D,
    pub dims: ExactDimension3D,
    pub cylinder: Option<ExactCylinder>,
    pub openings: Vec<ExactOpening>,
    pub param_bindings: ParametricBindings,
    /// Atomic Paired Tagging: Draft OR (PBS + CBS).
    pub classification: TagClassification,
    pub property_id: Option<String>,
    pub property_overrides: BTreeMap<String, String>,
    pub time: TimeConstraint,
    /// Multi-user component soft-lock owner (user name/id).
    pub locked_by: Option<String>,
    /// Visual color hex for Web 3D viewport.
    pub color_hex: String,
}

mod vertical_tank;
pub use vertical_tank::{VerticalTankSpec,TankMeasures,VERTICAL_TANK_KEY,legacy_vertical_tank};
mod box_girder;
pub use box_girder::{BoxGirderSpec,BOX_GIRDER_KEY,legacy_box_girder};

mod kernel_brep;
pub use kernel_brep::{KernelBrepEvidence,KernelDisplayMesh,KERNEL_BREP_KEY,kernel_native_geometry_sha};

/// Source-only geometry is never evidence of a physical solid.
pub const REFERENCE_ENVELOPE_KEY: &str = "engos.reference.envelope.v1";
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum ReferenceGeometryStatus { Native, ReferenceMesh, ReferenceEnvelope, LegacySuspect, InvalidProvenance }
pub fn reference_geometry_status(e:&EngineeringEntity)->ReferenceGeometryStatus {
    use ReferenceGeometryStatus::*;
    if e.property_overrides.contains_key(KERNEL_BREP_KEY)&&KernelBrepEvidence::from_entity(e).is_err(){return InvalidProvenance;}
    if let Some(raw)=e.property_overrides.get(REFERENCE_ENVELOPE_KEY){
        let valid=serde_json::from_str::<serde_json::Value>(raw).ok().is_some_and(|v|{
            v["format"]=="OBJ" && v["coordinate_unit"]=="mm" && v["source_sha256"].as_str().is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit()))
            && v["group_index"].as_u64().is_some_and(|n|n>0) && v["origin_mm"].as_array().is_some_and(|a|a.len()==3&&a.iter().all(|x|x.as_i64().is_some()))
            && v["size_mm"].as_array().is_some_and(|a|a.len()==3&&a.iter().all(|x|x.as_i64().is_some_and(|n|n>0)))
            && v["quantization"]=="floor_min_ceil_max"
        });
        let dxf=serde_json::from_str::<serde_json::Value>(raw).ok().is_some_and(|v|{
            v["format"]=="DXF"&&v["coordinate_unit"]=="assumed_mm_unverified_reference_only"&&v["source_sha256"].as_str().is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit()))
            &&v["source_layer"].as_str().is_some_and(|s|!s.is_empty())&&v["origin_nm"].as_array().is_some_and(|a|a.len()==3&&a.iter().all(|x|x.as_str().is_some_and(|s|s.parse::<i128>().is_ok())))
            &&v["size_nm"].as_array().is_some_and(|a|a.len()==3&&a.iter().all(|x|x.as_str().is_some_and(|s|s.parse::<i128>().is_ok_and(|n|n>0))))
            &&v["basis"]=="layer_bbox_with_height_assumption"
        });
        return if valid||dxf{ReferenceEnvelope}else{InvalidProvenance};
    }
    if e.property_overrides.contains_key("engos.reference.mesh"){return ReferenceMesh;}
    // Old imports had no protected marker. A remaining group or name is
    // sufficient to require review, not proof of their actual source bytes.
    if e.assembly_group.eq_ignore_ascii_case("OBJ")||e.name.starts_with("OBJ 参照 ")||e.assembly_group=="2D-DXF-Reconstructed"||e.name.starts_with("DXF_"){return LegacySuspect;}
    if e.property_overrides.contains_key(BOX_GIRDER_KEY){return if BoxGirderSpec::from_entity(e).is_ok(){Native}else{InvalidProvenance};}
    if e.property_overrides.contains_key(VERTICAL_TANK_KEY){return if VerticalTankSpec::from_entity(e).is_ok(){Native}else{InvalidProvenance};}
    if legacy_box_girder(e)||legacy_vertical_tank(e){return LegacySuspect;}
    Native
}
impl EngineeringEntity {
    pub fn is_reference_geometry(&self)->bool{reference_geometry_status(self)!=ReferenceGeometryStatus::Native}

    pub fn bbox(&self) -> ExactBBox3D {
        ExactBBox3D::from_origin_and_dims(self.origin, self.dims).unwrap_or(ExactBBox3D {
            min: self.origin,
            max: self.origin,
        })
    }

    /// Re-evaluates all bound parametric expressions in zero-float `Decimal` / `FixedLength`.
    pub fn rebuild_from_params(&mut self, store: &ExactParamStore) {
        if let Some(ref expr) = self.param_bindings.length_expr {
            if let Ok(mm) = store.eval_expr(expr) {
                if let Ok(len) = FixedLength::from_decimal_mm(mm) {
                    if len.as_nm() > 0 {
                        self.dims.length = len;
                        if let Some(ref mut cyl) = self.cylinder {
                            cyl.length = len;
                        }
                    }
                }
            }
        }
        if let Some(ref expr) = self.param_bindings.width_expr {
            if let Ok(mm) = store.eval_expr(expr) {
                if let Ok(len) = FixedLength::from_decimal_mm(mm) {
                    if len.as_nm() > 0 {
                        self.dims.width = len;
                    }
                }
            }
        }
        if let Some(ref expr) = self.param_bindings.height_expr {
            if let Ok(mm) = store.eval_expr(expr) {
                if let Ok(len) = FixedLength::from_decimal_mm(mm) {
                    if len.as_nm() > 0 {
                        self.dims.height = len;
                    }
                }
            }
        }
        if let Some(ref expr) = self.param_bindings.x_expr {
            if let Ok(mm) = store.eval_expr(expr) {
                if let Ok(v) = FixedLength::from_decimal_mm(mm) {
                    self.origin.x = v;
                }
            }
        }
        if let Some(ref expr) = self.param_bindings.y_expr {
            if let Ok(mm) = store.eval_expr(expr) {
                if let Ok(v) = FixedLength::from_decimal_mm(mm) {
                    self.origin.y = v;
                }
            }
        }
        if let Some(ref expr) = self.param_bindings.z_expr {
            if let Ok(mm) = store.eval_expr(expr) {
                if let Ok(v) = FixedLength::from_decimal_mm(mm) {
                    self.origin.z = v;
                }
            }
        }
    }
}

/// Lightweight Site & Earthworks Elevation Grid (zero-float `FixedLength` elevations).
/// Provides practical cut-and-fill volume computation without civil highway corridor bloat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteEarthworksGrid {
    pub name: String,
    pub cell_size: FixedLength,
    pub rows: usize,
    pub cols: usize,
    /// Existing ground elevations (row-major, length = rows * cols).
    pub existing_elevations: Vec<FixedLength>,
    /// Target formation/pad elevation.
    pub target_formation_elevation: FixedLength,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EarthworksResult {
    pub cut_volume_m3: Decimal,
    pub fill_volume_m3: Decimal,
    pub net_balance_m3: Decimal,
    pub footprint_area_m2: Decimal,
}

impl SiteEarthworksGrid {
    /// Exact zero-float cell-prism cut-and-fill computation.
    pub fn compute_cut_fill(&self) -> EarthworksResult {
        let cell_m = self.cell_size.to_decimal_m();
        let cell_area = cell_m * cell_m;
        let mut cut = Decimal::ZERO;
        let mut fill = Decimal::ZERO;
        for &z_ex in &self.existing_elevations {
            let dz = z_ex.as_nm() - self.target_formation_elevation.as_nm();
            let dz_m = FixedLength(dz).to_decimal_m();
            if dz_m > Decimal::ZERO {
                cut += cell_area * dz_m;
            } else if dz_m < Decimal::ZERO {
                fill += cell_area * dz_m.abs();
            }
        }
        let footprint = cell_area * Decimal::from(self.existing_elevations.len() as u64);
        let cut_r = cut.round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero);
        let fill_r = fill.round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero);
        EarthworksResult {
            cut_volume_m3: cut_r,
            fill_volume_m3: fill_r,
            net_balance_m3: (cut_r - fill_r)
                .round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero),
            footprint_area_m2: footprint
                .round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero),
        }
    }

    pub fn sample_site() -> Self {
        // 4x4 grid, 5m cells (400 m2 site pad) sloping from +600mm to -300mm vs 0mm formation
        let elevs_mm = vec![
            600, 450, 300, 150, 400, 250, 100, -50, 200, 50, -100, -200, 0, -150, -250, -300,
        ];
        Self {
            name: "Modular Plant Pad Grading (Lightweight Earthworks)".into(),
            cell_size: FixedLength::from_m(5),
            rows: 4,
            cols: 4,
            existing_elevations: elevs_mm.into_iter().map(FixedLength::from_mm).collect(),
            target_formation_elevation: FixedLength::from_mm(0),
        }
    }
}

/// DfMA Transport Envelope Check (Standard ISO 40ft High-Cube Container internal clear dimensions).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DfmaEnvelopeReport {
    pub assembly_group: String,
    pub envelope_length_mm: Decimal,
    pub envelope_width_mm: Decimal,
    pub envelope_height_mm: Decimal,
    pub fits_40ft_hc_container: bool,
    pub notes: String,
}

pub fn check_dfma_transport_envelope(
    assembly_group: &str,
    entities: &[EngineeringEntity],
) -> DfmaEnvelopeReport {
    let group_items: Vec<&EngineeringEntity> = entities
        .iter()
        .filter(|e| e.assembly_group == assembly_group)
        .collect();
    if group_items.is_empty() {
        return DfmaEnvelopeReport {
            assembly_group: assembly_group.to_string(),
            envelope_length_mm: Decimal::ZERO,
            envelope_width_mm: Decimal::ZERO,
            envelope_height_mm: Decimal::ZERO,
            fits_40ft_hc_container: true,
            notes: "Empty assembly group".into(),
        };
    }
    let mut combined = group_items[0].bbox();
    for item in &group_items[1..] {
        combined = combined.union(&item.bbox());
    }
    let lx = combined.size_x().to_decimal_mm();
    let ly = combined.size_y().to_decimal_mm();
    let lz = combined.size_z().to_decimal_mm();
    // ISO 40ft HC internal clear limits: 12032 mm x 2352 mm x 2698 mm (or wide-load modular skid 3500mm)
    let mut sorted = [lx, ly];
    sorted.sort();
    let fits = sorted[1] <= dec!(12032) && sorted[0] <= dec!(2352) && lz <= dec!(2698);
    let notes = if fits {
        "PASS: Fits inside standard ISO 40ft High-Cube container (12032 x 2352 x 2698 mm)".into()
    } else {
        format!(
            "EXCEEDS ISO 40ft HC (12032x2352x2698 mm): actual {} x {} x {} mm — requires flatbed/abnormal load permit or split module",
            lx, ly, lz
        )
    };
    DfmaEnvelopeReport {
        assembly_group: assembly_group.to_string(),
        envelope_length_mm: lx,
        envelope_width_mm: ly,
        envelope_height_mm: lz,
        fits_40ft_hc_container: fits,
        notes,
    }
}

/// Final scheduled day, measured from day one. Empty projects have no duration.
pub fn schedule_days(entities: &[EngineeringEntity]) -> i32 {
    entities
        .iter()
        .filter(|e| !e.is_reference_geometry())
        .map(|e| e.time.end_day.max(e.time.start_day).max(1))
        .max()
        .unwrap_or(0)
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MateKind {
    #[default]
    Coincident,
    Parallel,
    Concentric,
    Distance,
}

/// Stable opposing global-axis faces, A moves against B reference.
#[derive(Serialize,Deserialize,Debug,Clone,PartialEq,Eq)]
pub struct AxisMate {
    pub id:Uuid,
    /// 0/1 +X/-X, 2/3 +Y/-Y, 4/5 +Z/-Z.
    pub face:u8,
    pub gap_mm:Decimal,
}
#[derive(Serialize, Deserialize, Debug, Clone,PartialEq,Eq)]
pub struct AssemblyMate {
    pub entity_a_id: Uuid,
    pub entity_a_name: String,
    pub entity_b_id: Uuid,
    pub entity_b_name: String,
    pub kind: MateKind,
    pub distance_mm: Option<Decimal>,
    pub suppressed: bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub axis:Option<AxisMate>,
}

/// Independent assembly occurrences. Parent groups translate only; instance
/// origins anchor the world bounding minimum after a supported quarter-turn.
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct AssemblyGroupNode {
    pub id:Uuid,pub name:String,pub parent:Option<Uuid>,pub local_origin:FixedPoint3D,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct AssemblyOccurrence {
    pub id:Uuid,pub name:String,pub group:Option<Uuid>,pub source_id:Uuid,
    pub source_revision:u32,pub source_geometry_sha256:String,
    pub local_origin:FixedPoint3D,pub fixed:bool,pub suppressed:bool,
    /// Counterclockwise exact world-Z quarter turns. Zero omitted to preserve legacy audit hashes.
    #[serde(default,skip_serializing_if="zero_turns")] pub quarter_turns:u8,
}
fn zero_turns(n:&u8)->bool{*n==0}
/// Fixed frame relation solved by actual FreeCAD Assembly; Engos occurrence
/// identities and bounded world-Z-zero native box geometry remain authoritative.
/// Frozen evidence that a pre-existing fixed relation was simultaneously
/// re-solved in the native shared-ground assembly, checked independently.
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct KernelFixedPrior {
    pub id:Uuid,pub request_id:Uuid,pub moving:Uuid,pub moving_source_sha256:String,
    pub offset:FixedPoint3D,pub moving_world:FixedPoint3D,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct KernelFixedJoint {
    pub id:Uuid,pub grounded:Uuid,pub moving:Uuid,pub grounded_source_sha256:String,pub moving_source_sha256:String,
    pub offset:FixedPoint3D,pub request_id:Uuid,pub source_sha256:String,pub backend_version:String,pub solver_status:i32,
    pub grounded_world:FixedPoint3D,pub moving_world:FixedPoint3D,
    #[serde(default,skip_serializing_if="Vec::is_empty")]pub verified_prior:Vec<KernelFixedPrior>,
}
#[derive(Debug,Clone,Default,PartialEq,Eq,Serialize,Deserialize)]
pub struct AssemblyLayout{
    pub groups:Vec<AssemblyGroupNode>,pub instances:Vec<AssemblyOccurrence>,pub mates:Vec<AssemblyMate>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]pub kernel_joints:Vec<KernelFixedJoint>,
}
fn valid_instance_origin(p:FixedPoint3D)->bool{
    [p.x,p.y,p.z].iter().all(|v|(-10_000_000_000_000_000..=10_000_000_000_000_000).contains(&v.as_nm()))
}
impl AssemblyLayout{
    pub fn is_empty(&self)->bool{self.groups.is_empty()&&self.instances.is_empty()&&self.mates.is_empty()&&self.kernel_joints.is_empty()}
    pub fn references_source(&self,id:Uuid)->bool{self.instances.iter().any(|i|i.source_id==id)}
    pub fn group_world(&self,id:Option<Uuid>)->Result<FixedPoint3D,String>{
        let mut world=FixedPoint3D::ORIGIN;let mut next=id;let mut seen=std::collections::BTreeSet::new();
        while let Some(id)=next{
            if !seen.insert(id)||seen.len()>64{return Err("装配组父子循环或深度超过64".into());}
            let group=self.groups.iter().find(|g|g.id==id).ok_or("装配父组引用缺失")?;
            if !valid_instance_origin(group.local_origin){return Err("组局部原点超出范围".into());}
            world=world.translate(group.local_origin.x,group.local_origin.y,group.local_origin.z).map_err(|e|e.to_string())?;
            next=group.parent;
        }
        if !valid_instance_origin(world){return Err("组世界原点超出范围".into());}
        Ok(world)
    }
    pub fn world_pose(&self,node:&AssemblyOccurrence)->Result<FixedPoint3D,String>{
        if !valid_instance_origin(node.local_origin){return Err("实例局部原点超出范围".into());}
        let p=self.group_world(node.group)?.translate(node.local_origin.x,node.local_origin.y,node.local_origin.z).map_err(|e|e.to_string())?;
        if !valid_instance_origin(p){return Err("实例世界原点超出范围".into());}Ok(p)
    }
    pub fn validate_references(&self,source_ids:&[Uuid])->Result<(),String>{
        if self.groups.len()>512||self.instances.len()>512||self.mates.len()+self.kernel_joints.len()>1024{return Err("超过本阶段512组/512实例/1024配合边界".into());}
        let mut ids=std::collections::BTreeSet::new();
        for g in &self.groups{
            if g.id.is_nil()||source_ids.contains(&g.id)||!ids.insert(g.id)||g.name.trim().is_empty(){return Err("组ID重复/无效或名称为空".into());}
            self.group_world(Some(g.id))?;
        }
        for i in &self.instances{
            if i.id.is_nil()||source_ids.contains(&i.id)||!ids.insert(i.id)||i.name.trim().is_empty(){return Err("实例ID重复/无效或名称为空".into());}
            self.world_pose(i)?;
            if i.quarter_turns>3{return Err("实例朝向须为0/90/180/270°".into());}
        }
        let mut relations=std::collections::BTreeSet::new();
        for m in &self.mates{
            let r=m.axis.as_ref().ok_or("实例关系缺少稳定轴向面引用")?;
            if r.id.is_nil()||ids.contains(&r.id)||source_ids.contains(&r.id)||!relations.insert(r.id)||m.entity_a_id==m.entity_b_id||!self.instances.iter().any(|i|i.id==m.entity_a_id)||!self.instances.iter().any(|i|i.id==m.entity_b_id){return Err("实例配合ID或实例引用无效".into());}
        }
        // One grounded anchor may own several independent moving endpoints.
        // No moving end can be grounded elsewhere, repeated or form a loop.
        let grounds=self.kernel_joints.iter().map(|j|j.grounded).collect::<std::collections::BTreeSet<_>>();
        let mut moving=std::collections::BTreeSet::new();let mut fanout=std::collections::BTreeMap::<Uuid,usize>::new();
        for j in &self.kernel_joints {
            *fanout.entry(j.grounded).or_default()+=1;
            if j.id.is_nil()||ids.contains(&j.id)||source_ids.contains(&j.id)||!relations.insert(j.id)||grounds.contains(&j.moving)||!moving.insert(j.moving)||fanout[&j.grounded]>16||j.request_id.is_nil()||j.solver_status!=0||j.backend_version.is_empty()||[&j.source_sha256,&j.grounded_source_sha256,&j.moving_source_sha256].iter().any(|v|v.len()!=64||!v.bytes().all(|b|b.is_ascii_hexdigit()))||!valid_instance_origin(j.offset)||!self.instances.iter().any(|i|i.id==j.grounded)||!self.instances.iter().any(|i|i.id==j.moving){return Err("FreeCAD固定配合证据或身份无效".into());}
            let mut pi=std::collections::BTreeSet::new();let mut pm=std::collections::BTreeSet::new();
            // Historical verification remains valid as evidence after a later
            // explicit release; it is not itself an active constraint.
            if j.verified_prior.len()>15||j.verified_prior.iter().any(|p|p.id.is_nil()||p.id==j.id||!pi.insert(p.id)||p.request_id.is_nil()||p.moving.is_nil()||p.moving==j.grounded||p.moving==j.moving||!pm.insert(p.moving)||p.moving_source_sha256.len()!=64||!p.moving_source_sha256.bytes().all(|b|b.is_ascii_hexdigit())||!valid_instance_origin(p.offset)||!valid_instance_origin(p.moving_world)||j.grounded_world.translate(p.offset.x,p.offset.y,p.offset.z).ok()!=Some(p.moving_world)){return Err("FreeCAD共享基准历史同步校验证据无效".into());}
            if self.mates.iter().any(|m|!m.suppressed&&(m.entity_a_id==j.grounded||m.entity_b_id==j.grounded||m.entity_a_id==j.moving||m.entity_b_id==j.moving)){return Err("固定配合与其他活动配合冲突".into());}
        }
        Ok(())
    }
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct AssemblyAuditRecord{
    pub revision:u32,pub action:String,pub input_sha256:String,pub before_sha256:String,pub after_sha256:String,
}
#[derive(Debug,Clone,Default,PartialEq,Eq,Serialize,Deserialize)]
pub struct AssemblyInstanceDocument{
    pub revision:u32,pub layout:AssemblyLayout,pub audit:Vec<AssemblyAuditRecord>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]pub clearance_records:Vec<serde_json::Value>,
}
impl AssemblyInstanceDocument{
    pub fn is_empty(&self)->bool{self.revision==0&&self.layout.is_empty()&&self.audit.is_empty()&&self.clearance_records.is_empty()}
}

/// 07A daily activity network. D1 is the first calendar day; duration is
/// inclusive integer calendar days. FS+0 means the next day after predecessor finish.
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize,Default)]
pub enum ActivityDependencyKind{#[default] FS,SS,FF,SF}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ActivityDependency{pub predecessor:Uuid,pub kind:ActivityDependencyKind,pub lag_days:i32}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub enum ActivityDuration{Manual{days:i32},QuantityRate{unit:String,units_per_day:Decimal}}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ConstructionActivity{
    pub id:Uuid,pub name:String,pub phase:String,pub entity_ids:Vec<Uuid>,pub duration:ActivityDuration,
    pub predecessors:Vec<ActivityDependency>,pub not_before_day:i32,pub fixed_start_day:Option<i32>,pub finish_by_day:Option<i32>,
    /// Optional exclusive resource label. Overlapping use is a conflict; no leveling.
    pub resource:String,pub temporary:bool,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ActivityTiming{
    pub id:Uuid,pub duration_days:i32,pub early_start:i32,pub early_finish:i32,pub late_start:i32,pub late_finish:i32,
    pub total_float:i32,pub free_float:i32,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ActivityQuantitySource{
    pub entity_id:Uuid,pub line_id:String,pub unit:String,pub raw_quantity:Decimal,pub formula:String,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ActivityPlanRow{
    pub task:ConstructionActivity,pub timing:ActivityTiming,pub quantity:Option<Decimal>,pub quantity_unit:Option<String>,
    pub quantity_sources:Vec<ActivityQuantitySource>,pub geometry_sources:Vec<(Uuid,String)>,
    pub direct_cost_known:Decimal,pub unpriced_entities:Vec<Uuid>,pub priced_line_ids:Vec<String>,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ActivityCashPoint{pub period:u32,pub start_day:i32,pub end_day:i32,pub direct_cost:Decimal,pub cumulative:Decimal}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ActivitySpatialConflict{pub a:Uuid,pub b:Uuid,pub a_name:String,pub b_name:String,pub basis:String,pub overlap_volume_m3:Decimal,pub first_day:i32,pub last_day:i32}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ActivityPlanData{
    pub id:Uuid,pub schedule_revision:u32,pub project_revision:u32,pub method:String,pub input_sha256:String,
    pub rows:Vec<ActivityPlanRow>,pub finish_day:i32,pub unassigned_entities:Vec<Uuid>,
    pub currency:String,pub linked_direct_cost:Decimal,pub cash:Vec<ActivityCashPoint>,
    pub conflicts:Vec<ActivitySpatialConflict>,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ActivityPlanRecord{pub data:ActivityPlanData,pub result_sha256:String}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ActivityProgress{
    pub id:Uuid,pub task_id:Uuid,pub plan_id:Uuid,pub data_day:i32,pub actual_start:Option<i32>,pub actual_finish:Option<i32>,
    pub percent:Decimal,pub note:String,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ActivityKeyframe{pub id:Uuid,pub plan_id:Uuid,pub day:i32,pub note:String,pub actual:bool}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ActivityAudit{pub revision:u32,pub action:String,pub before_sha256:String,pub after_sha256:String}
#[derive(Debug,Clone,Default,PartialEq,Eq,Serialize,Deserialize)]
pub struct ActivitySchedule{
    pub revision:u32,pub current:Option<ActivityPlanRecord>,pub baseline:Option<ActivityPlanRecord>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub prior_plans:Vec<ActivityPlanRecord>,
    pub progress:Vec<ActivityProgress>,pub keyframes:Vec<ActivityKeyframe>,pub audit:Vec<ActivityAudit>,
}
impl ActivitySchedule{pub fn references_source(&self,id:Uuid)->bool{self.current.as_ref().is_some_and(|p|p.data.rows.iter().any(|r|r.task.entity_ids.contains(&id)))}pub fn is_empty(&self)->bool{self.revision==0&&self.current.is_none()&&self.baseline.is_none()&&self.prior_plans.is_empty()&&self.progress.is_empty()&&self.keyframes.is_empty()&&self.audit.is_empty()}}

/// 4D external-schedule simulation, independent from the legacy planner.
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize,Default)]
pub enum MotionSpace{#[default] Design,Assembly}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ImportedMotionTask{
    pub key:String,pub code:String,pub name:String,pub wbs:String,
    /// Civil clock encoded as epoch seconds solely for deterministic arithmetic;
    /// no timezone conversion or calendar rescheduling is applied.
    pub start_second:i64,pub finish_second:i64,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ImportedMotionPlan{
    pub id:Uuid,pub format:String,pub project_key:String,pub source_name:String,pub source_sha256:String,
    pub date_basis:String,pub tasks:Vec<ImportedMotionTask>,pub ignored_summary_count:u32,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct MotionWaypoint{pub progress_ppm:u32,pub origin:FixedPoint3D}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub enum ImportedMotionKind{
    InstallAtFinish,TranslatePath{waypoints:Vec<MotionWaypoint>},
    /// Terminal visibility event at the imported finish; never deletes source geometry.
    RemoveAtFinish,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ImportedMotionAction{
    pub id:Uuid,pub plan_id:Uuid,pub task_key:String,pub target_id:Uuid,pub target_geometry_sha256:String,
    pub kind:ImportedMotionKind,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct MotionScenario{
    pub import:ImportedMotionPlan,pub space:MotionSpace,pub actions:Vec<ImportedMotionAction>,
    /// Full input source geometry scope is frozen with the scenario. Source
    /// revisions must be explicitly re-reviewed, never silently remapped.
    pub scene_sha256:String,
    /// Optional for older ECPs: never invent historical membership or orientation.
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub scene_members:Vec<MotionSceneMember>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub rebind_review:Option<MotionRebindReview>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub plan_revision_review:Option<MotionPlanRevisionReview>,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct MotionSceneMember{
    pub id:Uuid,pub geometry_sha256:String,pub quarter_turns:Option<String>,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct MotionRebindDecision{
    pub action_id:Uuid,pub target_id:Uuid,pub disposition:String,
    pub before_geometry_sha256:String,pub after_geometry_sha256:Option<String>,
    pub before_quarter_turns:Option<String>,pub after_quarter_turns:Option<String>,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct MotionRebindReview{
    pub prior_scenario_sha256:String,pub prior_membership_known:bool,
    pub decisions:Vec<MotionRebindDecision>,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct MotionPlanRevisionDecision{pub action_id:Uuid,pub task_key:String,pub disposition:String}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct MotionPlanRevisionReview{
    pub prior_scenario_sha256:String,pub same_source_confirmed:bool,pub decisions:Vec<MotionPlanRevisionDecision>,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct MotionScenarioRecord{pub scenario:MotionScenario,pub sha256:String}
#[derive(Debug,Clone,Default,PartialEq,Eq,Serialize,Deserialize)]
pub struct ImportedMotionDocument{
    pub revision:u32,pub current:Option<MotionScenarioRecord>,pub history:Vec<MotionScenarioRecord>,
}
impl ImportedMotionDocument{pub fn is_empty(&self)->bool{self.current.is_none()&&self.history.is_empty()&&self.revision==0}}

mod envelope_preview;
pub use envelope_preview::{model_envelope_preview,ModelEnvelopePreview,ModelEnvelopeRow};
