//! Local corrective-action register, anchored to frozen audit evidence.
//! Typed append-only hash-linked records are not identity authentication or a
//! professional compliance certificate.
use super::*;
use chrono::NaiveDate;
use serde::{Deserialize,Serialize};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
enum Action{Assign,Submit,Return,Verify}
impl Action{
 fn label(self)->&'static str{match self{Self::Assign=>"分派整改",Self::Submit=>"提交整改",Self::Return=>"退回整改",Self::Verify=>"复核关闭"}}
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
struct Body{
 issue:Uuid, seq:u32, action:Action, previous:Option<String>,
 project:String, finding:String, origin_snapshot:String, origin_sha:String,
 evidence_snapshot:String,evidence_sha:String,source_revision:u32,source_sha:String,
 owner:String,due:String,actor:String,note:String,recorded_at:chrono::DateTime<Utc>,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
struct Record{body:Body,sha256:String}
fn sha<T:Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).unwrap()).unwrap())}
#[derive(Debug,Clone,Serialize)]
struct Draft{action:Action,issue:Uuid,finding:String,owner:String,due:String,actor:String,note:String}
#[derive(Debug,Clone)]
struct Preview{digest:String,body:Body}
#[derive(Default)]
pub(super) struct IssueUi{selected:Option<Uuid>,finding:Option<String>,draft:Option<Draft>,preview:Option<Preview>,error:Option<String>}
fn required(s:&str,n:usize)->bool{!s.trim().is_empty()&&s.chars().count()<=n}
fn date(s:&str)->Option<NaiveDate>{let d=NaiveDate::parse_from_str(s,"%Y-%m-%d").ok()?;(d.format("%Y-%m-%d").to_string()==s).then_some(d)}
fn label(ui:&Ui,s:&str)->String{crate::localize::tr(ui.ctx(),s).into()}
fn status(b:&Body)->&'static str{match b.action{Action::Assign|Action::Return=>"待整改",Action::Submit=>"待独立复核",Action::Verify=>"已关闭（历史证据）"}}
fn record_rows(doc:&ProjectDocument)->Result<BTreeMap<Uuid,Record>,String>{
 let mut rows=BTreeMap::<Uuid,Record>::new();
 let mut active=BTreeSet::<(String,String)>::new();
 for raw in &doc.audit_issue_events{
  let r:Record=serde_json::from_value(raw.clone()).map_err(|_|"整改记录无法读取")?;
  let b=&r.body;
  if r.sha256!=sha(b)||b.seq==0||date(&b.due).is_none()||!required(&b.owner,120)||!required(&b.actor,120)||!required(&b.note,2000){return Err("整改记录摘要或字段异常".into());}
  let source=snapshot(doc,&b.origin_snapshot,&b.origin_sha)?;
  let original=finding(source,&b.finding)?;
  if source["body"]["payload"]["project_id"].as_str()!=Some(&b.project){return Err("整改冻结证据工程身份异常".into());}
  if !matches!(original["status"].as_str(),Some("REVIEW"|"BLOCKED"|"NOT_CHECKED")){return Err("整改来源不是待核发现项".into());}
  let evidence=snapshot(doc,&b.evidence_snapshot,&b.evidence_sha)?;
  let ef=finding(evidence,&b.finding)?;
  if evidence["body"]["payload"]["project_id"].as_str()!=Some(&b.project){return Err("整改冻结证据工程身份异常".into());}
  if matches!(b.action,Action::Assign|Action::Verify)&&(evidence["body"]["payload"]["source_sha256"].as_str()!=Some(&b.source_sha)||evidence["body"]["payload"]["revision"].as_u64()!=Some(b.source_revision as u64)){return Err("整改记录与冻结来源版本不符".into());}
  if b.action==Action::Verify && ef["status"]!="PASS"{return Err("关闭记录缺少通过证据".into());}
  if let Some(old)=rows.get(&b.issue){
   let p=&old.body;
   if b.seq!=p.seq.checked_add(1).ok_or("整改序号溢出")?||b.previous.as_deref()!=Some(&old.sha256)||b.project!=p.project||b.finding!=p.finding||b.origin_snapshot!=p.origin_snapshot||b.origin_sha!=p.origin_sha||b.owner!=p.owner||b.due!=p.due||b.recorded_at<p.recorded_at{return Err("整改历史链异常".into());}
   if !matches!((p.action,b.action),(Action::Assign|Action::Return,Action::Submit)|(Action::Submit,Action::Return|Action::Verify)){return Err("整改状态转换无效".into());}
   if b.action==Action::Verify{
    let t=evidence["body"]["recorded_at"].as_str().and_then(|v|chrono::DateTime::parse_from_rfc3339(v).ok()).ok_or("复核快照日期异常")?;
    if b.actor.eq_ignore_ascii_case(&p.actor)||b.actor.eq_ignore_ascii_case(&b.owner)||b.evidence_snapshot==b.origin_snapshot||t<p.recorded_at{return Err("复核人或复核证据不满足关闭条件".into());}
    active.remove(&(b.project.clone(),b.finding.clone()));
   }
  }else{
   if b.seq!=1||b.previous.is_some()||b.action!=Action::Assign||b.evidence_snapshot!=b.origin_snapshot||!active.insert((b.project.clone(),b.finding.clone())){return Err("整改初始记录或重复开放项异常".into());}
  }
  rows.insert(b.issue,r);
 }
 Ok(rows)
}
fn snapshot<'a>(doc:&'a ProjectDocument,id:&str,digest:&str)->Result<&'a serde_json::Value,String>{
 let mut matches=doc.audit_snapshots.iter().filter(|r|r["body"]["id"].as_str()==Some(id));
 let r=matches.next().ok_or("整改冻结证据缺失")?;
 if matches.next().is_some()||r["sha256"].as_str()!=Some(digest)||sha(&r["body"])!=digest{return Err("整改冻结证据摘要异常".into());}Ok(r)
}
fn finding<'a>(r:&'a serde_json::Value,code:&str)->Result<&'a serde_json::Value,String>{
 let mut fs=r["body"]["payload"]["findings"].as_array().ok_or("冻结证据发现项缺失")?.iter().filter(|f|f["code"].as_str()==Some(code));
 let f=fs.next().ok_or("冻结证据发现项缺失")?;if fs.next().is_some(){return Err("冻结证据发现项重复".into());}Ok(f)
}
impl EngCraftDesktopApp{
 pub(crate) fn audit_issue_pending(&self)->bool{self.audit_state.issues.draft.is_some()}
 pub(crate) fn audit_issue_completion(&self)->Result<(),String>{
  if record_rows(&self.doc)?.values().any(|r|r.body.project==self.doc.project_id&&r.body.action!=Action::Verify){return Err("仍有整改记录未关闭".into());}Ok(())
 }
 fn current_frozen(&self)->Result<&serde_json::Value,String>{
  if self.audit_pending_edits(){return Err("先确认或取消其他工程候选".into());}
  let r=self.doc.audit_snapshots.last().ok_or("先冻结当前工程审计证据")?;
  let id=r["body"]["id"].as_str().ok_or("整改冻结证据缺失")?;let hash=r["sha256"].as_str().ok_or("整改冻结证据摘要异常")?;
  snapshot(&self.doc,id,hash)?;
  if r["body"]["payload"]["project_id"].as_str()!=Some(&self.doc.project_id){return Err("整改操作需要当前冻结证据；请重新冻结审计快照".into());}
  if sha(&r["body"]["payload"])!=sha(&self.audit_payload()){return Err("整改操作需要当前冻结证据；请重新冻结审计快照".into());}
  Ok(r)
 }
 fn issue_begin(&mut self,action:Action)->Result<(),String>{
  if self.audit_issue_pending(){return Err("先确认或取消整改记录候选".into());}
  let rows=record_rows(&self.doc)?;
  let d=if action==Action::Assign{
   let code=self.audit_state.issues.finding.clone().ok_or("请选择冻结发现项")?;
   let r=self.current_frozen()?;let f=finding(r,&code)?;
   if f["status"]=="PASS"||rows.values().any(|r|r.body.project==self.doc.project_id&&r.body.finding==code&&r.body.action!=Action::Verify){return Err("该发现项已通过或已有开放整改".into());}
   Draft{action,issue:Uuid::new_v4(),finding:code,owner:String::new(),due:String::new(),actor:String::new(),note:String::new()}
  }else{
   let r=rows.get(&self.audit_state.issues.selected.ok_or("请选择整改记录")?).ok_or("整改记录不存在")?;
   let b=&r.body;
   if b.project!=self.doc.project_id{return Err("来源工程不同；仅保留历史记录".into());}
   if !matches!((b.action,action),(Action::Assign|Action::Return,Action::Submit)|(Action::Submit,Action::Return|Action::Verify)){return Err("整改状态转换无效".into());}
   Draft{action,issue:b.issue,finding:b.finding.clone(),owner:b.owner.clone(),due:b.due.clone(),actor:String::new(),note:String::new()}
  };
  self.audit_state.issues.draft=Some(d);self.audit_state.issues.preview=None;Ok(())
 }
 fn issue_digest(&self)->String{sha(&(&self.doc.project_id,self.doc.revision,&self.doc.audit_issue_events,&self.doc.audit_snapshots,self.audit_source_digest(),&self.audit_state.issues.draft))}
 fn issue_body(&self,stamp:chrono::DateTime<Utc>)->Result<Body,String>{
  let d=self.audit_state.issues.draft.as_ref().ok_or("没有整改记录候选")?;
  if !required(&d.owner,120)||!required(&d.actor,120)||!required(&d.note,2000)||date(&d.due).is_none(){return Err("填写责任人、负责人/复核人、有效YYYY-MM-DD日期及1–2000字证据".into());}
  if self.audit_pending_edits(){return Err("先确认或取消其他工程候选".into());}
  let rows=record_rows(&self.doc)?;
  let (seq,previous,origin_snapshot,origin_sha,evidence_snapshot,evidence_sha)=if d.action==Action::Assign{
   if date(&d.due).unwrap()<Utc::now().date_naive(){return Err("分派截止日期不得早于今天（UTC）".into());}
   if rows.values().any(|r|r.body.project==self.doc.project_id&&r.body.finding==d.finding&&r.body.action!=Action::Verify){return Err("该发现项已有开放整改".into());}
   let r=self.current_frozen()?;let f=finding(r,&d.finding)?;
   if !matches!(f["status"].as_str(),Some("REVIEW"|"BLOCKED"|"NOT_CHECKED")){return Err("整改来源不是待核发现项".into());}
   let id=r["body"]["id"].as_str().unwrap().to_owned();let hash=r["sha256"].as_str().unwrap().to_owned();(1,None,id.clone(),hash.clone(),id,hash)
  }else{
   let r=rows.get(&d.issue).ok_or("整改记录不存在")?;let b=&r.body;
   if b.project!=self.doc.project_id||d.owner!=b.owner||d.due!=b.due||d.finding!=b.finding||!matches!((b.action,d.action),(Action::Assign|Action::Return,Action::Submit)|(Action::Submit,Action::Return|Action::Verify)){return Err("整改状态转换无效".into());}
   let (id,hash)=if d.action==Action::Verify{
    if d.actor.trim().eq_ignore_ascii_case(&b.actor)||d.actor.trim().eq_ignore_ascii_case(&b.owner){return Err("复核人必须区别于提交人及责任人（本机名称记录）".into());}
    let s=self.current_frozen()?;let f=finding(s,&d.finding)?;
    let t=s["body"]["recorded_at"].as_str().and_then(|v|chrono::DateTime::parse_from_rfc3339(v).ok()).ok_or("复核快照日期异常")?;
    if f["status"]!="PASS"||t<b.recorded_at||s["body"]["id"].as_str()==Some(&b.origin_snapshot){return Err("最新复核发现项未通过或快照早于整改提交".into());}
    (s["body"]["id"].as_str().unwrap().to_owned(),s["sha256"].as_str().unwrap().to_owned())
   }else{(b.origin_snapshot.clone(),b.origin_sha.clone())};
   (b.seq.checked_add(1).ok_or("整改序号溢出")?,Some(r.sha256.clone()),b.origin_snapshot.clone(),b.origin_sha.clone(),id,hash)
  };
  Ok(Body{issue:d.issue,seq,action:d.action,previous,project:self.doc.project_id.clone(),finding:d.finding.clone(),origin_snapshot,origin_sha,evidence_snapshot,evidence_sha,source_revision:self.doc.revision,source_sha:self.audit_source_digest(),owner:d.owner.trim().into(),due:d.due.clone(),actor:d.actor.trim().into(),note:d.note.trim().into(),recorded_at:stamp})
 }
 fn issue_preview(&mut self)->Result<(),String>{
  let body=self.issue_body(Utc::now())?;self.audit_state.issues.preview=Some(Preview{digest:self.issue_digest(),body});Ok(())
 }
 fn issue_commit(&mut self)->Result<(),String>{
  let p=self.audit_state.issues.preview.clone().ok_or("请先预览整改记录")?;
  if p.digest!=self.issue_digest()||self.issue_body(p.body.recorded_at)?!=p.body{return Err("整改候选已过期；重新预览".into());}
  if self.doc.audit_issue_events.len()>=4096{return Err("整改记录已达4096条；未覆盖历史".into());}
  let r=Record{sha256:sha(&p.body),body:p.body};let id=r.body.issue;
  // Validate whole append-only history before changing the current document.
  let mut candidate=self.doc.clone();candidate.audit_issue_events.push(serde_json::to_value(&r).unwrap());record_rows(&candidate)?;
  self.doc.audit_issue_events=candidate.audit_issue_events;self.doc.updated_at=Utc::now();
  if r.body.action!=Action::Verify&&self.doc.workflow.steps[9]==eng_bundle::StepStatus::Done{self.doc.workflow.steps[9]=eng_bundle::StepStatus::Pending;self.doc.workflow.needs_review[9]=true;}
  self.audit_state.issues.draft=None;self.audit_state.issues.preview=None;self.audit_state.issues.selected=Some(id);self.notify("整改记录已确认；保留原始冻结证据",false);Ok(())
 }
 fn issue_export(&mut self)->Result<(),String>{
  if self.audit_issue_pending(){return Err("先确认或取消整改记录候选".into());}
  record_rows(&self.doc)?;
  if self.doc.audit_issue_events.is_empty(){return Err("没有已确认整改记录".into());}
  let ids=self.doc.audit_issue_events.iter().filter_map(|raw|serde_json::from_value::<Record>(raw.clone()).ok()).flat_map(|r|[r.body.origin_snapshot,r.body.evidence_snapshot]).collect::<BTreeSet<_>>();
  let evidence=self.doc.audit_snapshots.iter().filter(|r|r["body"]["id"].as_str().is_some_and(|id|ids.contains(id))).cloned().collect::<Vec<_>>();
  let body=serde_json::json!({"project_id":self.doc.project_id,"project_code":self.doc.project_code,"records":self.doc.audit_issue_events,"frozen_evidence":evidence,"scope":"Local corrective-action tracking, not identity authentication or professional sign-off"});
  let digest=sha(&body);let archive=serde_json::json!({"sha256":digest,"body":body});
  let bytes=serde_json::to_vec_pretty(&archive).map_err(|e|e.to_string())?;
  self.save_export_file(&format!("corrective-actions-{}.json",&digest[..16]),&bytes);Ok(())
 }
 pub(crate) fn issue_register_panel(&mut self,ui:&mut Ui){
  ui.small(label(ui,"本机整改记录；非身份认证或专业签章"));
  let rows=match record_rows(&self.doc){Ok(r)=>r,Err(e)=>{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));return;}};
  let active=rows.values().filter(|r|r.body.project==self.doc.project_id&&r.body.action!=Action::Verify).count();
  ui.label(format!("{} {} / {}",label(ui,"开放整改"),active,rows.len()));
  if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出整改记录 JSON",!rows.is_empty()&&!self.audit_issue_pending(),false).clicked(){self.audit_state.issues.error=self.issue_export().err();}
  if !self.audit_issue_pending(){
   if let Ok(s)=self.current_frozen(){
    let candidates=s["body"]["payload"]["findings"].as_array().unwrap().iter().filter(|f|matches!(f["status"].as_str(),Some("REVIEW"|"BLOCKED"|"NOT_CHECKED"))).map(|f|(f["code"].as_str().unwrap_or("").to_owned(),f["label"].as_str().unwrap_or("").to_owned())).collect::<Vec<_>>();
    egui::ComboBox::from_id_salt("issue_finding").selected_text(self.audit_state.issues.finding.as_ref().and_then(|k|candidates.iter().find(|(c,_)|c==k).map(|(_,n)|label(ui,n))).unwrap_or_else(||label(ui,"选择冻结发现项"))).show_ui(ui,|ui|{for (code,name) in &candidates{ui.selectable_value(&mut self.audit_state.issues.finding,Some(code.clone()),label(ui,name));}});
    if crate::icons::action_button(ui,SwIcon::InsertComponent,"分派整改",true,false).clicked(){self.audit_state.issues.error=self.issue_begin(Action::Assign).err();}
   }else{ui.small(label(ui,"分派和关闭需要当前冻结证据"));}
  }
  ui.separator();
  for (id,r) in &rows{let b=&r.body;let name=snapshot(&self.doc,&b.origin_snapshot,&b.origin_sha).ok().and_then(|s|finding(s,&b.finding).ok()).and_then(|f|f["label"].as_str()).unwrap_or(&b.finding);
   if ui.selectable_label(self.audit_state.issues.selected==Some(*id),format!("{} · {}",label(ui,name),label(ui,status(b)))).clicked(){self.audit_state.issues.selected=Some(*id);}
  }
  if let Some(r)=self.audit_state.issues.selected.and_then(|id|rows.get(&id)){let b=&r.body;
   ui.label(format!("{}: {}",label(ui,"责任人"),b.owner));ui.label(format!("{}: {}",label(ui,"截止日期"),b.due));
   if b.action!=Action::Verify&&date(&b.due).is_some_and(|d|d<Utc::now().date_naive()){ui.colored_label(SW_ERR,label(ui,"已逾期（UTC）"));}
   ui.small(format!("v{} · R{}",b.seq,b.source_revision));ui.label(&b.note);
   if b.action==Action::Verify{
    let live=self.audit_payload();let pass=live["findings"].as_array().is_some_and(|fs|fs.iter().any(|f|f["code"].as_str()==Some(&b.finding)&&f["status"]=="PASS"));
    ui.small(label(ui,if pass{"当前发现项通过；关闭证据仍为历史版"}else{"当前发现项需重新查核；原关闭记录保留"}));
   }
   if let Some(module)=snapshot(&self.doc,&b.origin_snapshot,&b.origin_sha).ok().and_then(|s|finding(s,&b.finding).ok()).and_then(|f|f["module"].as_u64()).and_then(|m|ModuleId::ALL.get(m as usize)).copied(){if crate::icons::action_button_target(ui,SwIcon::ZoomFit,"定位整改来源",&b.finding,"定位",true,false).clicked(){self.switch_module(module);}}

   if b.project!=self.doc.project_id{ui.small(label(ui,"来源工程不同；仅保留历史记录"));}
   if !self.audit_issue_pending()&&b.project==self.doc.project_id{
    for action in [Action::Submit,Action::Return,Action::Verify]{if matches!((b.action,action),(Action::Assign|Action::Return,Action::Submit)|(Action::Submit,Action::Return|Action::Verify))&&crate::icons::action_button(ui,match action{Action::Submit=>SwIcon::SaveDisk,Action::Return=>SwIcon::Previous,Action::Verify=>SwIcon::Complete,Action::Assign=>SwIcon::InsertComponent},action.label(),true,false).clicked(){self.audit_state.issues.error=self.issue_begin(action).err();}}
   }
   ui.collapsing(label(ui,"整改历史"),|ui|{for raw in &self.doc.audit_issue_events{if let Ok(r)=serde_json::from_value::<Record>(raw.clone()){if r.body.issue==b.issue{ui.label(format!("v{} {} · {} · R{}",r.body.seq,label(ui,r.body.action.label()),r.body.actor,r.body.source_revision));ui.small(r.body.recorded_at.to_rfc3339());ui.label(&r.body.note);}}}});
  }
  let mut preview=false;let mut commit=false;let mut cancel=false;
  if let Some(d)=&mut self.audit_state.issues.draft{
   ui.separator();ui.strong(label(ui,d.action.label()));
   if d.action==Action::Assign{ui.label(label(ui,"责任人"));ui.text_edit_singleline(&mut d.owner);ui.label(label(ui,"截止日期 YYYY-MM-DD"));ui.text_edit_singleline(&mut d.due);}
   ui.label(label(ui,if d.action==Action::Verify{"复核人（名称记录）"}else{"填报人（名称记录）"}));ui.text_edit_singleline(&mut d.actor);
   ui.label(label(ui,"整改要求 / 证据"));ui.text_edit_multiline(&mut d.note);
   preview=crate::icons::action_button(ui,SwIcon::SearchGlass,"预览整改记录",true,false).clicked();cancel=crate::icons::action_button(ui,SwIcon::ClearX,"取消整改候选",true,false).clicked();
  }
  if let Some(p)=&self.audit_state.issues.preview{let current=p.digest==self.issue_digest();ui.small(format!("{} · v{} · R{}",label(ui,p.body.action.label()),p.body.seq,p.body.source_revision));commit=crate::icons::action_button(ui,SwIcon::CheckOk,"确认整改记录",current,false).clicked();}
  if preview{self.audit_state.issues.preview=None;self.audit_state.issues.error=self.issue_preview().err();}
  if commit{self.audit_state.issues.error=self.issue_commit().err();}
  if cancel{self.audit_state.issues.draft=None;self.audit_state.issues.preview=None;self.audit_state.issues.error=None;}
  if let Some(e)=&self.audit_state.issues.error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));}
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::compact_ui_tests::{capture,click,full_click};
 use rust_decimal_macros::dec;
 fn fixture()->EngCraftDesktopApp{
  let mut a=EngCraftDesktopApp::blank();let src=seed::build_seed_project();let mut e=src.entities.iter().find(|e|e.category==EntityCategory::BimWall).unwrap().clone();
  e.id=Uuid::new_v4();e.name="Synthetic 客户原名 A".into();e.dims=ExactDimension3D::from_mm(1000,1000,1000);e.origin=FixedPoint3D::ORIGIN;e.cylinder=None;e.openings.clear();e.param_bindings=Default::default();e.property_overrides.clear();
  let mut m=src.property_library.get("mat-concrete-c35").unwrap().clone();m.id="synthetic-corrective".into();m.name="Finnish ready-mix C35/45 concrete only".into();m.physical.density_kg_m3=dec!(2000);m.cost.unit="m3".into();m.cost.currency=Currency::USD;m.cost.labor_rate=Decimal::ZERO;m.cost.material_rate=dec!(100);m.cost.plant_rate=Decimal::ZERO;m.cost.subcontract_rate=Decimal::ZERO;m.cost.wastage_pct=Decimal::ZERO;m.carbon.embodied_carbon_kgco2e_per_unit=dec!(336);eng_props::carbon_source::bind(&mut m,"FI-SYKE-1.01.012-7000001107","Synthetic Finnish ready-mix concrete only; no reinforcement in this model").unwrap();e.property_id=Some(m.id.clone());a.doc.property_library.profiles.insert(m.id.clone(),m);
  if let TagClassification::Classified{ref mut cbs,..}=e.classification{cbs.unit="m3".into();cbs.composite_recipe=None;}
  a.doc.entities=vec![e];a.doc.costing_config.display_currency=Currency::USD;a.doc.costing_config.fee_items.clear();
  a.doc.audit_rules.push(eng_constraints::CustomRuleSpec{id:"synthetic-carbon-cap".into(),title:"Synthetic 250kg screen".into(),metric:"total_carbon_tco2e".into(),max_limit:dec!(0.25),version:1,unit:"tCO2e".into(),evidence:"Synthetic project threshold, not legal".into(),enabled:true});
  a.recompute_all();a.switch_module(ModuleId::Audit);a
 }
 fn input(a:&mut EngCraftDesktopApp,actor:&str,note:&str){
  let d=a.audit_state.issues.draft.as_mut().unwrap();d.actor=actor.into();d.note=note.into();
 }
 fn freeze(a:&mut EngCraftDesktopApp){click(a,"审计快照");click(a,"生成审计预览");assert!(a.audit_snapshot_pending());assert!(a.collaboration_pending().contains(&"审计证据候选"));click(a,"冻结审计证据");assert!(!a.audit_snapshot_pending());}
 fn commit(a:&mut EngCraftDesktopApp){click(a,"预览整改记录");assert!(a.audit_state.issues.preview.is_some(),"{:?}",a.audit_state.issues.error);click(a,"确认整改记录");assert!(!a.audit_issue_pending(),"{:?}",a.audit_state.issues.error);}
 #[test]
 fn actual_action_assign_submit_return_verify_fresh_evidence_and_ecp(){
  let mut a=fixture();assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.336));freeze(&mut a);
  let orig=a.doc.audit_snapshots[0].clone();assert_eq!(finding(&orig,"project_rules").unwrap()["status"],"REVIEW");
  let source=a.audit_source_digest();let rev=a.doc.revision;let model=a.doc.entities.clone();
  click(&mut a,"整改跟踪");
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);
  full_click(&mut a,&ctx,"选择冻结发现项");full_click(&mut a,&ctx,"项目自定义阈值");full_click(&mut a,&ctx,"分派整改");
  assert!(a.audit_issue_pending());assert!(a.collaboration_pending().contains(&"整改记录候选"));input(&mut a,"Coordinator","Reduce verified source carbon below synthetic 250kg threshold");
  {let d=a.audit_state.issues.draft.as_mut().unwrap();d.owner="Engineer A / 责任原名".into();d.due="not a date".into();}
  assert!(a.issue_preview().is_err());a.audit_state.issues.draft.as_mut().unwrap().due=(Utc::now().date_naive()+chrono::Days::new(10)).format("%Y-%m-%d").to_string();
  click(&mut a,"预览整改记录");assert!(a.audit_state.issues.preview.is_some());capture(&mut a,"10B_zh_assign_preview");
  a.audit_state.issues.draft.as_mut().unwrap().note.push_str(" updated");
  assert!(a.issue_commit().is_err());assert!(a.doc.audit_issue_events.is_empty());commit(&mut a);
  assert_eq!(a.doc.revision,rev);assert_eq!(a.audit_source_digest(),source);assert_eq!(a.doc.entities,model);assert_eq!(a.doc.audit_snapshots[0],orig);
  assert!(a.audit_issue_completion().is_err());assert!(a.issue_begin(Action::Assign).is_err());
  click(&mut a,"提交整改");input(&mut a,"Engineer A / 责任原名","Correction claim before measurement");commit(&mut a);
  click(&mut a,"复核关闭");input(&mut a,"Engineer A / 责任原名","Self review invalid");assert!(a.issue_preview().unwrap_err().contains("复核人"));
  input(&mut a,"Reviewer B","Original failing evidence cannot close");click(&mut a,"预览整改记录");assert!(a.audit_state.issues.error.as_ref().unwrap().contains("未通过"));capture(&mut a,"10B_zh_verify_refused");click(&mut a,"取消整改候选");
  click(&mut a,"退回整改");input(&mut a,"Reviewer B","No passing evidence; correct source and submit again");commit(&mut a);
  // Known answer: 0.5 m³ @ 336 kg/m³ -> 168kg, below 250kg.
  a.doc.entities[0].dims.length=FixedLength::from_mm(500);a.recompute_all();assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.168));assert_eq!(a.cost.direct_cost_total,dec!(50));
  click(&mut a,"提交整改");input(&mut a,"Engineer A / 责任原名","Synthetic geometry reduced to 0.5m3; 168kg estimate");commit(&mut a);
  freeze(&mut a);assert_eq!(finding(a.doc.audit_snapshots.last().unwrap(),"project_rules").unwrap()["status"],"PASS");assert_eq!(a.doc.audit_snapshots[0],orig);
  click(&mut a,"整改跟踪");click(&mut a,"复核关闭");input(&mut a,"Reviewer B","Latest independent frozen threshold PASS; 168kg < 250kg");
  click(&mut a,"预览整改记录");assert!(a.audit_state.issues.preview.is_some());capture(&mut a,"10B_zh_verify_preview");a.ui_lang=UiLang::EnUs;capture(&mut a,"10B_en_verify_preview");click(&mut a,"Confirm action record");
  let rows=record_rows(&a.doc).unwrap();assert_eq!(rows.len(),1);assert_eq!(rows.values().next().unwrap().body.action,Action::Verify);assert_eq!(a.doc.audit_issue_events.len(),5);
  assert!(a.audit_issue_completion().is_ok());assert!(a.audit_completion_check().is_err(),"Other unverified engineering findings cannot be certified by one closed action");
  capture(&mut a,"10B_en_closed");a.ui_lang=UiLang::ZhCn;capture(&mut a,"10B_zh_closed");
  let dir=std::env::temp_dir().join(format!("engos-10b-{}",Uuid::new_v4()));a.export_dir=dir.clone();click(&mut a,"导出整改记录 JSON");
  let path=std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();let export:serde_json::Value=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();assert_eq!(export["sha256"].as_str(),Some(sha(&export["body"]).as_str()));assert_eq!(export["body"]["records"].as_array().unwrap().len(),5);assert_eq!(export["body"]["frozen_evidence"].as_array().unwrap().len(),2);std::fs::remove_dir_all(dir).unwrap();
  let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,doc)=unpack_ecp_bundle(&bytes).unwrap();assert_eq!(doc.audit_issue_events,a.doc.audit_issue_events);assert_eq!(doc.audit_snapshots[0],orig);
  let mut copy=doc.clone();copy.project_id=Uuid::new_v4().to_string();assert!(record_rows(&copy).is_ok(),"recovering another project preserves historical evidence only");let mut recovered=EngCraftDesktopApp::blank();recovered.replace_document(copy);assert!(recovered.audit_issue_completion().is_ok());assert!(recovered.current_frozen().is_err());
  let mut corrupt=doc.clone();corrupt.audit_issue_events[1]["body"]["note"]=serde_json::json!("silent alteration");assert!(record_rows(&corrupt).is_err());let mut corrupt2=doc;corrupt2.audit_snapshots[0]["body"]["payload"]["revision"]=serde_json::json!(999);assert!(record_rows(&corrupt2).is_err());
 }
}
