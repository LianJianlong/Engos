//! Read-only checked version comparison and optimistic exact pull candidate.
use super::*;
use serde::Serialize;
use std::collections::{BTreeMap,BTreeSet};

#[derive(Debug,Clone,PartialEq,Eq,Serialize)]
struct VersionMeta{author:String,revision:u32,note:String,stamp:String}
#[derive(Debug,Clone,PartialEq,Eq,Serialize)]
pub(super) struct Side{
 pub(super) version:i64, revision:u32, pub(super) sha:String, recorded_sha:bool, meta:Option<VersionMeta>,
}
#[derive(Debug,Clone,Serialize)]
struct Change{
 id:Uuid,kind:&'static str,old_name:Option<String>,new_name:Option<String>,
 old_volume:Option<Decimal>,new_volume:Option<Decimal>,old_group:Option<String>,new_group:Option<String>,
}
#[derive(Debug,Clone,Serialize)]
pub(super) struct Comparison{
 project:String, source:Side,pub(super) target:Side,
 local_fingerprint:Option<String>,added:usize,removed:usize,changed:usize,rows:Vec<Change>,other_fields:Vec<String>,
}
impl Comparison{
 pub(super) fn matches_pull(&self,current:&ProjectDocument,version:i64,bytes:&[u8])->bool{
  self.project==current.project_id&&self.target.version==version&&self.target.sha==eng_bundle::sha256_bytes(bytes)&&self.local_fingerprint.as_deref()==Some(&fingerprint(current))
 }
}
#[derive(Default)]
pub(super) struct VersionUi{
 source_shared:bool, source:i64,target:i64, report:Option<Comparison>,err:Option<String>,
}
fn fingerprint(doc:&ProjectDocument)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(doc).unwrap()).unwrap())}
pub(super) fn note_digest(key:&str,version:i64,author:&str,revision:u32,note:&str,stamp:&str,sha:&str)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&(key,version,author,revision,note,stamp,sha)).unwrap())}
pub(super) fn checked_version(db:&Connection,key:&str,version:i64)->Result<(ProjectDocument,Side)>{
 if version<=0{return Err("请选择有效共享版本".into());}
 let (bytes,recorded):(Vec<u8>,Option<String>)=db.query_row("SELECT data,sha256 FROM snapshots WHERE project=? AND version=?",params![key,version],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or("共享版本不存在")?;
 let doc=checked_bundle(&bytes,recorded.as_deref(),key)?;let sha=eng_bundle::sha256_bytes(&bytes);
 let meta=db.query_row("SELECT author,revision,note,stamp,sha256,note_sha256 FROM snapshot_notes WHERE project=? AND version=?",params![key,version],|r|Ok((VersionMeta{author:r.get(0)?,revision:r.get(1)?,note:r.get(2)?,stamp:r.get(3)?},r.get::<_,String>(4)?,r.get::<_,String>(5)?))).optional()?;
 let meta=match meta{Some((m,digest,meta_sha))=>{if digest!=sha||m.revision!=doc.revision||meta_sha!=note_digest(key,version,&m.author,m.revision,&m.note,&m.stamp,&digest){return Err("共享版本来源记录摘要异常".into());}Some(m)},None=>None};
 Ok((doc.clone(),Side{version,revision:doc.revision,sha,recorded_sha:recorded.is_some(),meta}))
}
fn local_side(doc:&ProjectDocument,base:i64)->Side{Side{version:base,revision:doc.revision,sha:fingerprint(doc),recorded_sha:false,meta:None}}
fn entity_map(doc:&ProjectDocument)->Result<BTreeMap<Uuid,&EngineeringEntity>>{
 let mut m=BTreeMap::new();for e in &doc.entities{if m.insert(e.id,e).is_some(){return Err("版本包含重复构件ID，无法对比".into());}}Ok(m)
}
fn volumes(doc:&ProjectDocument)->BTreeMap<Uuid,Option<Decimal>>{
 let q=eng_qto::run_qto_with_policy(&doc.entities,&doc.property_library,doc.costing_config.quantity_precision.as_ref());
 q.measurement_traces.into_iter().map(|t|(t.entity_id,t.physical_net_volume_m3)).collect()
}
fn compare(src:&ProjectDocument,source:Side,dst:&ProjectDocument,target:Side,local:bool)->Result<Comparison>{
 if src.project_id!=dst.project_id{return Err("项目编号不匹配".into());}
 let a=entity_map(src)?;let b=entity_map(dst)?;
 let va=volumes(src);let vb=volumes(dst);let ids=a.keys().chain(b.keys()).copied().collect::<BTreeSet<_>>();
 let mut rows=Vec::new();let(mut added,mut removed,mut changed)=(0,0,0);
 for id in ids{
  let old=a.get(&id).copied();let new=b.get(&id).copied();
  let kind=match(old,new){(None,Some(_))=>{added+=1;"added"},(Some(_),None)=>{removed+=1;"removed"},(Some(x),Some(y)) if x!=y=>{changed+=1;"changed"},_=>continue};
  rows.push(Change{id,kind,old_name:old.map(|e|e.name.clone()),new_name:new.map(|e|e.name.clone()),old_volume:va.get(&id).copied().flatten(),new_volume:vb.get(&id).copied().flatten(),old_group:old.map(|e|e.assembly_group.clone()),new_group:new.map(|e|e.assembly_group.clone())});
 }
 let av=serde_json::to_value(src)?;let bv=serde_json::to_value(dst)?;
 let aa=av.as_object().ok_or("工程数据异常")?;let bb=bv.as_object().ok_or("工程数据异常")?;
 let keys=aa.keys().chain(bb.keys()).collect::<BTreeSet<_>>();
 let other_fields=keys.into_iter().filter(|k|!matches!(k.as_str(),"entities"|"project_id"|"revision"|"updated_at"|"workflow")&&aa.get(*k)!=bb.get(*k)).cloned().collect();
 Ok(Comparison{project:src.project_id.clone(),source,target,local_fingerprint:local.then(||fingerprint(src)),added,removed,changed,rows,other_fields})
}
impl Sync{
 pub(super) fn prepare_pull(&self,current:&ProjectDocument)->Result<Comparison>{
  if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}
  let db=self.db.as_ref().ok_or("未连接")?;
  access::require(db,&current.project_id,&self.user,false)?;
  let version=latest(db,&current.project_id)?;
  if version<=0{return Err("目前没有共享版本".into());}
  let (doc,target)=checked_version(db,&current.project_id,version)?;
  compare(current,local_side(current,self.version(&current.project_id)),&doc,target,true)
 }
 fn compare_versions(&self,current:&ProjectDocument,source:Option<i64>,target:i64)->Result<Comparison>{
  if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}
  let db=self.db.as_ref().ok_or("未连接")?;
  access::require(db,&current.project_id,&self.user,false)?;
  let(dst,to)=checked_version(db,&current.project_id,target)?;
  if let Some(v)=source{let(src,from)=checked_version(db,&current.project_id,v)?;compare(&src,from,&dst,to,false)}
  else{compare(current,local_side(current,self.version(&current.project_id)),&dst,to,true)}
 }
 pub(super) fn version_review_ui(&mut self,ui:&mut Ui,current:&ProjectDocument,dir:&std::path::Path){
  if self.head<=0{ui.small(label(ui,"目前没有共享版本"));return;}
  if self.versions.target<=0{self.versions.target=self.head;}if self.versions.source<=0{self.versions.source=1;}
  ui.collapsing(label(ui,"共享版本对比"),|ui|{
   ui.checkbox(&mut self.versions.source_shared,label(ui,"以共享版本为对比起点"));
   if self.versions.source_shared{ui.horizontal(|ui|{ui.label(label(ui,"起点共享版本"));ui.add(egui::DragValue::new(&mut self.versions.source).range(1..=self.head));});}
   else{ui.small(label(ui,"以本地确认工程为起点，不包含未确认候选"));}
   ui.horizontal(|ui|{ui.label(label(ui,"目标共享版本"));ui.add(egui::DragValue::new(&mut self.versions.target).range(1..=self.head));});
   if crate::icons::action_button(ui,SwIcon::VoDiff,"比较版本",true,false).clicked(){
    let result=self.compare_versions(current,self.versions.source_shared.then_some(self.versions.source),self.versions.target);
    match result{Ok(p)=>{self.versions.report=Some(p);self.versions.err=None;},Err(e)=>{self.versions.report=None;self.versions.err=Some(e.to_string());}}
   }
   if let Some(p)=&self.versions.report{
    let valid=p.target.version==self.versions.target&&(self.versions.source_shared.then_some(self.versions.source)==p.local_fingerprint.is_none().then_some(p.source.version))&&p.local_fingerprint.as_ref().is_none_or(|sha|sha==&fingerprint(current));
    if !valid{ui.colored_label(SW_ERR,label(ui,"对比输入已变更，请重新比较"));}
    summary_ui(ui,p);
    if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出版本对比 JSON",valid,false).clicked(){let result=(||->Result<PathBuf>{
      let rechecked=self.compare_versions(current,self.versions.source_shared.then_some(self.versions.source),self.versions.target)?;if serde_json::to_vec(&rechecked)?!=serde_json::to_vec(p)?{return Err("对比输入已变更，请重新比较".into());}
      let bytes=serde_json::to_vec_pretty(p)?;let sha=eng_bundle::sha256_bytes(&bytes);std::fs::create_dir_all(dir)?;let path=dir.join(format!("version-comparison-{}.json",&sha[..16]));recovery::write_complete(&path,&bytes)?;Ok(path)
     })();self.message=match result{Ok(p)=>format!("备份已导出到 {}",p.display()),Err(e)=>e.to_string()};}
   }
   if let Some(e)=&self.versions.err{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));}
  });
 }
}
fn label(ui:&Ui,s:&str)->String{crate::localize::tr(ui.ctx(),s).into()}
fn vol(v:Option<Decimal>)->String{v.map(|n|format!("{} m³",n.round_dp(9))).unwrap_or_else(||"—".into())}
fn field(k:&str)->&str{match k{"params"=>"参数","cad_sketch"|"cad_sketch_archive"|"sketches"=>"草图","model_features"=>"特征历史","drawing"=>"工程图","property_library"=>"材料属性库","costing_config"=>"计价规则","assembly_instances"|"mates"=>"装配","activity_schedule"|"imported_motion"=>"施工场景","simulation_cases"=>"解析算例","fem_records"=>"实际FEM算例","audit_rules"|"audit_rule_events"|"audit_snapshots"|"audit_issue_events"=>"审计记录","qto_audit"=>"算量记录","cost_audit"=>"计价审计","material_audit"=>"材料审计","vo_baseline"|"vo_baseline_history"|"vo_records"|"ve_records"=>"变更及比选","project_name"=>"工程名称","world_origin"=>"坐标基准",_=>k}}
pub(super) fn summary_ui(ui:&mut Ui,p:&Comparison){
 ui.strong(format!("{} V{} / R{} → V{} / R{}",label(ui,if p.local_fingerprint.is_some(){"本地确认工程"}else{"共享版本"}),p.source.version,p.source.revision,p.target.version,p.target.revision));
 ui.small(format!("{}: {}…",label(ui,if p.local_fingerprint.is_some(){"源状态摘要"}else{"源档案摘要"}),&p.source.sha[..16]));
 ui.small(format!("{}: {}…",label(ui,"目标档案摘要"),&p.target.sha[..16]));
 ui.small(label(ui,if p.target.recorded_sha{"共享档案字节摘要已核验"}else{"旧档案无存储字节摘要；本次字节及ECP已核验"}));
 if let Some(m)=&p.target.meta{ui.label(format!("{} · {}",m.author,m.stamp));ui.label(&m.note);}else{ui.small(label(ui,"旧版无独立提交人和备注记录"));}
 ui.label(format!("{} {} · {} {} · {} {}",label(ui,"新增构件"),p.added,label(ui,"删除构件"),p.removed,label(ui,"修改构件"),p.changed));
 ui.small(label(ui,"净体积为已知物理计量；破折号=缺失/未知，不等于零"));
 if !p.other_fields.is_empty(){let fields=p.other_fields.iter().map(|k|label(ui,field(k))).collect::<BTreeSet<_>>();ui.label(format!("{}: {}",label(ui,"其他字段变化"),fields.into_iter().collect::<Vec<_>>().join(" / ")));}
 ui.collapsing(label(ui,"构件差异明细"),|ui|{for row in p.rows.iter().take(200){ui.push_id(row.id,|ui|{
  ui.small(format!("{} · {}",label(ui,match row.kind{"added"=>"新增构件","removed"=>"删除构件",_=>"修改构件"}),row.id));
  ui.label(format!("{} → {}",row.old_name.as_deref().unwrap_or("—"),row.new_name.as_deref().unwrap_or("—")));
  ui.label(format!("{} → {}",vol(row.old_volume),vol(row.new_volume)));
 });}if p.rows.len()>200{ui.small(label(ui,"仅展示前200项；完整差异见JSON"));}});
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::compact_ui_tests::{capture,click,full_click};
 use rust_decimal_macros::dec;
 fn fixture()->EngCraftDesktopApp{
  let mut a=EngCraftDesktopApp::blank();let src=seed::build_seed_project();let mut e=src.entities.iter().find(|e|e.category==EntityCategory::BimWall).unwrap().clone();
  e.id=Uuid::new_v4();e.name="Source A / 客户".into();e.dims=ExactDimension3D::from_mm(1000,1000,1000);e.origin=FixedPoint3D::ORIGIN;e.cylinder=None;e.openings.clear();e.param_bindings=Default::default();e.property_overrides.clear();
  let m=src.property_library.get("mat-concrete-c35").unwrap().clone();e.property_id=Some(m.id.clone());a.doc.property_library.profiles.insert(m.id.clone(),m);
  if let TagClassification::Classified{ref mut cbs,..}=e.classification{cbs.unit="m3".into();cbs.composite_recipe=None;}
  let mut b=e.clone();b.id=Uuid::new_v4();b.name="Removed B".into();b.origin.x=FixedLength::from_mm(4000);
  a.doc.entities=vec![e,b];a.recompute_all();a.switch_module(ModuleId::SyncOperation);a
 }
 fn account(a:&mut EngCraftDesktopApp,path:&std::path::Path,name:&str){
  let db=Connection::open(path).unwrap();init(&db).unwrap();a.sync.db=Some(db);a.sync.login=name.into();a.sync.password="synthetic-local-password".into();a.sync.authenticate(true).unwrap();
 }
 fn publish(a:&mut EngCraftDesktopApp,note:&str){
  a.sync.apply(&a.doc,Action::Checkout).unwrap();a.sync.note=note.into();a.sync.apply(&a.doc,Action::Publish).unwrap();
 }
 fn backup_count(a:&EngCraftDesktopApp,key:&str)->i64{a.sync.db.as_ref().unwrap().query_row("SELECT COUNT(*) FROM backups WHERE project=? AND author=?",params![key,a.sync.user],|r|r.get(0)).unwrap()}
 #[test]
 fn actual_version_comparison_and_exact_pull_rejects_new_head_and_local_change(){
  let mut a=fixture();let key=a.doc.project_id.clone();let ida=a.doc.entities[0].id;let idb=a.doc.entities[1].id;
  let dir=std::env::temp_dir().join(format!("engos-12b1-{}",Uuid::new_v4()));std::fs::create_dir_all(&dir).unwrap();let path=dir.join("local.db");
  let mut b=EngCraftDesktopApp::blank();b.replace_document(a.doc.clone());b.switch_module(ModuleId::SyncOperation);a.export_dir=dir.clone();b.export_dir=dir.clone();
  account(&mut a,&path,"Author A");account(&mut b,&path,"Reviewer B");
  publish(&mut a,"Synthetic V1 1m³ source");b.sync.refresh(&key).unwrap();
  click(&mut b,"拉取最新");assert_eq!(b.sync.pull_preview.as_ref().unwrap().target.version,1);click(&mut b,"确认拉取");assert_eq!(b.sync.base,Some((key.clone(),1)));
  a.doc.entities[0].dims.length=FixedLength::from_mm(2000);a.doc.entities.remove(1);
  let mut c=a.doc.entities[0].clone();c.id=Uuid::new_v4();c.name="New C".into();c.dims.length=FixedLength::from_mm(1000);c.origin.x=FixedLength::from_mm(4000);let idc=c.id;a.doc.entities.push(c);a.recompute_all();publish(&mut a,"Synthetic V2 add C remove B modify A");
  b.sync.refresh(&key).unwrap();b.sync.tab(Page::History);
  b.sync.versions.source_shared=true;b.sync.versions.source=1;b.sync.versions.target=2;
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut b,&ctx,"共享版本对比");full_click(&mut b,&ctx,"比较版本");
  let p=b.sync.versions.report.as_ref().unwrap();
  assert_eq!((p.added,p.removed,p.changed),(1,1,1));let q=p.rows.iter().find(|r|r.id==ida).unwrap();assert_eq!((q.old_volume,q.new_volume),(Some(dec!(1)),Some(dec!(2))));
  assert!(p.rows.iter().any(|r|r.id==idb&&r.kind=="removed")&&p.rows.iter().any(|r|r.id==idc&&r.kind=="added"));
  assert_eq!(p.target.meta.as_ref().unwrap().author,"Author A");assert_eq!(p.target.meta.as_ref().unwrap().note,"Synthetic V2 add C remove B modify A");
  full_click(&mut b,&ctx,"构件差异明细");crate::compact_ui_tests::capture_context(&mut b,&ctx,"12B1_zh_compare_v1_v2");
  full_click(&mut b,&ctx,"导出版本对比 JSON");let export=std::fs::read_dir(&dir).unwrap().filter_map(|d|d.ok()).find(|d|d.file_name().to_string_lossy().starts_with("version-comparison-")).unwrap().path();
  let exported:serde_json::Value=serde_json::from_slice(&std::fs::read(&export).unwrap()).unwrap();assert_eq!(exported["target"]["version"],2);assert_eq!(exported["rows"].as_array().unwrap().len(),3);
  // Notes are tied to the exact snapshot and immutable local metadata hash.
  let db=a.sync.db.as_ref().unwrap();db.execute("UPDATE snapshot_notes SET note='tampered' WHERE project=? AND version=2",[&key]).unwrap();
  assert!(b.sync.compare_versions(&b.doc,Some(1),2).is_err());db.execute("UPDATE snapshot_notes SET note='Synthetic V2 add C remove B modify A' WHERE project=? AND version=2",[&key]).unwrap();
  b.doc.entities[0].name="Local committed 客户原名".into();b.recompute_all();b.sync.tab(Page::Project);b.sync.refresh(&key).unwrap();
  click(&mut b,"拉取最新");assert_eq!(b.sync.pull_preview.as_ref().unwrap().target.version,2);capture(&mut b,"12B1_zh_pull_v2");
  b.doc.entities[0].name="Local changed after preview".into();b.recompute_all();let local_changed=serde_json::to_value(b.export_snapshot()).unwrap();let count=backup_count(&b,&key);
  click(&mut b,"确认拉取");assert!(b.sync.message.contains("过期"));assert_eq!(backup_count(&b,&key),count);assert_eq!(serde_json::to_value(b.export_snapshot()).unwrap(),local_changed);assert_eq!(b.sync.base,Some((key.clone(),1)));
  click(&mut b,"拉取最新");assert_eq!(b.sync.pull_preview.as_ref().unwrap().target.version,2);
  a.doc.entities[0].dims.length=FixedLength::from_mm(3000);a.recompute_all();publish(&mut a,"Synthetic V3 A=3m³");b.sync.refresh(&key).unwrap();
  capture(&mut b,"12B1_zh_head_advanced");click(&mut b,"确认拉取");assert!(b.sync.message.contains("过期"));assert_eq!(backup_count(&b,&key),count);assert_eq!(serde_json::to_value(b.export_snapshot()).unwrap(),local_changed);assert_eq!(b.sync.base,Some((key.clone(),1)));
  b.ui_lang=UiLang::EnUs;click(&mut b,"Pull latest");assert_eq!(b.sync.pull_preview.as_ref().unwrap().target.version,3);capture(&mut b,"12B1_en_pull_v3");click(&mut b,"Confirm pull");
  assert_eq!(b.sync.base,Some((key.clone(),3)));assert_eq!(b.doc.entities[0].dims.length,FixedLength::from_mm(3000));assert_eq!(backup_count(&b,&key),count+1);
  let backed=b.sync.export_backup(&key,&dir).unwrap();let data=std::fs::read(backed).unwrap();let doc=unpack_ecp_bundle(&data).unwrap().1;assert_eq!(serde_json::to_value(doc).unwrap(),local_changed);
  let stored:Vec<u8>=b.sync.db.as_ref().unwrap().query_row("SELECT data FROM backups WHERE project=? AND author=? ORDER BY rowid DESC LIMIT 1",params![key,b.sync.user],|r|r.get(0)).unwrap();assert_eq!(stored,data);
  b.sync.refresh(&key).unwrap();capture(&mut b,"12B1_en_v3_pulled");drop(a);drop(b);std::fs::remove_dir_all(dir).unwrap();
 }
}
