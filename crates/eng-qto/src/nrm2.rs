//! Bounded NRM2 2021 second edition, 2022 reissue: work section 11, items 2/5.
//! Original implementation of factual measurements; not a copied schedule or full BQ.
use super::*;
use eng_props::PropertyProfile;
use sha2::{Digest,Sha256};
use std::collections::{BTreeMap,BTreeSet};
pub const KEY:&str="engos.nrm2.ws11.v1";
pub const INTENT_KEY:&str="engos.nrm2.design_intent_v1";
pub const SOURCE:&str="https://www.rics.org/content/dam/ricsglobal/documents/standards/NRM2_Oct2022.pdf";
pub const VERSION:&str="NRM2 second edition (2021), October 2022 reissue";
#[derive(Debug,Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Serialize,Deserialize)]
pub enum Kind{Slab,Wall,Beam,Column}
impl Kind{
 pub fn category(self)->EntityCategory{match self{Self::Slab=>EntityCategory::BimSlab,Self::Wall=>EntityCategory::BimWall,Self::Beam=>EntityCategory::BimBeam,Self::Column=>EntityCategory::BimColumn}}
 pub fn item(self)->u8{match self{Self::Slab|Self::Beam=>2,Self::Wall|Self::Column=>5}}
 pub fn label(self)->&'static str{match self{Self::Slab=>"平板",Self::Wall=>"墙体",Self::Beam=>"水平梁",Self::Column=>"方柱"}}
 pub fn english(self)->&'static str{match self{Self::Slab=>"Flat slab",Self::Wall=>"Vertical wall",Self::Beam=>"Horizontal rectangular beam",Self::Column=>"Vertical square column"}}
 pub fn member(self)->bool{matches!(self,Self::Beam|Self::Column)}
 pub fn from_category(c:EntityCategory)->Option<Self>{[Self::Slab,Self::Wall,Self::Beam,Self::Column].into_iter().find(|k|k.category()==c)}
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Intent{pub kind:Kind,pub grade:String,pub location:String}
impl Intent{pub fn valid(&self)->bool{self.grade.chars().count()<=40&&self.location.chars().count()<=120}pub fn suggested_name(&self)->String{format!("WS11/{:02} · {} · {} · {}",self.kind.item(),self.kind.english(),self.grade,self.location).trim_end().to_owned()}}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum Location{Sub,Super,External}
impl Location{pub fn label(self)->&'static str{match self{Self::Sub=>"Substructure",Self::Super=>"Superstructure",Self::External=>"External works"}}pub fn zh(self)->&'static str{match self{Self::Sub=>"地下结构",Self::Super=>"上部结构",Self::External=>"室外工程"}}}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum Concrete{Plain,ReinforcedLe5}
impl Concrete{pub fn en(self)->&'static str{match self{Self::Plain=>"Plain concrete",Self::ReinforcedLe5=>"Reinforced concrete (≤5% reinforcement)"}}pub fn zh(self)->&'static str{match self{Self::Plain=>"素混凝土",Self::ReinforcedLe5=>"钢筋混凝土（配筋≤5%）"}}}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Inputs{pub kind:Kind,pub grade:String,pub location:String,pub location_class:Location,pub concrete:Concrete,pub spec:String,pub scope_confirmed:bool,pub rate_confirmed:bool}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Binding{pub revision:u32,pub inputs:Inputs,pub source_sha256:String,pub confirmation_sha256:String}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Void{pub id:String,pub physical_m3:Decimal,pub measured_m3:Decimal,pub boundary:bool,pub deduction_m3:Decimal}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Measure{pub entity_id:Uuid,pub name:String,pub pbs:String,pub cbs:String,pub profile_id:String,pub binding:Binding,pub section:u8,pub item:u8,pub level1:u8,pub level2:u8,pub description_en:String,pub description_zh:String,pub measured_dims_mm:[Decimal;3],pub physical_net_m3:Decimal,pub physical_mass_kg:Decimal,pub measured_gross_m3:Decimal,pub measured_net_m3:Decimal,pub voids:Vec<Void>}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Group{pub id:String,pub section:u8,pub item:u8,pub level1:u8,pub level2:u8,pub description_en:String,pub description_zh:String,pub profile_id:String,pub source_ids:Vec<Uuid>,pub exact_net_m3:Decimal,pub bill_quantity_m3:Decimal,pub physical_net_m3:Decimal}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Pending{pub entity_id:Uuid,pub name:String,pub reason:String}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Report{pub rows:Vec<Measure>,pub groups:Vec<Group>,pub pending:Vec<Pending>}
fn hash<T:Serialize>(v:&T)->String{format!("{:x}",Sha256::digest(serde_json::to_vec(v).expect("serializable NRM2 basis")))}
fn source(e:&EngineeringEntity,p:&PropertyProfile)->String{let keys=[INTENT_KEY,"engcraft.profile.v1","cad.volume_m3","cad.area_m2","cad.surface_m2","cad.source_sketch_id","cad.source_sketch_version","cad.source_sketch_stale","cad.feature_dependency_stale"];let mut props=keys.iter().map(|k|(*k,e.property_overrides.get(*k))).collect::<Vec<_>>();if let Some(v)=e.property_overrides.get(eng_bim::KERNEL_BREP_KEY){props.push((eng_bim::KERNEL_BREP_KEY,Some(v)));}hash(&(&e.id,e.category,&e.origin,&e.dims,&e.cylinder,&e.openings,&e.classification,&e.property_id,props,&p.id,&p.name,&p.category,&p.physical,&p.chemical,&p.cost))}
pub fn decode(e:&EngineeringEntity)->Result<Binding,String>{let v=e.property_overrides.get(KEY).ok_or("未确认NRM2工作项目映射")?;if v.len()>8192{return Err("NRM2映射档案超界".into());}serde_json::from_str(v).map_err(|_|"NRM2映射档案异常".into())}
fn nonempty(v:&str,max:usize)->bool{!v.trim().is_empty()&&v.chars().count()<=max&&!v.contains(['\n','\r','\0'])}
fn check(e:&EngineeringEntity,p:&PropertyProfile,i:&Inputs)->Result<(),String>{
 if !i.scope_confirmed||!nonempty(&i.grade,40)||!nonempty(&i.location,120)||!nonempty(&i.spec,500){return Err("须明确混凝土等级、部位、施工说明/图纸依据，并确认普通结构适用范围".into());}
 if e.category!=i.kind.category()||e.cylinder.is_some()||e.is_reference_geometry()||["cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|e.property_overrides.get(*k).is_some_and(|v|v=="true")){return Err("非适用普通混凝土构件或几何来源待核".into());}
 if let Some(raw)=e.property_overrides.get(INTENT_KEY){let intent:Intent=serde_json::from_str(raw).map_err(|_|"设计意向异常")?;if !intent.valid()||intent.kind!=i.kind||(!intent.grade.trim().is_empty()&&!intent.grade.eq_ignore_ascii_case(&i.grade))||(!intent.location.trim().is_empty()&&intent.location!=i.location){return Err("设计阶段NRM2意向与复核输入不一致".into());}}
 let c=e.classification.cbs().ok_or("缺少PBS/CBS分类")?;
 if c.unit!="m3"||p.cost.unit!="m3"||p.category!="Concrete"||p.validate().is_err()||!p.name.split(|c:char|!c.is_alphanumeric()&&c!='/'&&c!='-').any(|g|g.eq_ignore_ascii_case(&i.grade)){return Err("须为匹配明确等级的混凝土材料与m³清单单位".into());}
 if e.property_overrides.contains_key(manual::KEY)||e.property_overrides.contains_key(composite::KEY)||c.composite_recipe.is_some(){return Err("人工计量/复合清单须另行逐项复核，不自动覆盖".into());}
 if matches!(i.concrete,Concrete::Plain)&&(p.name.to_ascii_lowercase().contains("reinforced")||p.name.contains("钢筋混凝土")){return Err("混凝土类型与材料名称冲突".into());}
 if e.property_overrides.contains_key("engcraft.profile.v1"){layers::verify_rectangular_prism(e)?;}
 if i.kind.member(){
  let l=e.dims.length.as_nm();let w=e.dims.width.as_nm();let h=e.dims.height.as_nm();
  if l<=0||w<=0||h<=0||!e.openings.is_empty()||match i.kind{Kind::Beam=>l<=w||l<=h||h>w.checked_mul(3).ok_or("构件尺寸超界")?,Kind::Column=>l!=w||h<=l,_=>false}{return Err("梁柱仅支持无开洞、实心矩形水平梁或方形直柱".into());}
  // Without a verified profile, only the checked native prism is acceptable.
  if e.property_overrides.keys().any(|k|k.contains("box_girder")||k.contains("vertical_tank")){return Err("梁柱仅支持无开洞、实心矩形水平梁或方形直柱".into());}
 }Ok(())
}
/// New isolated frame members must not claim concrete already represented by another structural solid.
fn member_bounds(x:&EngineeringEntity)->Result<[(i128,i128);3],String>{
 let p=[x.origin.x.as_nm(),x.origin.y.as_nm(),x.origin.z.as_nm()];
 let d=[x.dims.length.as_nm(),x.dims.width.as_nm(),x.dims.height.as_nm()];
 if d.iter().any(|n|*n<=0){return Err("结构构件尺寸无效，先核几何".into());}
 Ok([(p[0],p[0].checked_add(d[0]).ok_or("结构构件坐标超界")?),(p[1],p[1].checked_add(d[1]).ok_or("结构构件坐标超界")?),(p[2],p[2].checked_add(d[2]).ok_or("结构构件坐标超界")?)])
}
fn structural(x:&EngineeringEntity)->bool{matches!(x.category,EntityCategory::BimBeam|EntityCategory::BimColumn|EntityCategory::BimWall|EntityCategory::BimSlab)}
pub fn member_clear(e:&EngineeringEntity,kind:Kind,entities:&[EngineeringEntity])->Result<(),String>{
 if !kind.member(){return Ok(());}
 let a=member_bounds(e)?;
 for x in entities.iter().filter(|x|x.id!=e.id&&structural(x)){
  let b=member_bounds(x)?;if a.iter().zip(b).all(|((lo,hi),(blo,bhi))|(*hi).min(bhi)>(*lo).max(blo)){return Err("梁柱与其他结构包络存在正体积交集，须先明确非重叠计量范围".into());}
 }Ok(())
}
/// Isolated formwork cannot assume a full face where another structural envelope shares the face.
/// End contact of horizontal beams and top/bottom contact of columns remain valid concrete boundaries.
pub fn member_form_clear(e:&EngineeringEntity,kind:Kind,entities:&[EngineeringEntity])->Result<(),String>{
 member_clear(e,kind,entities)?;if !kind.member(){return Ok(());}let a=member_bounds(e)?;
 for x in entities.iter().filter(|x|x.id!=e.id&&structural(x)){
  let b=member_bounds(x)?;
  for axis in 0..3{
   let positive_face=(0..3).filter(|i|*i!=axis).all(|i|a[i].1.min(b[i].1)>a[i].0.max(b[i].0));
   if !positive_face{continue;}
   let lower=a[axis].0==b[axis].1;let upper=a[axis].1==b[axis].0;
   let blocked=match kind{Kind::Beam=>(axis==1&&(lower||upper))||(axis==2&&(lower||(upper&&x.category==EntityCategory::BimSlab))),Kind::Column=>axis<2&&(lower||upper),_=>false};
   if blocked{return Err("所选独立梁柱模板面有结构接触，须按实际工作面另行复核".into());}
  }
 }Ok(())
}
pub fn bind(e:&EngineeringEntity,p:&PropertyProfile,mut i:Inputs)->Result<Binding,String>{
 if e.locked_by.is_some(){return Err("构件锁定，不能确认NRM2映射".into());}
 i.grade=i.grade.trim().into();i.location=i.location.trim().into();i.spec=i.spec.trim().into();check(e,p,&i)?;
 let revision=if e.property_overrides.contains_key(KEY){decode(e)?.revision.checked_add(1).ok_or("NRM2映射版本溢出")?}else{1};let src=source(e,p);let confirmation_sha256=hash(&(revision,&i,&src));let b=Binding{revision,inputs:i,source_sha256:src,confirmation_sha256};measure_bound(e,p,&b)?;Ok(b)
}
fn dim10(x:eng_core::FixedLength)->Decimal{(x.to_decimal_mm()/dec!(10)).round_dp_with_strategy(0,RoundingStrategy::MidpointAwayFromZero)*dec!(10)}
fn volume(d:[Decimal;3])->Result<Decimal,String>{d[0].checked_mul(d[1]).and_then(|v|v.checked_mul(d[2])).and_then(|v|v.checked_div(dec!(1000000000))).ok_or("NRM2尺寸乘积超界".into())}
pub fn measure_bound(e:&EngineeringEntity,p:&PropertyProfile,b:&Binding)->Result<Measure,String>{
 check(e,p,&b.inputs)?;if b.revision==0||b.source_sha256!=source(e,p)||b.confirmation_sha256!=hash(&(b.revision,&b.inputs,&b.source_sha256)){return Err("NRM2映射来源已变，须重新确认".into());}
 let mut x=e.clone();for k in ["qto.opening_rule","qto.opening_rule_source","qto.opening_threshold_m2"]{x.property_overrides.remove(k);}let t=measurement_trace(&x)?;let physical=t.physical_net_volume_m3.ok_or("物理净量未知")?;
 let dimensions=[e.dims.length,e.dims.width,e.dims.height].map(dim10);if dimensions.iter().any(|v|*v<=Decimal::ZERO){return Err("10mm计量精度后宿主尺寸不为正".into());}let gross=volume(dimensions)?;
 let (face_h,depth)=match b.inputs.kind{Kind::Slab=>(e.dims.width,e.dims.height),Kind::Wall=>(e.dims.height,e.dims.width),Kind::Beam=>(e.dims.width,e.dims.height),Kind::Column=>(e.dims.height,e.dims.width)};
 let mut voids=vec![];for (op,tr) in e.openings.iter().zip(&t.openings){let boundary=op.offset_x.as_nm()==0||op.sill_height.as_nm()==0||op.offset_x.as_nm()+op.width.as_nm()==e.dims.length.as_nm()||op.sill_height.as_nm()+op.height.as_nm()==face_h.as_nm();let measured=volume([dim10(op.width),dim10(op.height),dim10(depth)])?;let deduction=if boundary||measured>dec!(0.05){measured}else{Decimal::ZERO};voids.push(Void{id:op.id.clone(),physical_m3:tr.actual_volume_m3,measured_m3:measured,boundary,deduction_m3:deduction});}
 let net=gross-voids.iter().map(|v|v.deduction_m3).sum::<Decimal>();if net<=Decimal::ZERO{return Err("标准计量净量无效".into());}let thick=dim10(depth);let l1=if thick<=dec!(300){1}else{2};let i=&b.inputs;
 let (en,zh)=if i.kind.member(){
  let section=if i.kind==Kind::Beam{format!("{} × {} mm",dimensions[1],dimensions[2])}else{format!("{} × {} mm",dimensions[0],dimensions[1])};
  (format!("{} | {} | {} | {} | section {} | {} | Spec: {}",i.location_class.label(),i.location,i.concrete.en(),i.kind.english(),section,i.grade,i.spec),format!("{}｜{}｜{}｜{}｜截面{}｜{}｜施工依据 {}",i.location_class.zh(),i.location,i.concrete.zh(),i.kind.label(),section,i.grade,i.spec))
 }else{(format!("{} | {} | {} | {} | {} mm | {} | Spec: {}",i.location_class.label(),i.location,i.concrete.en(),i.kind.english(),thick,i.grade,i.spec),format!("{}｜{}｜{}｜{}｜厚{} mm｜{}｜施工依据 {}",i.location_class.zh(),i.location,i.concrete.zh(),i.kind.label(),thick,i.grade,i.spec))};
 Ok(Measure{entity_id:e.id,name:e.name.clone(),pbs:e.classification.pbs().unwrap().full_code(),cbs:e.classification.cbs().unwrap().cbs_code.clone(),profile_id:p.id.clone(),binding:b.clone(),section:11,item:i.kind.item(),level1:l1,level2:if matches!(i.kind,Kind::Slab|Kind::Beam){2}else{1},description_en:en,description_zh:zh,measured_dims_mm:dimensions,physical_net_m3:physical,physical_mass_kg:physical*p.physical.density_kg_m3,measured_gross_m3:gross,measured_net_m3:net,voids})
}
pub fn report(entities:&[EngineeringEntity],lib:&eng_props::PropertyLibrary)->Report{
 let mut rows=vec![];let mut pending=vec![];let mut seen=BTreeSet::new();let dup=entities.iter().filter_map(|e|if !seen.insert(e.id){Some(e.id)}else{None}).collect::<BTreeSet<_>>();
 for e in entities{let result=(||{if dup.contains(&e.id){return Err("构件UUID重复".into());}let p=e.property_id.as_deref().and_then(|id|lib.get(id)).ok_or("缺材料档案")?;let b=decode(e)?;member_clear(e,b.inputs.kind,entities)?;measure_bound(e,p,&b)})();match result{Ok(m)=>rows.push(m),Err(reason)=>pending.push(Pending{entity_id:e.id,name:e.name.clone(),reason})}}
 let mut g=BTreeMap::<String,Group>::new();for r in &rows{let key=hash(&(r.section,r.item,r.level1,r.level2,&r.description_en,&r.description_zh,&r.profile_id));let a=g.entry(key.clone()).or_insert_with(||Group{id:key,section:r.section,item:r.item,level1:r.level1,level2:r.level2,description_en:r.description_en.clone(),description_zh:r.description_zh.clone(),profile_id:r.profile_id.clone(),source_ids:vec![],exact_net_m3:Decimal::ZERO,bill_quantity_m3:Decimal::ZERO,physical_net_m3:Decimal::ZERO});a.source_ids.push(r.entity_id);a.exact_net_m3+=r.measured_net_m3;a.physical_net_m3+=r.physical_net_m3;}
 let groups=g.into_values().map(|mut g|{g.source_ids.sort();g.bill_quantity_m3=g.exact_net_m3.round_dp_with_strategy(0,RoundingStrategy::MidpointAwayFromZero).max(Decimal::ONE);g}).collect();Report{rows,groups,pending}
}
