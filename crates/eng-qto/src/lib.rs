#![deny(clippy::float_arithmetic)]

//! Source-traced quantity takeoff: native Decimal measures and independently reconciled numerical CAD layers.
//!
//! Governance:
//! - Strictly excludes `TagClassification::Draft` entities from official QTO & lists them
//!   explicitly in `unclassified_draft_ids` so engineers can audit zero-omission compliance.
//! - Native lengths/deductions/mass use Decimal; horizontal CAD layer geometry is numerical.
//! - Explicit category-bound project assumptions are not formal NRM2 certification. Unsupported
//!   geometry, materials and composite quantities remain flagged, rather than fabricated.

use eng_bim::{EngineeringEntity, EntityCategory};
use eng_core::ExactMeasures;
use eng_props::PropertyLibrary;
use eng_tags::TagClassification;
use rust_decimal::prelude::*;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
pub mod opening;
pub mod manual;
pub mod composite;
pub mod precision;
pub mod nrm2;
pub mod nrm2_extra;
pub mod nrm2_steel;
mod layers;
use opening::{opening_measure,OpeningTakeoff,OpeningRule};

/// Legacy native wall project assumption (not an across-category NRM2 rule).
pub const NRM2_OPENING_DEDUCTION_THRESHOLD_M2: Decimal = dec!(0.50);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QtoLineItem {
    pub line_id: String,
    pub entity_id: Uuid,
    pub entity_name: String,
    pub pbs_code: String,
    pub cbs_code: String,
    pub nrm_section: String,
    pub description: String,
    pub property_id: String,
    pub unit: String,
    pub raw_quantity: Decimal,
    pub wastage_pct: Decimal,
    pub billable_quantity: Decimal,
    pub mass_kg: Decimal,
    #[serde(default)]
    pub mass_known:bool,
    #[serde(default)]
    pub quantity_status:String,
    pub formula_audit: String,
    pub is_composite_subitem: bool,
    pub subitem_rate_override: Option<Decimal>,
    #[serde(default)] pub basis_sha256:String,
    #[serde(default)] pub model_quantity:Option<Decimal>,
    #[serde(default)] pub model_wastage_pct:Option<Decimal>,
    #[serde(default)] pub model_billable_quantity:Option<Decimal>,
    #[serde(default)] pub manual_review:Option<manual::ManualQuantityTrace>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub composite_trace:Option<composite::Trace>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub precision:Option<precision::Row>,
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct MeasurementTrace{
    pub entity_id:Uuid,pub entity_name:String,pub category:String,pub rule_id:String,pub rule_version:u32,
    pub source:String,pub host_length_m:Decimal,pub host_width_m:Decimal,pub host_height_m:Decimal,
    pub physical_gross_volume_m3:Option<Decimal>,pub physical_net_volume_m3:Option<Decimal>,
    pub contractual_net_volume_m3:Option<Decimal>,pub contractual_net_area_m2:Option<Decimal>,
    pub openings:Vec<OpeningTakeoff>,pub opening_rule:Option<OpeningRule>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QtoReport {
    #[serde(default)]
    pub measurement_traces:Vec<MeasurementTrace>,
    #[serde(default)]
    pub geometry_issues:Vec<String>,
    #[serde(default)]
    pub schedule_days: i32,
    pub total_classified_entities: usize,
    pub unclassified_draft_ids: Vec<Uuid>,
    pub unclassified_draft_names: Vec<String>,
    pub lines: Vec<QtoLineItem>,
    pub total_concrete_m3: Decimal,
    pub total_steel_kg: Decimal,
    pub total_mass_kg: Decimal,
    /// Missing/invalid material data prevents complete material quantity or valuation.
    #[serde(default)]
    pub material_issues: Vec<String>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub carbon_basis_issues:Vec<String>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub pricing_basis_issues:Vec<String>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub precision:Option<precision::Report>,
}

/// Computes exact zero-float analytical geometry measures for an entity.
pub fn measure_entity_exact(entity: &EngineeringEntity) -> ExactMeasures {
    let l = entity.dims.length.to_decimal_m();
    let w = entity.dims.width.to_decimal_m();
    let h = entity.dims.height.to_decimal_m();

    if let Some(ref cyl) = entity.cylinder {
        let vol = if eng_bim::KernelBrepEvidence::from_entity(entity).is_ok_and(|v|v.is_some()){
            let radius=cyl.outer_radius_m();let inner=cyl.inner_radius_m();
            eng_core::EXACT_PI*(radius*radius-inner*inner)*cyl.length.to_decimal_m()
        }else{cyl.volume_m3()};
        let outer = cyl.outer_surface_area_m2();
        return ExactMeasures {
            length_m: cyl.length.to_decimal_m(),
            width_m: cyl.outer_diameter.to_decimal_m(),
            height_m: cyl.outer_diameter.to_decimal_m(),
            gross_area_m2: outer,
            net_area_m2: outer,
            surface_area_m2: outer,
            formwork_area_m2: Decimal::ZERO,
            gross_volume_m3: vol,
            net_volume_m3: vol,
            opening_deduction_m2: Decimal::ZERO,
            opening_count: 0,
            count: Decimal::ONE,
        };
    }

    // Profile bodies carry integrated layer measurements in SI units.
    let profile = |k: &str| {
        entity
            .property_overrides
            .get(k)
            .and_then(|v| v.parse::<Decimal>().ok())
            .filter(|v| *v >= Decimal::ZERO)
    };
    let gross_vol = profile("cad.volume_m3").unwrap_or(l*w*h);
    let gross_area = match entity.category {
        EntityCategory::BimWall | EntityCategory::BimCurtainWall => l*h,
        EntityCategory::BimSlab | EntityCategory::SiteEarthworks => l*w,
        EntityCategory::MepDuct => Decimal::from(2)*(w+h)*l,
        _ => l*w,
    };

    let gross_area = match entity.category {
        EntityCategory::SketchExtrusion | EntityCategory::BimSlab => {
            profile("cad.area_m2").unwrap_or(gross_area)
        }
        _ => gross_area,
    };
    // Native opening rules are category-specific. Unsupported/invalid data
    // are excluded by run_qto; this compatibility helper is not a validity gate.
    let checked=if entity.openings.is_empty(){None}else{opening_measure(entity).ok()};
    let deducted_area=checked.as_ref().map(|(_,ops)|ops.iter().map(|o|o.commercial_area_m2).sum()).unwrap_or(Decimal::ZERO);
    let deducted_vol=checked.as_ref().map(|(_,ops)|ops.iter().map(|o|o.commercial_volume_m3).sum()).unwrap_or(Decimal::ZERO);

    let net_area = (gross_area - deducted_area).max(Decimal::ZERO);
    let net_vol = (gross_vol - deducted_vol).max(Decimal::ZERO);
    let formwork = if entity.property_overrides.contains_key(eng_bim::BOX_GIRDER_KEY){Decimal::ZERO}else{match entity.category {
        EntityCategory::BimColumn => entity.dims.lateral_area_m2(),
        EntityCategory::BimBeam => {
            // Soffit + 2 sides: (W + 2*H)*L
            ((w + Decimal::from(2) * h) * l)
                .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
        }
        EntityCategory::BimSlab => entity.dims.footprint_area_m2(),
        EntityCategory::BimWall => (net_area * Decimal::from(2))
            .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero),
        _ => Decimal::ZERO,
    }};

    ExactMeasures {
        length_m: l,
        width_m: w,
        height_m: h,
        gross_area_m2: gross_area,
        net_area_m2: net_area,
        surface_area_m2: profile("cad.surface_m2").unwrap_or_else(|| entity.dims.surface_area_m2()),
        formwork_area_m2: formwork,
        gross_volume_m3: gross_vol,
        net_volume_m3: net_vol,
        opening_deduction_m2: deducted_area,
        opening_count: entity.openings.len() as u32,
        count: Decimal::ONE,
    }
}

/// Validated, source-traced measurement. CAD layer quantities are already net:
/// never deduct native openings again. Imported reference meshes and invalid
/// derived quantities do not become official takeoff from envelopes.
pub fn measurement_trace(e:&EngineeringEntity)->Result<MeasurementTrace,String>{
    if [e.dims.length,e.dims.width,e.dims.height].iter().any(|d|!(1..=10_000_000_000_000).contains(&d.as_nm())){
        return Err("尺寸必须为正且不超过10km".into())
    }
    if eng_bim::legacy_vertical_tank(e){return Err("旧立罐轴向和底/顶待核；禁止将卧式/外包量代替壳体 / Legacy vertical tank axis and ends unverified".into())}
    if eng_bim::legacy_box_girder(e){return Err("旧箱梁截面和壁厚待核；不按实心外包计量 / Legacy box girder section unverified".into())}
    if e.is_reference_geometry(){return Err("参照几何或旧OBJ/DXF疑似包围盒，实体量未核定 / Reference geometry: solid quantity unknown".into())}
    let has_profile=e.property_overrides.contains_key("engcraft.profile.v1");
    let derived=["cad.volume_m3","cad.area_m2","cad.surface_m2"].iter().any(|k|e.property_overrides.contains_key(*k));
    if derived&&!has_profile{return Err("有派生数量但缺少原始CAD轮廓".into())}
    if has_profile{
        if e.cylinder.is_some()||!e.openings.is_empty(){return Err("CAD净轮廓与原生洞口/圆柱混用，禁止重复扣减".into())}
        layers::verify(e)?;
    }
    if let Some(cyl)=&e.cylinder{
        if e.dims.length!=cyl.length||e.dims.width!=cyl.outer_diameter||e.dims.height!=cyl.outer_diameter{return Err("原生圆柱只核定X轴且外界须匹配；不猜轴向 / Native cylinder X-axis bounds mismatch".into());}
        if !e.openings.is_empty(){return Err("圆柱与原生洞口混用".into())}
        if !(1..=10_000_000_000_000).contains(&cyl.outer_diameter.as_nm())||!(1..=10_000_000_000_000).contains(&cyl.length.as_nm())||cyl.wall_thickness.as_nm()<0||cyl.wall_thickness.as_nm()>cyl.outer_diameter.as_nm()/2{
            return Err("圆柱尺寸或壁厚无效".into())
        }
    }
    let (opening_rule,openings)=if e.openings.is_empty(){(None,vec![])}else{let (r,o)=opening_measure(e)?;(Some(r),o)};
    let m=measure_entity_exact(e);
    let solid_native=matches!(e.category,EntityCategory::BimColumn|EntityCategory::BimBeam|EntityCategory::BimSlab|EntityCategory::BimWall|EntityCategory::SiteEarthworks|EntityCategory::SketchExtrusion);
    let known_volume=solid_native||has_profile||e.cylinder.is_some();
    let physical=known_volume.then(||m.gross_volume_m3-openings.iter().map(|o|o.actual_volume_m3).sum::<Decimal>());
    let area_supported=if has_profile{matches!(e.category,EntityCategory::SketchExtrusion|EntityCategory::BimSlab)}else{e.cylinder.is_some()||matches!(e.category,EntityCategory::BimWall|EntityCategory::BimCurtainWall|EntityCategory::BimSlab|EntityCategory::SiteEarthworks|EntityCategory::SketchExtrusion|EntityCategory::MepDuct)};
    let (id,source)=if e.property_overrides.contains_key(eng_bim::KERNEL_BREP_KEY){("freecad-native-equivalent-v1".into(),"Actual FreeCAD Part BRep with independently reconciled native material geometry; physical volume separate from contract measurement; pipe area is outer coating surface".into())}else if e.property_overrides.contains_key(eng_bim::VERTICAL_TANK_KEY){("vertical-tank-z-open-v1".into(),"256-facet inscribed polygon material volume; Z-axis annular shell and flat bottom, open top; nominal circular capacity separate, not commercial or pressure certification".into())}else if e.property_overrides.contains_key(eng_bim::BOX_GIRDER_KEY){("box-girder-open-x-v1".into(),"Explicit X-axis uniform hollow rectangular section; net material area times length, open ends, no plates or prestress; project basis, not standard certification".into())}else if let Some(r)=&opening_rule{(r.id.clone(),r.source.clone())}else if has_profile{("cad-committed-net-v1".into(),"CAD original horizontal layers numerically reconciled; numerical geometry; already net, gross-before-cut unavailable".into())}else if e.cylinder.is_some(){("native-cylinder-v1".into(),"native analytic cylinder or pipe; exact stored dimensions and fixed pi; hollow material net".into())}else if solid_native{("native-rect-solid-v1".into(),"native rectangular solid prism, not a normative measurement standard".into())}else{("native-envelope-v1".into(),"native envelope only: physical material volume/mass unknown".into())};
    Ok(MeasurementTrace{entity_id:e.id,entity_name:e.name.clone(),category:e.category.as_str().into(),rule_id:id,rule_version:1,source,host_length_m:m.length_m,host_width_m:m.width_m,host_height_m:m.height_m,
        physical_gross_volume_m3:if has_profile||e.cylinder.is_some(){None}else{known_volume.then_some(m.gross_volume_m3)},physical_net_volume_m3:physical,contractual_net_volume_m3:known_volume.then_some(m.net_volume_m3),contractual_net_area_m2:area_supported.then_some(m.net_area_m2),openings,opening_rule})

}

/// Runs validated project-assumption QTO, with unsupported/unconfirmed quantities reported separately.
pub fn run_qto(entities: &[EngineeringEntity], prop_lib: &PropertyLibrary) -> QtoReport {
    run_qto_with_policy(entities,prop_lib,None)
}
pub fn run_qto_with_policy(entities:&[EngineeringEntity],prop_lib:&PropertyLibrary,requested:Option<&precision::Policy>)->QtoReport{
    // A corrupt saved policy is never silently priced on a different basis.
    let invalid=requested.and_then(|p|p.validate().err());
    let policy=requested.filter(|_|invalid.is_none());
    let mut lines = Vec::new();
    let mut unclassified_draft_ids = Vec::new();
    let mut unclassified_draft_names = Vec::new();
    let mut classified_count = 0usize;
    let mut material_issues=Vec::new();
    let mut geometry_issues=Vec::new();let mut measurement_traces=Vec::new();let mut carbon_basis_issues=Vec::new();let mut pricing_basis_issues=Vec::new();
    let mut seen=std::collections::BTreeSet::new();
    let duplicates:std::collections::BTreeSet<_>=entities.iter().filter_map(|e|if !seen.insert(e.id){Some(e.id)}else{None}).collect();
    let mut total_concrete_m3 = Decimal::ZERO;
    let mut total_steel_kg = Decimal::ZERO;
    let mut total_mass_kg = Decimal::ZERO;

    for ent in entities {
        let line_start = lines.len();
        if ent.is_reference_geometry(){if matches!(ent.classification,TagClassification::Draft){unclassified_draft_ids.push(ent.id);unclassified_draft_names.push(ent.name.clone());}geometry_issues.push(format!("{} [{}]: {}",ent.name,ent.id,if eng_bim::legacy_vertical_tank(ent){"旧立罐轴向和壳体/底顶待核 / Legacy vertical tank unverified"}else if eng_bim::legacy_box_girder(ent){"旧箱梁截面和壁厚待核；不按实心外包计量 / Legacy box girder section unverified"}else{"参照或无效几何：实体量待核 / Reference or invalid geometry: solid quantity unknown"}));continue;}
        let (pbs, cbs) = match &ent.classification {
            TagClassification::Draft => {
                unclassified_draft_ids.push(ent.id);
                unclassified_draft_names.push(ent.name.clone());
                continue;
            }
            TagClassification::Classified { pbs, cbs } => {
                (pbs, cbs)
            }
        };

        if duplicates.contains(&ent.id){geometry_issues.push(format!("{} [{}]: duplicate entity UUID, excluded from takeoff",ent.name,ent.id));continue;}
        let trace=match measurement_trace(ent){Ok(t)=>t,Err(e)=>{geometry_issues.push(format!("{} [{}]: {}",ent.name,ent.id,e));continue;}};
        let m = measure_entity_exact(ent);
        let prop_id = ent.property_id.clone().unwrap_or_default();
        let profile = prop_lib.get(&prop_id).filter(|p|p.validate().is_ok());
        if profile.is_none(){
            material_issues.push(format!("{} [{}]: missing or invalid material; mass unknown, pricing incomplete",ent.name,ent.id));
        }
        let density=profile.map(|p|p.physical.density_kg_m3).unwrap_or(Decimal::ZERO);
        let wastage=profile.filter(|p|p.cost.unit==cbs.unit).map(|p|p.cost.wastage_pct).unwrap_or(Decimal::ZERO);
        if let Some(p)=profile{if p.cost.unit!=cbs.unit{material_issues.push(format!("{}: CBS unit {} vs material unit {}; billable waste basis unknown",ent.name,cbs.unit,p.cost.unit));}}

        let display=|v:Option<Decimal>|v.map(|d|d.to_string()).unwrap_or("UNKNOWN".into());
        let rule_detail=trace.opening_rule.as_ref().map(|r|format!("; opening area threshold={} m2; user basis confirmed={}",r.threshold_m2,r.confirmed)).unwrap_or_default();
        let rule_summary=format!("rule={} v{}{}; {}; physical net={} m3; contractual net={} m3",trace.rule_id,trace.rule_version,rule_detail,trace.source,display(trace.physical_net_volume_m3),display(trace.contractual_net_volume_m3));
        if trace.opening_rule.as_ref().is_some_and(|r|!r.confirmed){geometry_issues.push(format!("{}: opening measurement rule is an unconfirmed project assumption; commercial quantity provisional",ent.name));}
        if trace.physical_net_volume_m3.is_none(){geometry_issues.push(format!("{}: physical material volume/mass unknown; envelope cannot be treated as solid",ent.name));}
        measurement_traces.push(trace.clone());
        let physical_vol=trace.physical_net_volume_m3;
        let known_mass=physical_vol.zip(profile).map(|(v,p)|{let mass=v*p.physical.density_kg_m3;if policy.is_some(){mass}else{precision::round(mass,3)}});
        let mass_kg=known_mass.unwrap_or(Decimal::ZERO);
        total_mass_kg+=mass_kg;
        if profile.is_some_and(|p|p.category=="Concrete"){total_concrete_m3+=physical_vol.unwrap_or_default();}
        if profile.is_some_and(|p|p.category=="StructuralSteel"){total_steel_kg+=mass_kg;}
        if cbs.unit=="kg" && known_mass.is_none(){continue;}
        if !matches!(cbs.unit.as_str(),"kg"|"m3"|"m2"|"m"|"nr"){
            material_issues.push(format!("{}: unsupported CBS unit {}",ent.name,cbs.unit));continue;
        }
        if cbs.unit=="m3"&&trace.contractual_net_volume_m3.is_none()||cbs.unit=="m2"&&trace.contractual_net_area_m2.is_none(){
            geometry_issues.push(format!("{}: category has no supported verified {} measurement rule",ent.name,cbs.unit));continue;
        }
        if cbs.unit=="m"&&!(ent.cylinder.is_some()||matches!(ent.category,EntityCategory::BimBeam|EntityCategory::BimColumn|EntityCategory::BimWall|EntityCategory::MepPipe|EntityCategory::MepDuct|EntityCategory::MepCableTray)){geometry_issues.push(format!("{}: unsupported native length rule",ent.name));continue;}
        classified_count+=1;
        let (raw_qty, formula) = match cbs.unit.as_str() {
            "m3" => {
                (
                    m.net_volume_m3,
                    format!(
                        "Commercial NetVol = measured base {} m3 - validated deduction {} m3 = {} m3",
                        m.gross_volume_m3, m.gross_volume_m3-m.net_volume_m3, m.net_volume_m3
                    ),
                )
            }
            "m2" => (
                m.net_area_m2,
                format!(
                    "Commercial measured area = verified category face/exterior/projected base({} m2) - category rule deduction({} m2) = {} m2",
                    m.gross_area_m2, m.opening_deduction_m2, m.net_area_m2
                ),
            ),
            "m" => (
                if ent.category==EntityCategory::BimColumn&&ent.cylinder.is_none(){m.height_m}else{m.length_m},
                format!("Native linear extent = {} m (not a routed centerline)", if ent.category==EntityCategory::BimColumn&&ent.cylinder.is_none(){m.height_m}else{m.length_m}),
            ),
            "kg" => {
                (
                    mass_kg,
                    format!(
                        "Mass = verified physical net volume({} m3) x Density({} kg/m3) = {} kg",
                        display(physical_vol), density, mass_kg
                    ),
                )
            }
            _ => (Decimal::ONE, "Unit Count = 1 nr".to_string()),
        };

        let model_quantity=raw_qty;
        let model_wastage_pct=wastage;
        let original_allowance=raw_qty*(Decimal::ONE+wastage/dec!(100));
        let model_billable_quantity=if policy.is_some(){original_allowance}else{precision::round(original_allowance,3)};
        let basis_sha256=manual::basis_hash(ent,&trace,profile,raw_qty,wastage);
        let manual_review=manual::evaluate(ent,&trace,profile,&cbs.unit,raw_qty,wastage,&basis_sha256);
        let applied=manual_review.as_ref().filter(|v|v.status=="APPLIED").and_then(|v|v.rule.as_ref());
        if let Some(reason)=manual_review.as_ref().and_then(|v|v.reason.as_ref()){geometry_issues.push(format!("{} [{}]: {}",ent.name,ent.id,reason));}
        let raw_qty=applied.and_then(|v|v.quantity).unwrap_or(raw_qty);
        let wastage=applied.and_then(|v|v.wastage_pct).unwrap_or(wastage);
        let exact_allowance=raw_qty*(Decimal::ONE+wastage/dec!(100));
        let precision=policy.and_then(|p|precision::row(p,&cbs.unit,raw_qty,exact_allowance));
        if let Some(reason)=precision.as_ref().and_then(|p|p.price_reason.as_ref()){pricing_basis_issues.push(format!("{} [{}]: {reason}",ent.name,ent.id));}
        let billable=precision.as_ref().map_or_else(||precision::round(exact_allowance,3),|p|p.charge_quantity);

        lines.push(QtoLineItem {
            line_id: format!("QTO-{}-MAIN", ent.id),
            entity_id: ent.id,
            entity_name: ent.name.clone(),
            pbs_code: pbs.full_code(),
            cbs_code: cbs.cbs_code.clone(),
            nrm_section: cbs.nrm_work_section.clone(),
            description: cbs.boq_description.clone(),
            property_id: prop_id.clone(),
            unit: cbs.unit.clone(),
            raw_quantity: if policy.is_some(){raw_qty}else{precision::round(raw_qty,3)},
            wastage_pct: wastage,
            billable_quantity: billable,
            mass_kg,
            mass_known:known_mass.is_some(),quantity_status:if manual_review.as_ref().is_some_and(|m|m.reason.is_some()){ "REVIEW: manual quantity not applied; measured basis only".into()}else if applied.is_some(){"REVIEWED manual commercial quantity / project evidence".into()}else if trace.opening_rule.as_ref().is_some_and(|r|!r.confirmed){"PROVISIONAL project opening rule".into()}else{"Validated geometry / project measurement basis".into()},
            formula_audit:format!("{formula} | {rule_summary} | mass basis physical volume={} m3 x density={} kg/m3; {} | material source: {}",display(physical_vol),density,if known_mass.is_none(){"UNKNOWN mass; 0 placeholder excluded from known mass subtotal"}else{"all validated openings deducted"},profile.map(|p|p.source_description()).unwrap_or("unassigned"))+ &manual_review.as_ref().map(|m|format!(" | Manual commercial review {}: measured {} {}, original wastage {}%; effective raw {} {}, effective wastage {}%; rule {} / {}; source {}; basis {}",m.status,m.model_quantity,cbs.unit,m.model_wastage_pct,raw_qty,cbs.unit,wastage,m.rule.as_ref().map(|r|r.rule_version).unwrap_or(0),m.rule.as_ref().map(|r|r.revision).unwrap_or(0),m.rule.as_ref().map(|r|r.evidence.as_str()).unwrap_or("invalid source"),basis_sha256)).unwrap_or_default(),
            is_composite_subitem: false,
            subitem_rate_override: None,
            basis_sha256,model_quantity:Some(model_quantity),model_wastage_pct:Some(model_wastage_pct),model_billable_quantity:Some(model_billable_quantity),manual_review,composite_trace:None,precision:precision.clone(),
        });

        if let Some(p)=precision{lines.last_mut().unwrap().formula_audit.push_str(&p.formula());}
        if cbs.composite_recipe.is_some(){
            match composite::evaluate_with_policy(ent,lines.last().unwrap(),prop_lib,policy){
                Ok((mut children,pissues,cissues))=>{lines.append(&mut children);pricing_basis_issues.extend(pissues);carbon_basis_issues.extend(cissues);},
                Err(e)=>geometry_issues.push(format!("{} [{}]: {}",ent.name,ent.id,e)),
            }
        }else if let Some(raw)=ent.property_overrides.get(composite::KEY){
            // Explicitly retired historical records remain auditable without
            // charging a no-longer-applicable recipe.
            if composite::decode(raw).map_or(true,|r|r.active){
                geometry_issues.push(format!("{} [{}]: 复合清单规则、身份或主项分类已变化",ent.name,ent.id));
            }
        }
        if ent.property_overrides.get("cad.source_sketch_stale").is_some_and(|v| v == "true") || ent.property_overrides.get("cad.feature_dependency_stale").is_some_and(|v| v == "true") {
            geometry_issues.push(format!("{}: committed geometry has stale source/feature dependencies; measured quantity requires review",ent.name));
            for line in &mut lines[line_start..] {
                line.formula_audit.push_str(" | REVIEW: source sketch changed or model feature dependency requires review; quantity is committed model, not rebuilt geometry");
            }
        }
    }

    if let Some(err)=invalid{
        pricing_basis_issues.push(format!("数量精度配置无效，未计价：{err}"));
        geometry_issues.push("数量精度配置无效；原几何和历史记录保留，须复核政策".into());
        lines.clear();
    }
    let report_precision=policy.map(|p|precision::report(p,&lines,total_concrete_m3,total_mass_kg,total_steel_kg));
    QtoReport {
        precision:report_precision,
        measurement_traces,geometry_issues,carbon_basis_issues,pricing_basis_issues,
        schedule_days: eng_bim::schedule_days(entities),
        total_classified_entities: classified_count,
        material_issues,
        unclassified_draft_ids,
        unclassified_draft_names,
        lines,
        total_concrete_m3: if policy.is_some(){total_concrete_m3}else{precision::round(total_concrete_m3,3)},
        total_steel_kg: if policy.is_some(){total_steel_kg}else{precision::round(total_steel_kg,2)},
        total_mass_kg: if policy.is_some(){total_mass_kg}else{precision::round(total_mass_kg,2)},
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eng_bim::{ParametricBindings, TimeConstraint};
    use eng_core::{ExactDimension3D, ExactOpening, FixedLength, FixedPoint3D};
    use eng_tags::{CbsTag, PbsTag, RibaStage};
    use std::collections::BTreeMap;

    #[test]
    fn nrm2_deducts_only_openings_at_or_above_0_50_m2() {
        let wall = EngineeringEntity {
            id: Uuid::new_v4(),
            name: "North Wall".into(),
            assembly_group: "Building".into(),
            storey: "L01".into(),
            category: EntityCategory::BimWall,
            origin: FixedPoint3D::ORIGIN,
            dims: ExactDimension3D::from_mm(10_000, 200, 4_000), // 40 m2 gross
            cylinder: None,
            openings: vec![
                ExactOpening {
                    orientation:None,
                    id: "op1".into(),
                    label: "Small Louver (0.36 m2 - NOT deducted)".into(),
                    width: FixedLength::from_mm(600),
                    height: FixedLength::from_mm(600),
                    offset_x: FixedLength::from_mm(1000),
                    sill_height: FixedLength::from_mm(2000),
                },
                ExactOpening {
                    orientation:None,
                    id: "op2".into(),
                    label: "Double Door (4.00 m2 - DEDUCTED)".into(),
                    width: FixedLength::from_mm(2000),
                    height: FixedLength::from_mm(2000),
                    offset_x: FixedLength::from_mm(4000),
                    sill_height: FixedLength::ZERO,
                },
            ],
            param_bindings: ParametricBindings::default(),
            classification: TagClassification::Classified {
                pbs: PbsTag::new(
                    "EPC",
                    RibaStage::S4TechnicalDesign,
                    "L01",
                    "Ss_25_10_30",
                    "ARC",
                    1,
                    "Wall",
                )
                .unwrap(),
                cbs: CbsTag::new(
                    "rics-nrm-intl",
                    "CBS-02.5.1",
                    "NRM2-14.1.1",
                    "Wall",
                    "m2",
                    None,
                )
                .unwrap(),
            },
            property_id: Some("mat-wall-pir".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint::default(),
            locked_by: None,
            color_hex: "#94a3b8".into(),
        };
        let m = measure_entity_exact(&wall);
        assert_eq!(m.gross_area_m2, dec!(40));
        assert_eq!(m.opening_deduction_m2, dec!(4)); // 0.36 m2 ignored!
        assert_eq!(m.net_area_m2, dec!(36));
        let baseline = run_qto(&[wall.clone()], &PropertyLibrary::default());
        // 8m³ gross less both 0.36m² and 4m² physical openings × 0.2m = 7.128m³.
        assert_eq!(baseline.total_mass_kg,dec!(1283.04));
        assert_eq!(baseline.lines[0].raw_quantity,dec!(36)); // commercial area unchanged
        let mut stale = wall;
        stale.property_overrides.insert("cad.source_sketch_stale".into(), "true".into());
        let reviewed = run_qto(&[stale.clone()], &PropertyLibrary::default());
        stale.property_overrides.remove("cad.source_sketch_stale");stale.property_overrides.insert("cad.feature_dependency_stale".into(),"true".into());
        let dependent=run_qto(&[stale],&PropertyLibrary::default());
        assert_eq!(reviewed.lines.len(),dependent.lines.len());
        for (old,new) in reviewed.lines.iter().zip(&dependent.lines){assert_eq!(old.raw_quantity,new.raw_quantity);assert_eq!(old.formula_audit,new.formula_audit);}
        assert!(!baseline.lines.is_empty());
        assert_eq!(baseline.lines.len(), reviewed.lines.len());
        for (old, new) in baseline.lines.iter().zip(&reviewed.lines) {
            assert_eq!(old.raw_quantity, new.raw_quantity);
            assert_eq!(old.billable_quantity, new.billable_quantity);
            assert!(new.formula_audit.contains("REVIEW: source sketch changed"));
        }
    }
}
