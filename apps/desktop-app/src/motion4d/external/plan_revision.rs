//! Explicit external plan revision. No date editing, no name remap, no automatic task binding.
use super::*;
use eng_bim::{ImportedMotionPlan,MotionPlanRevisionDecision,MotionPlanRevisionReview};
#[derive(Clone,Copy,Debug,PartialEq,Eq,serde::Serialize)]
enum Choice{Keep,Remove}
#[derive(Clone,Debug,serde::Serialize)]
pub(super) struct Draft{revision:u32,book_sha:String,source_sha:String,plan:ImportedMotionPlan,space:MotionSpace,same_source:bool,decisions:BTreeMap<Uuid,Choice>,prior_instant:Option<i64>}
fn compatible(old:&MotionScenario,plan:&ImportedMotionPlan,space:MotionSpace)->bool{old.space==space&&old.import.format==plan.format&&old.import.project_key==plan.project_key&&old.import.date_basis==plan.date_basis}
fn find<'a>(p:&'a ImportedMotionPlan,k:&str)->Option<&'a ImportedMotionTask>{p.tasks.iter().find(|t|t.key==k)}
fn unchanged(old:&ImportedMotionPlan,new:&ImportedMotionPlan,k:&str)->bool{find(old,k).is_some_and(|o|find(new,k)==Some(o))}
fn task_changes(old:&ImportedMotionPlan,new:&ImportedMotionPlan)->Vec<(String,&'static str)>{let keys=old.tasks.iter().chain(new.tasks.iter()).map(|t|t.key.clone()).collect::<BTreeSet<_>>();keys.into_iter().map(|k|{let status=match(find(old,&k),find(new,&k)){(Some(a),Some(b)) if a==b=>"未变化活动",(Some(_),Some(_))=>"已变化活动",(Some(_),None)=>"已删除活动",(None,Some(_))=>"新增活动（未绑定）",_=>unreachable!()};(k,status)}).collect()}
fn expected(old:&MotionScenario,new:&MotionScenario,review:&MotionPlanRevisionReview)->Option<Vec<ImportedMotionAction>>{
 if old.import.id==new.import.id||review.decisions.len()!=old.actions.len()||review.same_source_confirmed&&!compatible(old,&new.import,new.space){return None}
 let mut result=vec![];for(a,d) in old.actions.iter().zip(&review.decisions){if a.id!=d.action_id||a.task_key!=d.task_key{return None}let exists=find(&new.import,&a.task_key).is_some();let identical=unchanged(&old.import,&new.import,&a.task_key);
  match d.disposition.as_str(){"removed_explicitly"=>{},"retained_unchanged" if review.same_source_confirmed&&identical&&old.scene_sha256==new.scene_sha256=>{let mut n=a.clone();n.plan_id=new.import.id;result.push(n)},"retained_changed_after_review" if review.same_source_confirmed&&exists&&!identical&&old.scene_sha256==new.scene_sha256=>{let mut n=a.clone();n.plan_id=new.import.id;result.push(n)},_=>return None}
 }Some(result)
}
pub(super) fn integrity(old:&MotionScenario,new:&MotionScenario,review:&MotionPlanRevisionReview)->bool{expected(old,new,review).is_some_and(|a|a==new.actions)}
impl EngCraftDesktopApp{
 pub(super) fn begin_plan_revision(&mut self,plan:ImportedMotionPlan,space:MotionSpace,es:&[EngineeringEntity])->Result<(),String>{
  if !self.collaboration_pending().is_empty(){return Err("先确认或取消当前工程候选".into())}
  let old=self.motion_record().ok_or("先复核原施工场景，再导入计划修订")?;
  if old.scenario.import.source_sha256==plan.source_sha256&&old.scenario.space==space{return Err("同一计划文件和空间已导入；无需建立修订".into())}
  let d=Draft{revision:self.doc.revision,book_sha:sha(&self.doc.imported_motion),source_sha:scene_sha(es),plan,space,same_source:false,decisions:BTreeMap::new(),prior_instant:self.motion4d_state.external.instant};
  self.motion4d_state.external.plan_revision=Some(d);self.playing_4d=false;Ok(())
 }
 pub(super) fn plan_revision_current(&self,d:&Draft)->bool{
  if self.cad_active()||self.activity_has_pending()||self.collaboration_pending().iter().any(|r|*r!="施工场景或活动候选"){return false}
  self.doc.revision==d.revision&&sha(&self.doc.imported_motion)==d.book_sha&&self.motion_record().is_some()&&self.motion_source(d.space).is_ok_and(|es|scene_sha(&es)==d.source_sha)
 }
 fn revision_candidate(&self,d:&Draft)->Result<MotionScenario,String>{
  if !self.plan_revision_current(d){return Err("计划修订来源已过期；取消后重新导入".into())}let old=self.motion_record().ok_or("原施工场景无效")?;let mut s=old.scenario.clone();s.import=d.plan.clone();s.space=d.space;s.scene_sha256=d.source_sha.clone();let es=self.motion_source(d.space)?;s.scene_members=rebind::members(&es);s.rebind_review=None;s.plan_revision_review=None;
  let mut decisions=vec![];for a in &old.scenario.actions{let disposition=match d.decisions.get(&a.id){Some(Choice::Remove)=>"removed_explicitly",Some(Choice::Keep) if unchanged(&old.scenario.import,&d.plan,&a.task_key)=>"retained_unchanged",Some(Choice::Keep)=>"retained_changed_after_review",None=>return Err("须明确审阅所有原有动作".into())};decisions.push(MotionPlanRevisionDecision{action_id:a.id,task_key:a.task_key.clone(),disposition:disposition.into()});}
  let review=MotionPlanRevisionReview{prior_scenario_sha256:old.sha256.clone(),same_source_confirmed:d.same_source,decisions};s.actions=expected(&old.scenario,&s,&review).ok_or("项目、UID或模型来源不同；不能保留原动作")?;s.plan_revision_review=Some(review);verify(&s,&es)?;Ok(s)
 }
 pub(super) fn plan_revision_panel(&mut self,ui:&mut Ui){
  let Some(mut d)=self.motion4d_state.external.plan_revision.clone()else{return};let current=self.plan_revision_current(&d);let Some(old)=self.doc.imported_motion.current.clone()else{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"计划修订来源已过期；取消后重新导入"));if crate::icons::action_button(ui,SwIcon::ClearX,"取消计划修订",true,false).clicked(){let u=&mut self.motion4d_state.external;u.plan_revision=None;u.preview=None;u.instant=d.prior_instant;u.error=None;}return};let s=&old.scenario;let permit=compatible(s,&d.plan,d.space);let mut changed=false;
  ui.strong(crate::localize::tr(ui.ctx(),"外部计划修订审阅"));ui.small(crate::localize::tr(ui.ctx(),"不调整工期；逐项确认旧动作处置，新活动不自动绑定。"));ui.small(format!("{} · {} → {} · {}\nSHA {:.12}… → {:.12}…",s.import.format,s.import.project_key,d.plan.format,d.plan.project_key,s.import.source_sha256,d.plan.source_sha256)).on_hover_text(format!("{}\n{}\n→ {}\n{}",s.import.source_name,s.import.source_sha256,d.plan.source_name,d.plan.source_sha256));
  if !current{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"计划修订来源已过期；取消后重新导入"));}
  if permit{changed|=ui.add_enabled(current,egui::Checkbox::new(&mut d.same_source,crate::localize::tr(ui.ctx(),"已核实同一源项目（不仅名称）"))).changed();}else{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"项目、来源格式或模型空间不同；只能明确移除原动作。"));}
  if !d.same_source{d.decisions.retain(|_,v|*v!=Choice::Keep);}
  let changes=if permit{task_changes(&s.import,&d.plan)}else{Vec::new()};if !permit{ui.label(format!("{}: {} / {}",crate::localize::tr(ui.ctx(),"不同来源：原活动 / 新活动"),s.import.tasks.len(),d.plan.tasks.len()));}else{for status in ["未变化活动","已变化活动","已删除活动","新增活动（未绑定）"]{let n=changes.iter().filter(|(_,v)|*v==status).count();ui.label(format!("{}: {n}",crate::localize::tr(ui.ctx(),status)));}}
  if permit{ui.collapsing(crate::localize::tr(ui.ctx(),"查看UID及日期差分"),|ui|{egui::ScrollArea::vertical().id_salt("r23a_diff").max_height(240.).show(ui,|ui|for(k,status)in &changes{ui.separator();ui.label(format!("UID {k} · {}",crate::localize::tr(ui.ctx(),status)));for (label,p) in [("原活动",&s.import),("新活动",&d.plan)]{ui.small(crate::localize::tr(ui.ctx(),label));if let Some(t)=find(p,k){ui.small(format!("{} {} · WBS {}\n{} → {}",t.code,t.name,t.wbs,clock_label(t.start_second),clock_label(t.finish_second)));}else{ui.small("—");}}});});}
  let keep_ok=current&&permit&&d.same_source;
  if crate::icons::action_button(ui,SwIcon::Chain,"保留全部未变化绑定",keep_ok,false).clicked(){for a in &s.actions{if unchanged(&s.import,&d.plan,&a.task_key){d.decisions.insert(a.id,Choice::Keep);}}changed=true;}
  egui::ScrollArea::vertical().id_salt("r23a_actions").max_height(430.).show(ui,|ui|for a in &s.actions{ui.push_id(a.id,|ui|{ui.separator();ui.label(format!("UID {} · {:.8}",a.task_key,a.target_id.to_string())).on_hover_text(a.target_id.to_string());ui.small(crate::localize::tr(ui.ctx(),action_label(&a.kind)));for (label,p) in [("原活动",&s.import),("新活动",&d.plan)]{if let Some(t)=find(p,&a.task_key){ui.small(format!("{}: {} {}\n{} → {}",crate::localize::tr(ui.ctx(),label),t.code,t.name,clock_label(t.start_second),clock_label(t.finish_second)));}else{ui.small(format!("{}: —",crate::localize::tr(ui.ctx(),label)));}}
   ui.horizontal_wrapped(|ui|{if crate::icons::action_button_target(ui,SwIcon::Chain,"复核保留原动作",&a.id.to_string(),"",keep_ok&&find(&d.plan,&a.task_key).is_some(),false).clicked(){d.decisions.insert(a.id,Choice::Keep);changed=true;}
   if crate::icons::action_button_target(ui,SwIcon::Trash,"明确移除原动作",&a.id.to_string(),"",current,false).clicked(){d.decisions.insert(a.id,Choice::Remove);changed=true;}
   ui.small(crate::localize::tr(ui.ctx(),match d.decisions.get(&a.id){Some(Choice::Keep)=>"已选择保留",Some(Choice::Remove)=>"已选择移除",None=>"待选择"}));});});});
  if changed{self.motion4d_state.external.plan_revision=Some(d.clone());self.motion4d_state.external.preview=None;}
  let candidate=self.revision_candidate(&d);if d.decisions.len()==s.actions.len(){if let Err(e)=&candidate{ui.colored_label(SW_ERR,external_error_ui(ui.ctx(),e));}}
  if crate::icons::action_button(ui,SwIcon::ProbeSensor,"预览计划修订候选",candidate.is_ok(),false).clicked(){let r=candidate.and_then(|c|self.make_motion_preview(c));self.external_error(r);}
  let valid=self.imported_preview_valid();if valid{ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"修订候选未提交；旧碰撞证据不可复用"));}
  if crate::icons::action_button(ui,SwIcon::CheckOk,"确认计划修订",valid,false).clicked(){let r=self.commit_motion();self.external_error(r);}
  if crate::icons::action_button(ui,SwIcon::ClearX,"取消计划修订",true,false).clicked(){let u=&mut self.motion4d_state.external;u.plan_revision=None;u.preview=None;u.instant=d.prior_instant;u.error=None;self.playing_4d=false;}
 }
}
