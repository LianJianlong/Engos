//! Explicit project composite takeoff. No implied reinforcement ratio,
//! formwork formula, insulation thickness, pricing or carbon factor.
use super::*;
use eng_props::{PropertyLibrary,PropertyProfile};
use sha2::{Digest,Sha256};
use std::collections::BTreeSet;

pub const KEY:&str="qto.composite_review_v1";
#[derive(Debug,Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Serialize,Deserialize)]
pub enum Kind{Reinforcement,Formwork,Insulation}
impl Kind{
 pub fn label(self)->&'static str{match self{Self::Reinforcement=>"钢筋",Self::Formwork=>"模板",Self::Insulation=>"保温"}}
 pub fn units(self)->&'static [&'static str]{match self{Self::Reinforcement=>&["kg"],Self::Formwork=>&["m2"],Self::Insulation=>&["m2","m"]}}
}
pub fn recipe_kinds(recipe:&str,category:EntityCategory)->Option<&'static [Kind]>{
 match(recipe,category){
  ("rc_column_composite",EntityCategory::BimColumn)|("rc_slab_composite",EntityCategory::BimSlab)=>Some(&[Kind::Reinforcement,Kind::Formwork]),
  ("mep_pipe_insulated",EntityCategory::MepPipe)=>Some(&[Kind::Insulation]),
  _=>None,
 }
}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum Charge{Separate,Included,NotApplicable}
impl Charge{pub fn label(self)->&'static str{match self{Self::Separate=>"单独计价",Self::Included=>"已含主项",Self::NotApplicable=>"不适用"}}}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct PriceBasis{pub profile_id:String,pub profile_sha256:String,pub evidence:String,pub date:String}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct CarbonBasis{pub factor_kgco2e_per_unit:Decimal,pub evidence:String}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Item{
 pub id:Uuid,pub kind:Kind,pub charge:Charge,pub cbs_code:String,pub section:String,pub description:String,pub unit:String,
 pub quantity:Option<Decimal>,pub waste_pct:Option<Decimal>,pub evidence:String,pub price:Option<PriceBasis>,pub carbon:Option<CarbonBasis>,
 pub included_carbon_evidence:Option<String>,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Rule{
 pub rule_version:u32,pub id:Uuid,pub host_id:Uuid,pub revision:u32,pub active:bool,pub recipe:String,pub host_basis_sha256:String,
 pub main_profile_id:String,pub main_price_sha256:String,pub main_carbon_sha256:String,pub main_excludes_separate:bool,pub boundary_evidence:String,pub carbon_excludes_separate:bool,pub carbon_boundary_evidence:String,pub reason:String,pub items:Vec<Item>,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Trace{
 pub record_id:Uuid,pub revision:u32,pub recipe:String,pub item_id:Uuid,pub kind:Kind,pub source:String,pub price:Option<PriceBasis>,pub carbon:Option<CarbonBasis>,pub carbon_reason:Option<String>,
 pub host_basis_sha256:String,pub main_profile_id:String,pub main_price_sha256:String,pub main_carbon_sha256:String,pub boundary_evidence:String,pub carbon_boundary_evidence:String,
}
fn sha<T:Serialize>(v:&T)->String{format!("{:x}",Sha256::digest(serde_json::to_vec(v).expect("serializable composite basis")))}
pub fn price_hash(p:&PropertyProfile)->String{sha(&(&p.id,&p.cost,p.source_description()))}
pub fn carbon_hash(p:&PropertyProfile)->String{sha(&(&p.id,&p.cost.unit,p.carbon.embodied_carbon_kgco2e_per_unit,p.source_description()))}
fn evidence(s:&str)->bool{!s.trim().is_empty()&&s.chars().count()<=500}
fn valid_date(s:&str)->bool{
 // Explicit ISO calendar date, no locale parsing or guessed quote date.
 let v=s.split('-').collect::<Vec<_>>();if v.len()!=3||v[0].len()!=4||v[1].len()!=2||v[2].len()!=2||!s.bytes().all(|c|c.is_ascii_digit()||c==b'-'){return false}
 let(Ok(y),Ok(m),Ok(d))=(v[0].parse::<u32>(),v[1].parse::<u32>(),v[2].parse::<u32>())else{return false};
 if y<1900||y>9999||m==0||m>12||d==0{return false}
 d<=match m{4|6|9|11=>30,2 if y%4==0&&(y%100!=0||y%400==0)=>29,2=>28,_=>31}
}
pub fn decode(raw:&str)->Result<Rule,String>{if raw.len()>64*1024{return Err("复合清单记录超过64KiB".into());}serde_json::from_str(raw).map_err(|_|"复合清单记录格式无效".into())}
fn positive(v:Decimal)->bool{v>Decimal::ZERO&&v<=dec!(1000000000)&&v.normalize().scale()<=6}
fn nonnegative_factor(v:Decimal)->bool{v>=Decimal::ZERO&&v<=dec!(1000000000)&&v.normalize().scale()<=6}
impl Rule{
 pub fn validate(&self,ent:&EngineeringEntity,main:&QtoLineItem)->Result<(),String>{self.validate_with_policy(ent,main,None)}
 pub fn validate_with_policy(&self,ent:&EngineeringEntity,main:&QtoLineItem,policy:Option<&precision::Policy>)->Result<(),String>{
  let cbs=ent.classification.cbs().ok_or("复合清单需要已分类主项")?;
  if self.rule_version!=1||self.id.is_nil()||self.host_id!=ent.id||self.revision==0||cbs.composite_recipe.as_deref()!=Some(&self.recipe){return Err("复合清单规则、身份或主项分类已变化".into());}
  if self.host_basis_sha256!=main.basis_sha256||main.entity_id!=ent.id||main.is_composite_subitem||!main.mass_known||main.quantity_status.starts_with("PROVISIONAL")||ent.property_overrides.get("cad.source_sketch_stale").is_some_and(|s|s=="true")||ent.property_overrides.get("cad.feature_dependency_stale").is_some_and(|s|s=="true")||ent.property_overrides.contains_key(manual::KEY){return Err("复合主项几何/分类/数量依据已变化；独立子项待重新复核".into());}
  let expected=recipe_kinds(&self.recipe,ent.category).ok_or("当前复合配方/类别尚不受支持")?;
  if self.main_profile_id!=main.property_id||self.main_price_sha256.len()!=64||self.main_carbon_sha256.len()!=64{return Err("主项价格或碳边界身份无效".into());}
  if !evidence(&self.reason)||!evidence(&self.boundary_evidence){return Err("复合清单必填变更原因和主项计费边界依据".into());}
  if self.carbon_excludes_separate&&!evidence(&self.carbon_boundary_evidence){return Err("主项碳边界需要独立依据".into());}
  if self.items.len()!=expected.len()||self.items.iter().map(|i|i.kind).collect::<BTreeSet<_>>()!=expected.iter().copied().collect(){return Err("必须逐项确认配方要求；不得遗漏或重复".into());}
  if self.items.iter().any(|i|i.charge==Charge::Separate)&&!self.main_excludes_separate{return Err("须确认主项单价不含独立子项，防止双计".into());}
  let mut ids=BTreeSet::new();let mut codes=BTreeSet::new();
  for i in &self.items{
   if i.id.is_nil()||!ids.insert(i.id)||!evidence(&i.evidence){return Err("独立子项身份重复或缺计量/包含依据".into());}
   if i.charge==Charge::Separate{
    if i.cbs_code.trim().is_empty()||i.cbs_code.len()>128||i.cbs_code.trim()==cbs.cbs_code||!codes.insert(i.cbs_code.trim())||!evidence(&i.section)||!evidence(&i.description){return Err("独立子项需唯一CBS、项目分项及描述，不得重复主项".into());}
    if !i.kind.units().contains(&i.unit.as_str())||!i.quantity.is_some_and(positive)||!i.waste_pct.is_some_and(|v|v>=Decimal::ZERO&&v<=dec!(100)&&v.normalize().scale()<=4){return Err("子项计量单位不符或数量/损耗无效；须明确给值".into());}
    if policy.is_none()&&(i.quantity.unwrap()*(Decimal::ONE+i.waste_pct.unwrap()/dec!(100))).round_dp_with_strategy(3,RoundingStrategy::MidpointAwayFromZero)<=Decimal::ZERO{return Err("子项计费量按三位小数舍入为零，拒绝".into());}
    if let Some(p)=&i.price{if p.profile_id.trim().is_empty()||p.profile_sha256.len()!=64||!p.profile_sha256.bytes().all(|b|b.is_ascii_hexdigit())||!evidence(&p.evidence)||!valid_date(&p.date){return Err("子项价格依据/报价日期无效".into());}}
    if let Some(c)=&i.carbon{if !nonnegative_factor(c.factor_kgco2e_per_unit)||!evidence(&c.evidence){return Err("子项独立碳因子或依据无效".into());}}
   }else if i.quantity.is_some()||i.waste_pct.is_some()||i.price.is_some()||i.carbon.is_some(){return Err("已含主项或不适用的子项不得另计数量、价格或碳因子".into());}
   if i.included_carbon_evidence.as_ref().is_some_and(|s|i.charge!=Charge::Included||!evidence(s)){return Err("已含主项碳依据无效".into());}
  }Ok(())
 }
 pub fn price_current(&self,props:&PropertyLibrary)->bool{self.items.iter().filter(|i|i.charge==Charge::Separate).all(|i|i.price.as_ref().and_then(|b|props.get(&b.profile_id).map(|p|(b,p))).is_some_and(|(b,p)|p.validate().is_ok()&&p.cost.unit==i.unit&&price_hash(p)==b.profile_sha256))}
}
/// Returns additional commercial lines; never increments physical model mass.
/// Carbon evidence gaps are independent from pricing/quantity issues.
pub fn evaluate(ent:&EngineeringEntity,main:&QtoLineItem,props:&PropertyLibrary)->Result<(Vec<QtoLineItem>,Vec<String>,Vec<String>),String>{evaluate_with_policy(ent,main,props,None)}
pub fn evaluate_with_policy(ent:&EngineeringEntity,main:&QtoLineItem,props:&PropertyLibrary,policy:Option<&precision::Policy>)->Result<(Vec<QtoLineItem>,Vec<String>,Vec<String>),String>{
 let raw=ent.property_overrides.get(KEY).ok_or("复合配方尚未逐项确认；仅主项计量，无默认钢筋/模板/保温量")?;
 let rule=decode(raw)?;if !rule.active{return Err("复合子项审定已停用；仅主项计量".into());}
 rule.validate_with_policy(ent,main,policy)?;
 let mut lines=Vec::new();let mut carbon_issues=Vec::new();let mut price_issues=Vec::new();
 let main_profile=props.get(&rule.main_profile_id);
 let price_matches=main_profile.is_some_and(|p|price_hash(p)==rule.main_price_sha256);
 let carbon_matches=main_profile.is_some_and(|p|carbon_hash(p)==rule.main_carbon_sha256);
 if !price_matches{price_issues.push(format!("{} [{}]: 主项价格边界已变化；独立子项待重新复核",ent.name,ent.id));}
 if !carbon_matches{carbon_issues.push(format!("{} [{}]: 主项碳边界已变化；独立碳待重新复核",ent.name,ent.id));}
 for i in &rule.items{
  if i.charge!=Charge::Separate{
   if i.charge==Charge::Included&&i.included_carbon_evidence.is_none(){carbon_issues.push(format!("{} [{}]: 主项碳包含依据未确认",ent.name,ent.id));}
   continue
  }
  let raw=i.quantity.unwrap();let waste=i.waste_pct.unwrap();let exact_allowance=raw*(Decimal::ONE+waste/dec!(100));let precision=policy.and_then(|p|precision::row(p,&i.unit,raw,exact_allowance));let bill=precision.as_ref().map_or_else(||precision::round(exact_allowance,3),|p|p.charge_quantity);
  if let Some(reason)=precision.as_ref().and_then(|p|p.price_reason.as_ref()){price_issues.push(format!("{} [{}]：{reason}",ent.name,ent.id));}
  let hash=sha(&(&rule.host_basis_sha256,i.id,i.kind,&i.unit,raw,waste,&i.evidence));
  let carbon=if rule.carbon_excludes_separate&&carbon_matches{i.carbon.clone()}else{None};
  let carbon_reason=if !carbon_matches{Some("主项碳边界已变化；独立碳待重新复核".into())}else if !rule.carbon_excludes_separate{Some("主项碳边界未核；独立子项碳不计入".into())}else if carbon.is_none(){Some("子项独立碳因子或依据缺失".into())}else{None};
  let trace=Trace{record_id:rule.id,revision:rule.revision,recipe:rule.recipe.clone(),item_id:i.id,kind:i.kind,source:i.evidence.clone(),price:i.price.clone(),carbon,carbon_reason,host_basis_sha256:rule.host_basis_sha256.clone(),main_profile_id:rule.main_profile_id.clone(),main_price_sha256:rule.main_price_sha256.clone(),main_carbon_sha256:rule.main_carbon_sha256.clone(),boundary_evidence:rule.boundary_evidence.clone(),carbon_boundary_evidence:rule.carbon_boundary_evidence.clone()};
  lines.push(QtoLineItem{line_id:format!("QTO-{}-SUB-{}",ent.id,i.id),entity_id:ent.id,entity_name:ent.name.clone(),pbs_code:main.pbs_code.clone(),cbs_code:i.cbs_code.clone(),nrm_section:i.section.clone(),description:i.description.clone(),property_id:i.price.as_ref().map(|p|p.profile_id.clone()).unwrap_or_default(),unit:i.unit.clone(),raw_quantity:if policy.is_some(){raw}else{precision::round(raw,3)},wastage_pct:waste,billable_quantity:bill,mass_kg:Decimal::ZERO,mass_known:false,quantity_status:"External evidenced composite commercial quantity; not model mass".into(),formula_audit:format!("External project quantity {} {} × (1+{}%) = {} {}; source {}; main excludes separate: {}; recipe {} v{}; physical model mass unchanged; composite carbon separate",raw,i.unit,waste,bill,i.unit,i.evidence,rule.boundary_evidence,rule.recipe,rule.revision),is_composite_subitem:true,subitem_rate_override:None,basis_sha256:hash,model_quantity:None,model_wastage_pct:None,model_billable_quantity:None,manual_review:None,composite_trace:Some(trace),precision:precision.clone()});
  if let Some(p)=precision{lines.last_mut().unwrap().formula_audit.push_str(&p.formula());}
 }Ok((lines,price_issues,carbon_issues))
}
