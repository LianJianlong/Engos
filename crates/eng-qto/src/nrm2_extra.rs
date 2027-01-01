//! R17H: independent, evidenced WS11 reinforcement and formwork work items.
//! RICS NRM2 2022 reissue, §3.2 and PDF pp.191–194. Local IDs, not copied schedules.
use super::*;
use eng_props::{PropertyLibrary,PropertyProfile};
use sha2::{Digest,Sha256};
use std::collections::{BTreeMap,BTreeSet};
use super::nrm2::{self,Measure,Kind,Concrete};
pub const KEY:&str="engos.nrm2.ws11.extra.v1";
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum Steel{Mild,High}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum Form{Straight,Bent,Curved,Link}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum Face{NotRequired,WallFront,WallBack,WallBoth,SlabSoffit,IsolatedBeam,IsolatedColumn}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Bar{pub mark:String,pub steel:Steel,pub grade:String,pub diameter_mm:u32,pub form:Form,pub count:u32,pub cut_length_mm:Decimal,pub kg_per_m:Decimal,pub deformed:bool,pub restriction:String}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Input{pub bbs_ref:String,pub mass_ref:String,pub bars:Vec<Bar>,#[serde(default,skip_serializing_if="Option::is_none")]pub import:Option<BbsImport>,pub face:Face,pub form_ref:String,pub propping_mm:Option<Decimal>,pub formed_opening_ids:Vec<String>,pub confirmed:bool}
pub const BBS_TSV_HEADER:&str="entity_uuid\tbbs_ref\tmass_ref\tmark\tsteel_M_H\tgrade\tdiameter_mm\tform_S_B_C_L\tcount\tcut_length_mm\tkg_per_m\tdeformed_Y_N\trestriction";
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct BbsImport{pub filename:String,pub sha256:String,pub source_utf8:String}
pub fn parse_bbs_import(filename:String,raw:String,id:Uuid)->Result<(BbsImport,String,String,Vec<Bar>),String>{
 if raw.len()>24576||!filename.to_ascii_lowercase().ends_with(".tsv")||filename.len()>180||filename.contains(['/', '\\','\0','\n','\r']){return Err("BBS TSV ≤24 KiB and plain filename required / BBS文件格式或大小无效".into());}
 let mut lines=raw.trim_start_matches('\u{feff}').lines();
 if lines.next()!=Some(BBS_TSV_HEADER){return Err("Exact BBS TSV header required / BBS表头不匹配".into());}
 let mut bbs=String::new();let mut mass=String::new();let mut bars=vec![];let mut marks=BTreeSet::new();
 for (index,line) in lines.enumerate(){
  let col=line.split('\t').collect::<Vec<_>>();let err=||format!("BBS TSV row {} invalid / BBS行无效",index+2);
  if col.len()!=13||bars.len()>=128||col.iter().any(|v|v.contains(['|','\0'])||v.trim_start().starts_with(['=','+','-','@']))||Uuid::parse_str(col[0]).ok()!=Some(id){return Err(err());}
  if !ok(col[1],500)||!ok(col[2],500)||!ok(col[3],64)||!ok(col[5],40)||!marks.insert(col[3].trim().to_ascii_uppercase()){return Err(err());}
  if bars.is_empty(){bbs=col[1].trim().into();mass=col[2].trim().into();}else if bbs!=col[1].trim()||mass!=col[2].trim(){return Err(err());}
  let bar=Bar{mark:col[3].trim().into(),steel:match col[4]{"M"=>Steel::Mild,"H"=>Steel::High,_=>return Err(err())},grade:col[5].trim().into(),diameter_mm:col[6].parse().map_err(|_|err())?,form:match col[7]{"S"=>Form::Straight,"B"=>Form::Bent,"C"=>Form::Curved,"L"=>Form::Link,_=>return Err(err())},count:col[8].parse().map_err(|_|err())?,cut_length_mm:col[9].parse().map_err(|_|err())?,kg_per_m:col[10].parse().map_err(|_|err())?,deformed:match col[11]{"Y"=>true,"N"=>false,_=>return Err(err())},restriction:col[12].trim().into()};
  if !(4..=80).contains(&bar.diameter_mm)||bar.count==0||bar.count>1_000_000||bar.cut_length_mm<=Decimal::ZERO||bar.cut_length_mm>dec!(30000)||bar.kg_per_m<=Decimal::ZERO||bar.kg_per_m>dec!(100)||bar.restriction.chars().count()>120{return Err(err());}
  bars.push(bar);
 }
 if bars.is_empty(){return Err("BBS TSV has no bar rows / 无钢筋行".into());}
 let sha256=format!("{:x}",Sha256::digest(raw.as_bytes()));Ok((BbsImport{filename,sha256,source_utf8:raw},bbs,mass,bars))
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Binding{pub revision:u32,pub concrete_sha:String,pub input:Input,pub sha:String}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Row{pub source_id:Uuid,pub source_name:String,pub binding_sha:String,pub item:u8,pub level1:u8,pub level2:Option<u8>,pub unit:String,pub en:String,pub zh:String,pub exact:Decimal,pub physical:Decimal,pub basis:serde_json::Value}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Group{pub id:String,pub item:u8,pub level1:u8,pub level2:Option<u8>,pub unit:String,pub en:String,pub zh:String,pub exact:Decimal,pub quantity:Decimal,pub physical:Decimal,pub source_ids:Vec<Uuid>}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Report{pub rows:Vec<Row>,pub groups:Vec<Group>,pub pending:Vec<nrm2::Pending>,pub bindings:Vec<(Uuid,Binding)>,pub scope:&'static str}
fn sha<T:Serialize>(v:&T)->String{format!("{:x}",Sha256::digest(serde_json::to_vec(v).expect("serializable NRM2 extra basis")))}
fn ok(s:&str,n:usize)->bool{!s.trim().is_empty()&&s.chars().count()<=n&&!s.contains(['\n','\r','\0'])}
fn dim10(v:Decimal)->Decimal{(v/dec!(10)).round_dp_with_strategy(0,RoundingStrategy::MidpointAwayFromZero)*dec!(10)}
fn current(e:&EngineeringEntity,p:&PropertyProfile)->Result<Measure,String>{let b=nrm2::decode(e)?;nrm2::measure_bound(e,p,&b)}
pub fn decode(e:&EngineeringEntity)->Result<Binding,String>{let raw=e.property_overrides.get(KEY).ok_or("钢筋模板独立工项尚未复核 / Reinforcement/formwork not reviewed")?;if raw.len()>65536{return Err("工项证据档案超界".into())}serde_json::from_str(raw).map_err(|_|"工项证据档案异常".into())}
pub fn bind(e:&EngineeringEntity,p:&PropertyProfile,input:Input)->Result<Binding,String>{
 if e.locked_by.is_some(){return Err("构件锁定 / Component locked".into())}
 let m=current(e,p)?;let revision=if e.property_overrides.contains_key(KEY){decode(e)?.revision.checked_add(1).ok_or("工项修订超界")?}else{1};
 let concrete_sha=m.binding.confirmation_sha256;
 let b=Binding{revision,sha:sha(&(revision,&concrete_sha,&input)),concrete_sha,input};
 measure_bound(e,p,&b)?;if serde_json::to_string(&b).map_err(|_|"证据存储失败")?.len()>65536{return Err("工项证据档案超界".into())}Ok(b)
}
pub fn measure_bound(e:&EngineeringEntity,p:&PropertyProfile,b:&Binding)->Result<Vec<Row>,String>{
 let m=current(e,p)?;let i=&b.input;
 if b.revision==0||b.concrete_sha!=m.binding.confirmation_sha256||b.sha!=sha(&(b.revision,&b.concrete_sha,i)){return Err("源混凝土映射或工项证据已变，须重审 / Stale concrete or work-item evidence".into());}
 if let Some(import)=&i.import{let (actual,bbs,mass,bars)=parse_bbs_import(import.filename.clone(),import.source_utf8.clone(),e.id)?;if &actual!=import||bbs!=i.bbs_ref||mass!=i.mass_ref||bars!=i.bars{return Err("Imported BBS evidence differs from input; re-import or detach explicitly / 导入BBS已改变，须重导或明确改为人工".into());}}
 if !i.confirmed||!ok(&i.bbs_ref,500)||!ok(&i.form_ref,500)||i.bars.len()>128{return Err("须确认BBS/不适用依据、模板工作面施工依据；限128钢筋号 / Confirm referenced work evidence".into());}
 if matches!(m.binding.inputs.concrete,Concrete::Plain)!=i.bars.is_empty(){return Err("钢筋清单与已确认素/钢筋混凝土类型冲突 / BBS conflicts with reviewed concrete type".into());}
 if !i.bars.is_empty()&&!ok(&i.mass_ref,500){return Err("缺名义线质量来源 / Nominal bar mass source required".into());}
 let mut out=vec![];let mut marks=BTreeSet::new();
 let prefix_en=format!("{} | {}",m.binding.inputs.location_class.label(),m.binding.inputs.location);
 let prefix_zh=format!("{}｜{}",m.binding.inputs.location_class.zh(),m.binding.inputs.location);
 let row=|item,level1,level2,unit:&str,en:String,zh:String,exact,physical,basis| Row{source_id:e.id,source_name:e.name.clone(),binding_sha:b.sha.clone(),item,level1,level2,unit:unit.into(),en:format!("{prefix_en} | {en}"),zh:format!("{prefix_zh}｜{zh}"),exact,physical,basis};
 for bar in &i.bars{
   if !ok(&bar.mark,64)||!marks.insert(bar.mark.trim().to_ascii_uppercase())||!ok(&bar.grade,40)||bar.diameter_mm<4||bar.diameter_mm>80||bar.count==0||bar.count>1_000_000||bar.cut_length_mm<=Decimal::ZERO||bar.cut_length_mm>dec!(30000)||bar.kg_per_m<=Decimal::ZERO||bar.kg_per_m>dec!(100)||bar.restriction.chars().count()>120||bar.restriction.contains(['\r','\n','\0']){return Err("钢筋号重复/缺字段/数值超界 / Duplicate or invalid BBS row".into());}
   let length=dim10(bar.cut_length_mm);if length<=Decimal::ZERO{return Err("计量钢筋长度无效".into())}
   let physical=Decimal::from(bar.count)*bar.cut_length_mm/dec!(1000)*bar.kg_per_m/dec!(1000);
   let exact=Decimal::from(bar.count)*length/dec!(1000)*bar.kg_per_m/dec!(1000);
   let (item,steel_en,steel_zh)=match bar.steel{Steel::Mild=>(33,"Mild steel","低碳钢筋"),Steel::High=>(34,"High-yield steel","高强钢筋")};
   let (l2,form_en,form_zh)=match bar.form{Form::Straight=>(1,"Straight","直筋"),Form::Bent=>(2,"Bent","弯筋"),Form::Curved=>(3,"Curved","曲筋"),Form::Link=>(4,"Link","箍筋")};
   let long=if length>dec!(12000){format!(" | L={} mm",length)}else{String::new()};
   let deformed=if bar.deformed{" | deformed"}else{""};let zh_deformed=if bar.deformed{"｜带肋"}else{""};
   let restriction=if bar.restriction.trim().is_empty(){String::new()}else{format!(" | {}",bar.restriction.trim())};
   let en=format!("{steel_en} {} Ø{} mm | {form_en}{long}{deformed}{restriction} | {} kg/m",bar.grade,bar.diameter_mm,bar.kg_per_m);
   let zh=format!("{steel_zh} {} Ø{} mm｜{form_zh}{long}{zh_deformed}{restriction}｜{} kg/m",bar.grade,bar.diameter_mm,bar.kg_per_m);
   out.push(row(item,1,Some(l2),"t",en,zh,exact,physical,serde_json::json!({"bar":bar,"measured_length_mm":length,"bbs_ref":i.bbs_ref,"mass_ref":i.mass_ref,"basis":"Reviewed nominal bar mass; accessories and rate inclusions not separately inferred"})));
 }
 let [l,w,h]=m.measured_dims_mm;
 if matches!(i.face,Face::IsolatedBeam|Face::IsolatedColumn){
   if i.propping_mm.is_some()||!i.formed_opening_ids.is_empty()||!e.openings.is_empty(){return Err("独立梁柱模板不接受其他工作面或洞口输入".into());}
   let [pl,pw,ph]=[e.dims.length,e.dims.width,e.dims.height].map(|v|v.to_decimal_mm());
   let (item,en,zh,exact,physical)=match (i.face,m.binding.inputs.kind){
    (Face::IsolatedBeam,Kind::Beam)=>(19,format!("Plain formwork | Isolated rectangular beam, two sides and soffit | {} × {} mm",w,h),format!("普通模板｜独立矩形梁两侧及底面｜{} × {} mm",w,h),l*(h*dec!(2)+w)/dec!(1000000),pl*(ph*dec!(2)+pw)/dec!(1000000)),
    (Face::IsolatedColumn,Kind::Column)=>(22,format!("Plain formwork | Isolated square column, four sides | {} × {} mm",l,w),format!("普通模板｜独立方柱四侧｜{} × {} mm",l,w),(l+w)*dec!(2)*h/dec!(1000000),(pl+pw)*dec!(2)*ph/dec!(1000000)),
    _=>return Err("独立梁柱模板工作面与已确认构件类型不一致".into()),
   };
   if exact<=Decimal::ZERO||physical<=Decimal::ZERO{return Err("模板工作面面积无效".into());}
   out.push(row(item,1,None,"m2",en,zh,exact,physical,serde_json::json!({"face":i.face,"face_count":if item==19{3}else{4},"column_count":if item==22{Some(1)}else{None},"form_ref":i.form_ref,"measured_dims_mm":[l,w,h],"scope":"Explicit isolated regular member faces; ends, top, attached/upstand and special/permanent formwork excluded"})));
   return Ok(out);
 }
 let (face_count,item,l1,l2,thickness,face_mm,physical_face,face_desc_en,face_desc_zh)=match i.face{
   Face::NotRequired=>{if i.propping_mm.is_some()||!i.formed_opening_ids.is_empty(){return Err("无模板范围与输入冲突".into())}return Ok(out)},
   Face::WallFront|Face::WallBack|Face::WallBoth if m.binding.inputs.kind==Kind::Wall=>{
       if i.propping_mm.is_some(){return Err("墙面模板不接受底模支撑高度".into())}
       let n=if i.face==Face::WallBoth{2}else{1};(n,23,1,None,w,l*h/dec!(1000000),e.dims.length.to_decimal_mm()*e.dims.height.to_decimal_mm()/dec!(1000000),if n==2{"Both vertical faces"}else{"Single vertical face"},if n==2{"双面竖墙模板"}else{"单面竖墙模板"})
   },
   Face::SlabSoffit if m.binding.inputs.kind==Kind::Slab=>{
       let height=i.propping_mm.ok_or("平板底模必须明确支撑高")?;if height<=Decimal::ZERO||height>dec!(4500)||!i.formed_opening_ids.is_empty(){return Err("首批底模仅支持0–4.5m支撑；不录入墙洞额外项".into())}
       let band=if h<=dec!(300){1}else if h<=dec!(450){2}else{3};
       (1,16,band,Some(if dim10(height)<=dec!(3000){1}else{2}),h,l*w/dec!(1000000),e.dims.length.to_decimal_mm()*e.dims.width.to_decimal_mm()/dec!(1000000),"Horizontal soffit","水平平板底模")
   },
   _=>return Err("模板工作面与已确认墙/板类型不一致 / Face incompatible with host".into()),
 };
 let mut physical_opening=Decimal::ZERO;let mut deduct=Decimal::ZERO;let mut trace=vec![];
 let ids=i.formed_opening_ids.iter().collect::<BTreeSet<_>>();
 if ids.len()!=i.formed_opening_ids.len(){return Err("重复墙洞额外项编号".into());}
 if item==23&&(ids.len()!=e.openings.len()||e.openings.iter().any(|o|!ids.contains(&o.id))){return Err("须逐项确认墙体实际成洞编号；不得推断额外项 / Confirm each formed wall opening ID".into());}
 for (o,void) in e.openings.iter().zip(&m.voids){
   let physical=o.width.to_decimal_mm()*o.height.to_decimal_mm()/dec!(1000000);
   let area=dim10(o.width.to_decimal_mm())*dim10(o.height.to_decimal_mm())/dec!(1000000);
   physical_opening+=physical;let d=if void.boundary||area>dec!(5){area}else{Decimal::ZERO};deduct+=d;
   trace.push(serde_json::json!({"id":o.id,"physical_m2":physical,"measured_m2":area,"boundary":void.boundary,"deduction_m2":d}));
   if item==23{
      let band=if area<=dec!(5){1}else if area<=dec!(10){2}else{3};let band_en=match band{1=>"≤5 m²",2=>">5 to 10 m²",_=>">10 m²"};
      out.push(row(24,1,Some(band),"nr",format!("Formed wall opening | wall {} mm | {band_en}",thickness),format!("墙成洞额外项｜墙厚{} mm｜{band_en}",thickness),Decimal::ONE,Decimal::ONE,serde_json::json!({"opening_id":o.id,"area_m2":area,"form_ref":i.form_ref,"count_basis":"One independently confirmed formed opening; no double counting per face"})));
   }
 }
 let n=Decimal::from(face_count);let exact=(face_mm-deduct)*n;let physical=(physical_face-physical_opening)*n;
 if exact<=Decimal::ZERO||physical<=Decimal::ZERO{return Err("模板工作面面积无效".into())}
 let prop=i.propping_mm.map(|v|format!(" | propping {} mm",dim10(v))).unwrap_or_default();
 let en=format!("Plain formwork | {face_desc_en} | concrete {thickness} mm{prop}");let zh=format!("普通模板｜{face_desc_zh}｜混凝土厚{thickness} mm{prop}");
 out.push(row(item,l1,l2,"m2",en,zh,exact,physical,serde_json::json!({"face":i.face,"face_count":face_count,"gross_m2_each":face_mm,"physical_net_m2":physical,"deductions":trace,"form_ref":i.form_ref,"propping_mm":i.propping_mm,"scope":"Selected wall faces or slab soffit only; edges/ends/kickers/special formwork excluded"})));
 Ok(out)
}
pub fn report(entities:&[EngineeringEntity],lib:&PropertyLibrary)->Report{
 let mut rows=vec![];let mut pending=vec![];let mut bindings=vec![];let mut seen=BTreeSet::new();
 let duplicate=entities.iter().filter_map(|e|if !seen.insert(e.id){Some(e.id)}else{None}).collect::<BTreeSet<_>>();
 for e in entities{
   if !e.property_overrides.contains_key(nrm2::KEY)&&!e.property_overrides.contains_key(nrm2::INTENT_KEY)&&!e.property_overrides.contains_key(KEY){continue;}
   let result=(||{if duplicate.contains(&e.id){return Err("构件UUID重复".into());}let p=e.property_id.as_deref().and_then(|id|lib.get(id)).ok_or("缺材料")?;let cb=nrm2::decode(e)?;nrm2::member_clear(e,cb.inputs.kind,entities)?;let b=decode(e)?;if matches!(b.input.face,Face::IsolatedBeam|Face::IsolatedColumn){nrm2::member_form_clear(e,cb.inputs.kind,entities)?;}let r=measure_bound(e,p,&b)?;Ok((b,r))})();
   match result{Ok((b,r))=>{bindings.push((e.id,b));rows.extend(r)},Err(reason)=>pending.push(nrm2::Pending{entity_id:e.id,name:e.name.clone(),reason})}
 }
 let mut grouped=BTreeMap::<String,Group>::new();
 for r in &rows{let key=sha(&(r.item,r.level1,r.level2,&r.unit,&r.en,&r.zh));let g=grouped.entry(key.clone()).or_insert_with(||Group{id:key,item:r.item,level1:r.level1,level2:r.level2,unit:r.unit.clone(),en:r.en.clone(),zh:r.zh.clone(),exact:Decimal::ZERO,quantity:Decimal::ZERO,physical:Decimal::ZERO,source_ids:vec![]});g.exact+=r.exact;g.physical+=r.physical;if !g.source_ids.contains(&r.source_id){g.source_ids.push(r.source_id);}}
 let groups=grouped.into_values().map(|mut g|{g.source_ids.sort();if g.item==22{g.en.push_str(&format!(" | nr {}",g.source_ids.len()));g.zh.push_str(&format!("｜柱数 {}",g.source_ids.len()));}let rounded=g.exact.round_dp_with_strategy(if g.unit=="t"{2}else{0},RoundingStrategy::MidpointAwayFromZero);g.quantity=if g.unit=="t"{rounded}else{rounded.max(Decimal::ONE)};g}).collect();
 let frame=rows.iter().any(|r|matches!(r.item,19|22));Report{rows,groups,pending,bindings,scope:if frame{"WS11 reviewed BBS 33/34, wall faces 23/openings 24, flat soffit 16, isolated rectangular beam sides/soffit 19 and isolated square column sides 22 (nr stated). Other formwork, accessories, mesh, prestress and other sections excluded. Not whole tender BQ."}else{"WS11 independently reviewed BBS bars 33/34, vertical wall faces 23 with confirmed openings 24, flat soffit 16. Excluded other formwork, accessories, mesh, prestress and other work sections. Not whole tender BQ; no added rates or carbon allowances."}}
}
