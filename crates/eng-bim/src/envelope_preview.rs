//! Non-executable display envelopes. Declared outer dimensions are not an
//! independently verified solid, collision shape, material quantity or dynamics model.
use super::*;
use sha2::{Digest,Sha256};
use std::collections::BTreeSet;

#[derive(Clone,Debug,Serialize)]
pub struct ModelEnvelopeRow{
    pub source_uuid:Uuid,pub source_name:String,pub source_category:String,pub source_sha256:String,
    pub source_kind:String,pub reference:bool,pub origin_mm:[Decimal;3],pub size_mm:[Decimal;3],
}
#[derive(Clone,Debug,Serialize)]
pub struct ModelEnvelopePreview{
    pub schema:&'static str,pub representation:&'static str,pub coordinate_space:&'static str,pub length_unit:&'static str,
    pub project_id:String,pub model_revision:u32,pub executable:bool,pub geometry_verified:bool,
    pub formal_quantities:bool,pub collision_geometry:bool,pub dynamics_executed:bool,pub solidcraft_compatibility:&'static str,
    pub envelopes:Vec<ModelEnvelopeRow>,
}
/// Explicit all-or-nothing visualization of stored bounding extents only.
/// In particular, native openings/curves/layers and reference meshes are not
/// replaced by physical solids; no mass or classifications are emitted.
pub fn model_envelope_preview(project_id:&str,revision:u32,entities:&[EngineeringEntity])->Result<ModelEnvelopePreview,String>{
    if entities.is_empty(){return Err("模型为空，无包络预览".into());}
    if entities.len()>10000{return Err("包络预览最多10000个构件；请选择子范围".into());}
    let mut ids=BTreeSet::new();let mut rows=vec![];
    for e in entities{
        let error=|reason:&str|format!("{} [{}]: {reason}",e.name,e.id);
        if e.id.is_nil()||!ids.insert(e.id){return Err(error("构件UUID无效或重复"));}
        let status=reference_geometry_status(e);
        if status==ReferenceGeometryStatus::InvalidProvenance{return Err(error("参照来源记录异常"));}
        if ["cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|e.property_overrides.get(*k).is_some_and(|s|s=="true")){
            return Err(error("源几何待复核；不生成包络预览"));
        }
        let org=[e.origin.x,e.origin.y,e.origin.z].map(|v|v.as_nm());
        let dims=[e.dims.length,e.dims.width,e.dims.height].map(|v|v.as_nm());
        if org.iter().any(|n|!(-1_000_000_000_000_000..=1_000_000_000_000_000).contains(n))
            ||dims.iter().any(|n|!(1..=10_000_000_000_000).contains(n)){return Err(error("包络坐标/尺寸无效或超出支持范围"));}
        for i in 0..3{if org[i].checked_add(dims[i]).is_none_or(|n|!(-1_000_000_000_000_000..=1_000_000_000_000_000).contains(&n)){
            return Err(error("包络终点超出支持范围"));
        }}
        let kind=match status{
            ReferenceGeometryStatus::ReferenceMesh=>"reference_mesh",
            ReferenceGeometryStatus::ReferenceEnvelope=>"reference_envelope",
            ReferenceGeometryStatus::LegacySuspect=>"legacy_reference_suspect",
            ReferenceGeometryStatus::InvalidProvenance=>unreachable!(),
            ReferenceGeometryStatus::Native if e.property_overrides.contains_key("engcraft.profile.v1")=>"stored_polygon_layers",
            ReferenceGeometryStatus::Native if e.cylinder.is_some()=>"stored_native_cylinder",
            ReferenceGeometryStatus::Native if !e.openings.is_empty()=>"stored_native_openings",
            ReferenceGeometryStatus::Native=>"stored_dimensions_only",
        };
        let source=serde_json::to_value(e).map_err(|e|e.to_string())?;
        let source_sha256=format!("{:x}",Sha256::digest(serde_json::to_vec(&source).map_err(|e|e.to_string())?));
        rows.push(ModelEnvelopeRow{source_uuid:e.id,source_name:e.name.clone(),source_category:e.category.as_str().into(),source_sha256,source_kind:kind.into(),reference:status!=ReferenceGeometryStatus::Native,
            origin_mm:[e.origin.x,e.origin.y,e.origin.z].map(|v|v.to_decimal_mm()),size_mm:[e.dims.length,e.dims.width,e.dims.height].map(|v|v.to_decimal_mm())});
    }
    Ok(ModelEnvelopePreview{schema:"engos.model-envelope-preview.v1",representation:"stored_axis_aligned_outer_dimensions_preview_only",coordinate_space:"committed_design_world_xyz_not_assembly_or_schedule",length_unit:"mm",project_id:project_id.into(),model_revision:revision,executable:false,geometry_verified:false,formal_quantities:false,collision_geometry:false,dynamics_executed:false,solidcraft_compatibility:"NOT_VERIFIED",envelopes:rows})
}
