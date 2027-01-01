//! Versioned, explicit commercial quantity review. Never changes physical geometry.
use super::*;
use eng_props::PropertyProfile;
use sha2::{Digest,Sha256};

pub const KEY:&str="qto.manual_quantity_v1";
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ManualQuantityRule {
    pub rule_version:u32,
    pub record_id:Uuid,
    pub revision:u32,
    pub unit:String,
    pub quantity:Option<Decimal>,
    pub wastage_pct:Option<Decimal>,
    pub evidence:String,
    pub basis_sha256:String,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct ManualQuantityTrace {
    pub status:String,
    pub model_quantity:Decimal,
    pub model_wastage_pct:Decimal,
    pub rule:Option<ManualQuantityRule>,
    pub reason:Option<String>,
}
/// Hash only the measured inputs and commercial unit plus material quantity
/// basis, not price, lock, time, or this review record. Conservative source
/// revision checks also cover exact geometry, actual layer profile and openings.
pub fn basis_hash(e:&EngineeringEntity,t:&MeasurementTrace,profile:Option<&PropertyProfile>,raw:Decimal,waste:Decimal)->String{
    let keys=["engcraft.profile.v1","engos.reference.mesh","cad.volume_m3","cad.area_m2","cad.surface_m2","cad.source_sketch_id","cad.source_sketch_version","cad.source_sketch_stale","cad.feature_dependency_stale","qto.opening_rule","qto.opening_rule_source","qto.opening_threshold_m2"];
    let mut props:Vec<_>=keys.into_iter().map(|k|(k,e.property_overrides.get(k))).collect();
    if e.property_overrides.contains_key(eng_bim::BOX_GIRDER_KEY){props.push((eng_bim::BOX_GIRDER_KEY,e.property_overrides.get(eng_bim::BOX_GIRDER_KEY)));}
    if e.property_overrides.contains_key(eng_bim::VERTICAL_TANK_KEY){props.push((eng_bim::VERTICAL_TANK_KEY,e.property_overrides.get(eng_bim::VERTICAL_TANK_KEY)));}
    if e.property_overrides.contains_key(eng_bim::KERNEL_BREP_KEY){props.push((eng_bim::KERNEL_BREP_KEY,e.property_overrides.get(eng_bim::KERNEL_BREP_KEY)));}
    let material=profile.map(|p|(&p.id,&p.category,p.physical.density_kg_m3,&p.cost.unit,p.cost.wastage_pct));
    let mut trace=t.clone();trace.entity_name.clear();
    let data=serde_json::to_vec(&(&e.id,&e.origin,&e.dims,&e.cylinder,&e.openings,&e.category,&e.classification,&e.property_id,props,trace,material,raw,waste)).expect("serializable takeoff basis");
    format!("{:x}",Sha256::digest(data))
}
pub fn decode(raw:&str)->Result<ManualQuantityRule,String>{
    if raw.len()>8192{return Err("人工计量记录超过安全长度".into())}
    serde_json::from_str(raw).map_err(|_|"人工计量记录格式无效".into())
}
impl ManualQuantityRule {
    pub fn validate(&self,unit:&str,hash:&str)->Result<(),String>{
        if self.rule_version!=1||self.revision==0||self.record_id.is_nil(){return Err("人工计量规则版本/ID无效".into())}
        if self.unit!=unit||!matches!(unit,"m3"|"m2"|"m"|"kg"|"nr"){return Err("人工计量单位与CBS不一致".into())}
        if self.evidence.trim().is_empty()||self.evidence.chars().count()>500{return Err("人工计量必须填写1–500字项目依据".into())}
        if self.quantity.is_none()&&self.wastage_pct.is_none(){return Err("至少输入人工原量或损耗率".into())}
        if let Some(q)=self.quantity{if q<Decimal::ZERO||q>dec!(1000000000)||q.normalize().scale()>6||(unit=="nr"&&q.fract()!=Decimal::ZERO){return Err("人工数量应在0–10⁹、最多6位小数；nr必须为整数".into())}}
        if let Some(w)=self.wastage_pct{if w<Decimal::ZERO||w>dec!(100)||w.normalize().scale()>4||(unit=="nr"&&w!=Decimal::ZERO){return Err("损耗率应在0–100%、最多4位小数；nr不允许非零人工损耗".into())}}
        if self.basis_sha256!=hash{return Err("模型/分类/计量规则或材料数量依据已变化；原人工量待重新复核".into())}
        Ok(())
    }
}
/// Review persisted rule against fresh inputs; stale/invalid values do not
/// override authoritative measured values but are reported as incomplete.
pub fn evaluate(e:&EngineeringEntity,t:&MeasurementTrace,profile:Option<&PropertyProfile>,unit:&str,raw:Decimal,waste:Decimal,hash:&str)->Option<ManualQuantityTrace>{
    let text=e.property_overrides.get(KEY)?;
    let result=decode(text);let rule=result.as_ref().ok().cloned();
    let check=result.and_then(|r|{
        if t.physical_net_volume_m3.is_none()||e.classification.cbs().is_some_and(|c|c.composite_recipe.is_some())||t.opening_rule.as_ref().is_some_and(|r|!r.confirmed)||profile.is_none_or(|p|p.cost.unit!=unit)||e.property_overrides.get("cad.source_sketch_stale").is_some_and(|v|v=="true")||e.property_overrides.get("cad.feature_dependency_stale").is_some_and(|v|v=="true"){return Err("基础计量、材料单位或几何来源待核；人工量不生效".into())}
        r.validate(unit,hash)
    });
    Some(ManualQuantityTrace{status:if check.is_ok(){"APPLIED".into()}else{"REVIEW_REQUIRED".into()},model_quantity:raw,model_wastage_pct:waste,rule,reason:check.err()})
}
/// A selected main line is the only allowed target. Validation requires a
/// fresh measured line and its exact original basis, not a prior override.
pub fn make_rule(e:&EngineeringEntity,line:&QtoLineItem,quantity:Option<Decimal>,waste:Option<Decimal>,evidence:&str)->Result<ManualQuantityRule,String>{
    if e.locked_by.is_some(){return Err("锁定构件不可修改人工量".into())}
    if line.entity_id!=e.id||line.is_composite_subitem||!line.mass_known||line.basis_sha256.is_empty()||e.classification.cbs().is_some_and(|c|c.composite_recipe.is_some()){return Err("必须选择已核定的主计量行".into())}
    let existing=e.property_overrides.get(KEY).map(|v|decode(v)).transpose()?;
    let (id,revision)=match existing{Some(r)=>(r.record_id,r.revision.checked_add(1).ok_or("人工计量版本溢出")?),None=>(Uuid::new_v4(),1)};
    let r=ManualQuantityRule{rule_version:1,record_id:id,revision,unit:line.unit.clone(),quantity,wastage_pct:waste,evidence:evidence.trim().into(),basis_sha256:line.basis_sha256.clone()};r.validate(&line.unit,&line.basis_sha256)?;Ok(r)
}

#[test]
fn explicit_manual_rule_unit_precision_evidence_and_source_limits(){
 let mut r=ManualQuantityRule{rule_version:1,record_id:Uuid::from_u128(17),revision:1,unit:"nr".into(),quantity:Some(dec!(2)),wastage_pct:Some(Decimal::ZERO),evidence:"Synthetic project evidence".into(),basis_sha256:"hash".into()};
 assert!(r.validate("nr","hash").is_ok());
 r.quantity=Some(dec!(1.5));assert!(r.validate("nr","hash").is_err());r.quantity=Some(dec!(2));r.wastage_pct=Some(dec!(5));assert!(r.validate("nr","hash").is_err());
 r.unit="m3".into();r.quantity=Some(dec!(1.0000001));r.wastage_pct=None;assert!(r.validate("m3","hash").is_err());
 r.quantity=Some(dec!(1000000001));assert!(r.validate("m3","hash").is_err());r.quantity=Some(dec!(1.234567));assert!(r.validate("m3","hash").is_ok());
 assert!(r.validate("kg","hash").is_err());assert!(r.validate("m3","changed").is_err());r.evidence.clear();assert!(r.validate("m3","hash").is_err());
 assert!(decode("invalid").is_err());assert!(decode(&"x".repeat(8193)).is_err());
}
