//! User-configured read-only material/section screening. No assumed engineering
//! loads, standard acceptance criterion, external solver or commercial approval.
use super::*;
use eng_core::Currency;
use eng_sim::{SimulationDomain,SimulationRequest,StructuralLoadKind,StructuralTrace,Support,run_case};
use std::collections::BTreeSet;

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct MaterialEvidence{
 pub material_id:String,pub physical_basis:String,pub price_basis:String,pub price_date:String,pub carbon_basis:String,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct MaterialScreeningRequest{
 pub entity_id:Uuid,pub materials:Vec<MaterialEvidence>,pub depths_mm:Vec<Decimal>,pub valuation_currency:Currency,
 pub support:Support,pub load_kind:StructuralLoadKind,pub uniform_load:Decimal,pub point_load_kn:Decimal,pub gravity:bool,
 pub deflection_denominator:Decimal,pub screen_factor:Decimal,pub engineering_basis:String,
 pub budget_cap:Option<Decimal>,pub carbon_cap_kg:Option<Decimal>,pub limits_basis:String,
}
#[derive(Debug,Clone,Serialize,Deserialize)]
pub struct ParetoCandidate{
 pub option_id:String,pub material_id:String,pub material_name:String,pub section_height_mm:Decimal,
 pub source_material_description:String,pub input_evidence:MaterialEvidence,pub material_snapshot:Option<eng_props::PropertyProfile>,
 pub physical_volume_m3:Option<Decimal>,pub physical_mass_kg:Option<Decimal>,pub commercial_quantity:Option<Decimal>,pub unit:Option<String>,
 pub direct_cost:Option<Decimal>,pub embodied_carbon_kgco2e:Option<Decimal>,pub carbon_factor:Option<Decimal>,pub carbon_quantity:Option<Decimal>,pub unit_rate:Option<Decimal>,pub source_currency:Option<String>,pub source_rate:Option<Decimal>,pub applied_fx:Option<Decimal>,
 pub safety_factor:Option<Decimal>,pub structural:Option<StructuralTrace>,pub structural_passed:bool,
 pub pricing_complete:bool,pub carbon_complete:bool,pub feasible:bool,pub is_pareto_optimal:bool,pub reasons:Vec<String>,
}
#[derive(Debug,Clone,Serialize,Deserialize)]
pub struct ParetoOptimizationReport{
 pub target_entity_id:Uuid,pub target_entity_name:String,pub currency:String,pub request:MaterialScreeningRequest,
 pub pricing_basis:eng_costing::pricing::PricingBasis,pub candidates:Vec<ParetoCandidate>,
 pub cost_preferred:Option<String>,pub carbon_preferred:Option<String>,
 pub scope:String,
}

fn evidence(s:&str)->bool{!s.trim().is_empty()&&s.chars().count()<=500}
fn exact(v:Decimal)->bool{v.normalize().scale()<=6}
fn valid_nonnegative(v:Decimal,max:Decimal)->bool{(Decimal::ZERO..=max).contains(&v)&&exact(v)}
impl MaterialScreeningRequest{
 pub fn validate(&self,entity:&EngineeringEntity)->Result<(),String>{
  if self.entity_id!=entity.id{return Err("比选目标ID与模型不一致".into());}
  if self.materials.is_empty()||self.materials.len()>8||self.depths_mm.is_empty()||self.depths_mm.len()>12||self.materials.len()*self.depths_mm.len()>64{return Err("选择1–8种材料及1–12个截面高度，最多64组候选".into());}
  if self.materials.iter().map(|m|m.material_id.as_str()).collect::<BTreeSet<_>>().len()!=self.materials.len()||self.depths_mm.iter().copied().collect::<BTreeSet<_>>().len()!=self.depths_mm.len(){return Err("材料或截面高度重复".into());}
  if self.materials.iter().any(|m|m.material_id.trim().is_empty()||m.physical_basis.chars().count()>500||m.price_basis.chars().count()>500||m.carbon_basis.chars().count()>500){return Err("材料ID与依据格式无效".into());}
  if self.depths_mm.iter().any(|v|!exact(*v)||!(dec!(20)..=dec!(5000)).contains(v)){return Err("候选高度20–5000mm，最多6位小数".into());}
  if !valid_nonnegative(self.uniform_load,dec!(1000000))||!valid_nonnegative(self.point_load_kn,dec!(1000000))||!exact(self.deflection_denominator)||!(Decimal::ONE..=dec!(1000000)).contains(&self.deflection_denominator)||!exact(self.screen_factor)||!(Decimal::ONE..=dec!(100)).contains(&self.screen_factor){return Err("载荷/挠度限值/筛查系数超出解析范围".into());}
  if !evidence(&self.engineering_basis){return Err("填写1–500字支承与荷载依据".into());}
  if self.budget_cap.into_iter().chain(self.carbon_cap_kg).any(|v|!valid_nonnegative(v,dec!(1000000000000))){return Err("目标限值须0–10^12，最多6位小数".into());}
  if (self.budget_cap.is_some()||self.carbon_cap_kg.is_some())&&!evidence(&self.limits_basis){return Err("填写1–500字目标限值依据".into());}
  Ok(())
 }
}
/// Construct a hypothetical *read-only* variant. For a profile/history driven
/// solid or parameter-bound height, a changed bbox is not actual geometry.
pub fn screening_variant(entity:&EngineeringEntity,material_id:&str,depth:Decimal)->Result<EngineeringEntity,String>{
 if entity.property_overrides.contains_key(eng_bim::VERTICAL_TANK_KEY)||eng_bim::legacy_vertical_tank(entity){return Err("立罐壳体不适用实心梁截面比选 / Tank shell outside solid-section screening".into());}
 if entity.property_overrides.contains_key(eng_bim::BOX_GIRDER_KEY)||eng_bim::legacy_box_girder(entity){return Err("空心或待核箱梁不适用实心矩形梁比选 / Hollow or unverified box girder is outside solid-section screening".into());}
 if entity.is_reference_geometry(){return Err("参照几何不可用于材料截面比选 / Reference geometry is not a solid".into());}
 if entity.cylinder.is_some()||!entity.openings.is_empty()||entity.property_overrides.contains_key("engos.reference.mesh")||["cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|entity.property_overrides.get(*k).is_some_and(|v|v=="true")){
  return Err("源几何存在开洞/圆管/参考网格或待复核依赖，不可比选矩形梁".into());
 }
 if depth!=entity.dims.height.to_decimal_mm()&&(entity.param_bindings.height_expr.is_some()||["engcraft.profile.v1","cad.volume_m3","cad.area_m2","cad.surface_m2","cad.source_sketch_id","cad.source_sketch_version"].iter().any(|k|entity.property_overrides.contains_key(*k))){
  return Err("特征或方程式驱动截面不可直接改高度；本阶段仅可用原高度比选材料".into());
 }
 if !exact(depth)||!(dec!(20)..=dec!(5000)).contains(&depth){return Err("候选高度20–5000mm，最多6位小数".into());}
 let mut v=entity.clone();v.dims.height=FixedLength::from_decimal_mm(depth).map_err(|_|"候选高度无法精确转换")?;v.property_id=Some(material_id.into());Ok(v)
}
pub fn run_pareto_optimization(entity:&EngineeringEntity,lib:&PropertyLibrary,cfg:&CostingConfig,fx:&FxRates,request:&MaterialScreeningRequest)->Result<ParetoOptimizationReport,String>{
 request.validate(entity)?;
 if request.valuation_currency!=cfg.display_currency{return Err("比选估价币种已变；确认新币种后再运行".into());}
 // Only direct cost of the selected component is compared; never assign an
 // entire project's indirect fees and taxes to one hypothetical variant.
 let mut direct_cfg=cfg.clone();direct_cfg.fee_items.clear();
 let mut candidates=Vec::new();
 for m in &request.materials{for h in &request.depths_mm{
  let id=format!("OPT-{:02}",candidates.len()+1);
  let profile=lib.get(&m.material_id);
  let mut c=ParetoCandidate{option_id:id,material_id:m.material_id.clone(),material_name:profile.map(|p|p.name.clone()).unwrap_or_else(||m.material_id.clone()),section_height_mm:*h,source_material_description:profile.map(|p|p.source_description().to_owned()).unwrap_or_default(),input_evidence:m.clone(),material_snapshot:profile.cloned(),physical_volume_m3:None,physical_mass_kg:None,commercial_quantity:None,unit:None,direct_cost:None,embodied_carbon_kgco2e:None,carbon_factor:None,carbon_quantity:None,unit_rate:None,source_currency:None,source_rate:None,applied_fx:None,safety_factor:None,structural:None,structural_passed:false,pricing_complete:false,carbon_complete:false,feasible:false,is_pareto_optimal:false,reasons:Vec::new()};
  let Some(p)=profile else{c.reasons.push("材料不存在".into());candidates.push(c);continue;};
  if let Err(e)=p.validate(){c.reasons.push(e);candidates.push(c);continue;}
  let variant=match screening_variant(entity,&m.material_id,*h){Ok(v)=>v,Err(e)=>{c.reasons.push(e);candidates.push(c);continue;}};
  if !evidence(&m.physical_basis){c.reasons.push("缺少材料性能依据，未筛查".into());candidates.push(c);continue;}
  let req=SimulationRequest{entity_id:entity.id,domain:SimulationDomain::PhysicalStructural,load_param:request.uniform_load,secondary_param:request.deflection_denominator,structural_load_kind:request.load_kind,structural_point_kn:request.point_load_kn,structural_screen_factor:request.screen_factor,plate:None};
  let sim=match run_case(&variant,lib,&req,request.support,request.gravity,10){Ok(s)=>s,Err(e)=>{c.reasons.push(e);candidates.push(c);continue;}};
  let Some(t)=sim.structural else{c.reasons.push("缺少受支持的解析结果".into());candidates.push(c);continue;};
  let zero_load=request.uniform_load==Decimal::ZERO&&request.point_load_kn==Decimal::ZERO&&!request.gravity;
  c.structural_passed=sim.passed&&!zero_load;
  c.safety_factor=t.bending_factor.into_iter().chain(t.shear_factor).min();
  c.physical_volume_m3=Some(t.length_m*t.area_m2);c.physical_mass_kg=c.physical_volume_m3.map(|v|v*t.density_kg_m3);
  if zero_load{c.reasons.push("载荷及自重均为零，不用于工程方案排名".into());}
  else if !sim.passed{c.reasons.push("未满足用户输入的应力/剪力/挠度或线性筛查限值".into());}
  c.structural=Some(t);
  if entity.property_overrides.contains_key("qto.manual_quantity_v1"){c.reasons.push("源构件存在人工商业量覆盖；候选量价须单独复核".into());candidates.push(c);continue;}
  let q=run_qto_with_policy(&[variant],lib,direct_cfg.quantity_precision.as_ref());let cost=evaluate_costing(&q,lib,&direct_cfg,fx);
  let q_ok=q.geometry_issues.is_empty()&&q.material_issues.is_empty()&&q.unclassified_draft_ids.is_empty()&&q.lines.len()==1;
  if q_ok{
   let row=&q.lines[0];c.commercial_quantity=Some(row.billable_quantity);c.unit=Some(row.unit.clone());
  }else{c.reasons.push("缺少有效单项计量/CBS/材料依据".into());}
  let date_ok=m.price_date.len()==10&&chrono::NaiveDate::parse_from_str(&m.price_date,"%Y-%m-%d").is_ok();
  if q_ok&&evidence(&m.price_basis)&&date_ok&&p.cost.composite_unit_rate()>Decimal::ZERO&&cost.pricing_issues.is_empty()&&cost.boq_lines.len()==1{
   let row=&cost.boq_lines[0];c.direct_cost=Some(row.line_total);c.unit_rate=Some(row.composite_unit_rate);c.source_currency=row.source_currency.map(|v|v.code().to_owned());c.source_rate=row.source_composite_rate;c.applied_fx=row.applied_cross_rate;c.pricing_complete=true;
  }else{c.reasons.push("价格依据、日期、非零费率或计价/汇率不完整；不排名".into());c.reasons.extend(cost.pricing_issues.iter().cloned());}
  if q_ok&&evidence(&m.carbon_basis)&&p.carbon.embodied_carbon_kgco2e_per_unit>Decimal::ZERO&&cost.carbon_issues.is_empty()&&cost.carbon_lines.len()==1{
   c.embodied_carbon_kgco2e=Some(cost.carbon_lines[0].carbon_kgco2e);c.carbon_factor=Some(cost.carbon_lines[0].factor_kgco2e_per_unit);c.carbon_quantity=Some(cost.carbon_lines[0].original_quantity_with_allowance);c.carbon_complete=true;
  }else{c.reasons.push("碳因子依据或非零碳估算不完整；不排名".into());c.reasons.extend(cost.carbon_issues.iter().cloned());}
  let cost_ok=request.budget_cap.is_none_or(|cap|c.direct_cost.is_some_and(|v|v<=cap));
  let carbon_ok=request.carbon_cap_kg.is_none_or(|cap|c.embodied_carbon_kgco2e.is_some_and(|v|v<=cap));
  if !cost_ok{c.reasons.push("超过或无法验证用户预算上限".into());}if !carbon_ok{c.reasons.push("超过或无法验证用户碳量上限".into());}
  c.feasible=c.structural_passed&&c.pricing_complete&&c.carbon_complete&&cost_ok&&carbon_ok;candidates.push(c);
 }}
 for i in 0..candidates.len(){
  if !candidates[i].feasible{continue;}let a=&candidates[i];let (ac,ag)=(a.direct_cost.unwrap(),a.embodied_carbon_kgco2e.unwrap());
  let dominated=candidates.iter().enumerate().any(|(j,b)|j!=i&&b.feasible&&b.direct_cost.unwrap()<=ac&&b.embodied_carbon_kgco2e.unwrap()<=ag&&(b.direct_cost.unwrap()<ac||b.embodied_carbon_kgco2e.unwrap()<ag));
  candidates[i].is_pareto_optimal=!dominated;
 }
 let cost_preferred=candidates.iter().filter(|c|c.is_pareto_optimal).min_by_key(|c|(c.direct_cost,c.embodied_carbon_kgco2e,c.option_id.clone())).map(|c|c.option_id.clone());
 let carbon_preferred=candidates.iter().filter(|c|c.is_pareto_optimal).min_by_key(|c|(c.embodied_carbon_kgco2e,c.direct_cost,c.option_id.clone())).map(|c|c.option_id.clone());
 Ok(ParetoOptimizationReport{target_entity_id:entity.id,target_entity_name:entity.name.clone(),currency:cfg.display_currency.code().into(),request:request.clone(),pricing_basis:cfg.effective_pricing_basis(),candidates,cost_preferred,carbon_preferred,scope:"User-declared evidence, EB solid homogeneous steel rectangular single-span analytical screening only; not FEA, verified EPD, design/contract approval or project cost. No model mutation.".into()})
}
