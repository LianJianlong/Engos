//! Bounded structural steel fabrication measurement, not a complete WS15 schedule.
//! RICS NRM2 second edition, Oct 2022 reissue, §3.2 and WS15 items 1 and 3.
use super::*;
use eng_props::PropertyProfile;
use sha2::{Digest,Sha256};
use std::collections::{BTreeMap,BTreeSet};
pub const KEY:&str="engos.nrm2.ws15.fabrication.v1";
pub const INTENT_KEY:&str="engos.nrm2.ws15.design_intent.v1";
pub const SCOPE:&str="WS15 items 1/3: reviewed straight solid rectangular steel beam/column fabrication only; excludes erection, fittings, treatment, hollow and built-up sections. Not priced or full project BQ.";
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum Kind{Beam,Column}
impl Kind{
 pub fn category(self)->EntityCategory{match self{Self::Beam=>EntityCategory::BimBeam,Self::Column=>EntityCategory::BimColumn}}
 pub fn en(self)->&'static str{match self{Self::Beam=>"Beam",Self::Column=>"Column"}}
 pub fn zh(self)->&'static str{match self{Self::Beam=>"钢梁",Self::Column=>"钢柱"}}
}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum Scope{Framed,Isolated}
impl Scope{
 pub fn item(self)->u8{match self{Self::Framed=>1,Self::Isolated=>3}}
 pub fn en(self)->&'static str{match self{Self::Framed=>"Framed fabrication",Self::Isolated=>"Isolated fabrication"}}
 pub fn zh(self)->&'static str{match self{Self::Framed=>"框架加工",Self::Isolated=>"独立构件加工"}}
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Intent{pub kind:Kind,pub scope:Scope,pub grade:String,pub location:String}
impl Intent{
 pub fn valid(&self)->bool{self.grade.chars().count()<=40&&self.location.chars().count()<=120}
 pub fn suggested_name(&self)->String{format!("WS15/{:02} · {} · {} · {} · {}",self.scope.item(),self.scope.en(),self.kind.en(),self.grade,self.location).trim_end().into()}
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Inputs{pub intent:Intent,pub specification:String,pub nominal_kg_m:Decimal,pub nominal_source:String,pub scope_confirmed:bool}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Binding{pub revision:u32,pub inputs:Inputs,pub source_sha256:String,pub confirmation_sha256:String}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Row{pub entity_id:Uuid,pub name:String,pub pbs:String,pub cbs:String,pub profile_id:String,pub binding:Binding,pub item:u8,pub length_band:Option<u8>,pub mass_band:Option<u32>,pub description_en:String,pub description_zh:String,pub length_m:Decimal,pub physical_volume_m3:Decimal,pub physical_mass_kg:Decimal,pub exact_t:Decimal}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Group{pub id:String,pub item:u8,pub description_en:String,pub description_zh:String,pub members:Vec<Uuid>,pub exact_t:Decimal,pub bill_t:Decimal}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Report{pub rows:Vec<Row>,pub groups:Vec<Group>,pub pending:Vec<nrm2::Pending>,pub out_of_scope:Vec<Uuid>}
fn sha<T:Serialize>(v:&T)->String{format!("{:x}",Sha256::digest(serde_json::to_vec(v).expect("serializable steel evidence")))}
fn source(e:&EngineeringEntity,p:&PropertyProfile)->String{
 let props=e.property_overrides.iter().filter(|(k,_)|k.as_str()!=KEY).collect::<Vec<_>>();
 sha(&(&e.id,&e.category,&e.origin,&e.dims,&e.cylinder,&e.openings,&e.classification,&e.property_id,props,&p.id,&p.name,&p.category,&p.physical,&p.chemical))
}
pub fn active(e:&EngineeringEntity)->bool{e.property_overrides.contains_key(KEY)||e.property_overrides.contains_key(INTENT_KEY)||e.classification.cbs().is_some_and(|c|c.nrm_work_section=="LOCAL-WS15-FABRICATION-REVIEW")}
pub fn decode(e:&EngineeringEntity)->Result<Binding,String>{let v=e.property_overrides.get(KEY).ok_or("WS15 mapping not confirmed")?;if v.len()>8192{return Err("WS15 mapping oversized".into());}serde_json::from_str(v).map_err(|_|"WS15 mapping invalid".into())}
fn field(v:&str,max:usize)->bool{!v.trim().is_empty()&&v.chars().count()<=max&&!v.contains(['\n','\r','\0'])}
fn check(e:&EngineeringEntity,p:&PropertyProfile,i:&Inputs)->Result<([Decimal;3],Decimal,Decimal),String>{
 let k=i.intent.kind;
 if !i.scope_confirmed||!field(&i.intent.grade,40)||!field(&i.intent.location,120)||!field(&i.specification,500)||!field(&i.nominal_source,500)||i.nominal_kg_m<=Decimal::ZERO||i.nominal_kg_m>dec!(10000){return Err("Specify grade, location, fabrication scope, drawing and nominal kg/m evidence".into());}
 if e.category!=k.category()||e.cylinder.is_some()||e.is_reference_geometry()||!e.openings.is_empty()||[nrm2::KEY,nrm2::INTENT_KEY,manual::KEY,composite::KEY,eng_bim::BOX_GIRDER_KEY,eng_bim::VERTICAL_TANK_KEY].iter().any(|k|e.property_overrides.contains_key(*k))||["cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|e.property_overrides.get(*k).is_some_and(|v|v=="true")){return Err("Unsupported, stale or conflicting solid/mapping".into());}
 if let Some(raw)=e.property_overrides.get(INTENT_KEY){let intent:Intent=serde_json::from_str(raw).map_err(|_|"WS15 design intent invalid")?;if !intent.valid()||intent.kind!=k||intent.scope!=i.intent.scope||(!intent.grade.trim().is_empty()&&!intent.grade.eq_ignore_ascii_case(&i.intent.grade))||(!intent.location.trim().is_empty()&&intent.location!=i.intent.location){return Err("WS15 design intent differs from review".into());}}
 let c=e.classification.cbs().ok_or("Missing PBS/CBS")?;
 if c.composite_recipe.is_some()||c.nrm_work_section!="LOCAL-WS15-FABRICATION-REVIEW"||c.cbs_code!=format!("CBS-LOCAL.WS15-{}",k.en().to_ascii_uppercase())||c.unit!="kg"||p.cost.unit!="kg"||p.category!="StructuralSteel"||p.validate().is_err()||!p.name.split(|c:char|!c.is_alphanumeric()&&c!='-').any(|v|v.eq_ignore_ascii_case(&i.intent.grade)){return Err("Review material grade, steel properties and classification".into());}
 // Only actual native/verified solid rectangular prisms; no envelope-based classification.
 if e.property_overrides.contains_key(eng_bim::KERNEL_BREP_KEY){let b=eng_bim::KernelBrepEvidence::from_entity(e).map_err(|_|"Invalid BRep")?;let _=b;return Err("BRep WS15 section verification not yet supported".into());}
 if e.property_overrides.contains_key("engcraft.profile.v1"){layers::verify_rectangular_prism(e)?;}
 else if e.property_overrides.keys().any(|k|k.starts_with("cad.volume")||k.starts_with("cad.area")||k.starts_with("cad.surface")){return Err("Profile evidence missing".into());}
 let d=[e.dims.length,e.dims.width,e.dims.height].map(|x|x.to_decimal_mm());
 if d.iter().any(|x|*x<=Decimal::ZERO||*x>dec!(1000000)){return Err("Invalid section dimensions".into());}
 let (l,a,b)=match k{Kind::Beam=>(d[0],d[1],d[2]),Kind::Column=>(d[2],d[0],d[1])};
 if l<=a||l<=b{return Err("Only straight X beam or Z column supported".into());}
 let kgm=a*b*p.physical.density_kg_m3/dec!(1000000);
 if kgm.round_dp_with_strategy(2,RoundingStrategy::MidpointAwayFromZero)!=i.nominal_kg_m.round_dp_with_strategy(2,RoundingStrategy::MidpointAwayFromZero){return Err("Nominal mass per metre disagrees with solid section and material density".into());}
 let measured=[l,a,b].map(|v|(v/dec!(10)).round_dp_with_strategy(0,RoundingStrategy::MidpointAwayFromZero)*dec!(10));
 if measured.iter().any(|v|*v<=Decimal::ZERO){return Err("Measured dimensions not positive at 10 mm precision".into());}
 let volume=l*a*b/dec!(1000000000);
 Ok((measured,volume,volume*p.physical.density_kg_m3))
}
pub fn bind(e:&EngineeringEntity,p:&PropertyProfile,mut i:Inputs)->Result<Binding,String>{
 if e.locked_by.is_some(){return Err("Locked member".into());}
 i.intent.grade=i.intent.grade.trim().into();i.intent.location=i.intent.location.trim().into();i.specification=i.specification.trim().into();i.nominal_source=i.nominal_source.trim().into();
 check(e,p,&i)?;
 let revision=if e.property_overrides.contains_key(KEY){decode(e)?.revision.checked_add(1).ok_or("Revision overflow")?}else{1};
 let source_sha256=source(e,p);let confirmation_sha256=sha(&(revision,&i,&source_sha256));Ok(Binding{revision,inputs:i,source_sha256,confirmation_sha256})
}
pub fn measure(e:&EngineeringEntity,p:&PropertyProfile,b:&Binding)->Result<Row,String>{
 let(d,volume,mass)=check(e,p,&b.inputs)?;
 if b.revision==0||b.source_sha256!=source(e,p)||b.confirmation_sha256!=sha(&(b.revision,&b.inputs,&b.source_sha256)){return Err("WS15 source changed; re-confirm".into());}
 let i=&b.inputs;let l=d[0]/dec!(1000);let kgm=i.nominal_kg_m;
 let length_band=if i.intent.scope==Scope::Framed{Some(if l<=dec!(1){1}else if l<=dec!(9){2}else{3})}else{None};
 let mass_band=if i.intent.scope==Scope::Framed{Some(if kgm<=dec!(25){25}else if kgm<=dec!(50){50}else{((kgm/dec!(50)).ceil()*dec!(50)).to_u32().ok_or("Mass band overflow")?})}else{None};
 let (band_en,band_zh)=if let Some((a,b))=length_band.zip(mass_band){let l=match a{1=>"L≤1 m",2=>"1<L≤9 m",_=>"L>9 m"};let m=match b{25=>"≤25 kg/m".into(),50=>"25<kg/m≤50".into(),_=>format!("{}<kg/m≤{b}",b-50)};(format!(" | {l}, {m}"),format!("｜{l}，{m}"))}else{(format!(" | L {l} m"),format!("｜长度 {l} m"))};
 let en=format!("{} | {} | {} | {} | solid rectangular {} × {} mm | {} kg/m{} | {}",i.intent.scope.en(),i.intent.kind.en(),i.intent.grade,i.intent.location,d[1],d[2],kgm.normalize(),band_en,i.specification);
 let zh=format!("{}｜{}｜{}｜{}｜实心矩形 {} × {} mm｜{} kg/m{}｜{}",i.intent.scope.zh(),i.intent.kind.zh(),i.intent.grade,i.intent.location,d[1],d[2],kgm.normalize(),band_zh,i.specification);
 Ok(Row{entity_id:e.id,name:e.name.clone(),pbs:e.classification.pbs().unwrap().full_code(),cbs:e.classification.cbs().unwrap().cbs_code.clone(),profile_id:p.id.clone(),binding:b.clone(),item:i.intent.scope.item(),length_band,mass_band,description_en:en,description_zh:zh,length_m:l,physical_volume_m3:volume,physical_mass_kg:mass,exact_t:l*kgm/dec!(1000)})
}
pub fn clear(e:&EngineeringEntity,scope:Scope,entities:&[EngineeringEntity])->Result<(),String>{
 let k=if e.category==EntityCategory::BimBeam{nrm2::Kind::Beam}else{nrm2::Kind::Column};
 nrm2::member_clear(e,k,entities)?;
 if scope==Scope::Isolated{
  let a=e.bbox();for x in entities.iter().filter(|x|x.id!=e.id&&matches!(x.category,EntityCategory::BimBeam|EntityCategory::BimColumn|EntityCategory::BimWall|EntityCategory::BimSlab)){let b=x.bbox();if a.min.x<=b.max.x&&a.max.x>=b.min.x&&a.min.y<=b.max.y&&a.max.y>=b.min.y&&a.min.z<=b.max.z&&a.max.z>=b.min.z{return Err("Isolated member contacts another structural member; review connections".into());}}
 }Ok(())
}
pub fn report(entities:&[EngineeringEntity],lib:&eng_props::PropertyLibrary)->Report{
 let mut rows=vec![];let mut pending=vec![];let mut out_of_scope=vec![];let mut seen=BTreeSet::new();let dup=entities.iter().filter_map(|e|if !seen.insert(e.id){Some(e.id)}else{None}).collect::<BTreeSet<_>>();
 for e in entities{let p=e.property_id.as_deref().and_then(|id|lib.get(id));if !active(e)&&!p.is_some_and(|p|p.category=="StructuralSteel"){out_of_scope.push(e.id);continue;}
 let r=(||{if dup.contains(&e.id){return Err("Duplicate UUID".into());}let p=p.ok_or("Missing material")?;let b=decode(e)?;clear(e,b.inputs.intent.scope,entities)?;measure(e,p,&b)})();match r{Ok(v)=>rows.push(v),Err(reason)=>pending.push(nrm2::Pending{entity_id:e.id,name:e.name.clone(),reason})}}
 let mut groups=BTreeMap::<String,Group>::new();for r in &rows{let id=sha(&(r.item,&r.description_en,&r.description_zh,&r.profile_id));let g=groups.entry(id.clone()).or_insert_with(||Group{id,item:r.item,description_en:r.description_en.clone(),description_zh:r.description_zh.clone(),members:vec![],exact_t:Decimal::ZERO,bill_t:Decimal::ZERO});g.members.push(r.entity_id);g.exact_t+=r.exact_t;}
 let groups=groups.into_values().map(|mut g|{g.members.sort();g.bill_t=g.exact_t.round_dp_with_strategy(2,RoundingStrategy::MidpointAwayFromZero);g}).collect();
 Report{rows,groups,pending,out_of_scope}
}
