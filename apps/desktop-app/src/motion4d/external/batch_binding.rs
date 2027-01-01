//! Explicit one external UID → multiple selected stable target UUIDs. One atomic
//! candidate; independently materialized world paths, no associative mechanism.
use super::*;
const MAX_TARGETS:usize=32;
#[derive(Clone,Debug,serde::Serialize)]
pub(super) struct Draft{
 revision:u32,book_sha:String,source_sha:String,task_key:Option<String>,targets:BTreeSet<Uuid>,kind:ActionMode,relative_path:String,prior_instant:Option<i64>,
}
fn relative_paths(raw:&str,e:&EngineeringEntity)->Result<Vec<MotionWaypoint>,String>{
 let mut points=path_parse(raw)?;if points[0].origin!=FixedPoint3D::ORIGIN{return Err("批量相对路径首点必须为0,0,0 mm".into())}
 if points.iter().all(|w|w.origin==FixedPoint3D::ORIGIN){return Err("移动至少需要一个非零相对位移点".into())}
 let base=point_nm(e.origin);for w in &mut points{let delta=point_nm(w.origin);let mut out=[0i128;3];for i in 0..3{out[i]=base[i].checked_add(delta[i]).ok_or("批量世界坐标溢出")?;}w.origin=point_from(out);}validate_path(&points)?;Ok(points)
}
fn target_label(e:&EngineeringEntity)->String{format!("{} · {:.8}",e.name,e.id.to_string())}
fn task_label(t:&ImportedMotionTask)->String{format!("UID {} · {} {}",t.key,t.code,t.name)}
impl EngCraftDesktopApp{
 pub(super) fn begin_batch_binding(&mut self)->Result<(),String>{
  if !self.collaboration_pending().is_empty(){return Err("先确认或取消当前工程候选".into())}
  let r=self.motion_record().ok_or("先确认有效外部计划和场景")?;let es=self.motion_source(r.scenario.space)?;
  if es.len()<2{return Err("批量绑定至少需要两个有效目标".into())}
  let d=Draft{revision:self.doc.revision,book_sha:sha(&self.doc.imported_motion),source_sha:scene_sha(&es),task_key:None,targets:BTreeSet::new(),kind:ActionMode::Install,relative_path:"0,0,0,0\n100,0,0,0".into(),prior_instant:self.motion4d_state.external.instant};
  self.motion4d_state.external.batch_binding=Some(d);self.playing_4d=false;Ok(())
 }
 pub(super) fn batch_binding_current(&self,d:&Draft)->bool{
  if self.cad_active()||self.activity_has_pending()||self.collaboration_pending().iter().any(|r|*r!="施工场景或活动候选"){return false}
  self.doc.revision==d.revision&&sha(&self.doc.imported_motion)==d.book_sha&&self.motion_record().is_some_and(|r|self.motion_source(r.scenario.space).is_ok_and(|es|scene_sha(&es)==d.source_sha))
 }
 fn batch_candidate(&self,d:&Draft)->Result<MotionScenario,String>{
  if !self.batch_binding_current(d){return Err("批量绑定来源已过期；取消后重新开始".into())}
  if !(2..=MAX_TARGETS).contains(&d.targets.len()){return Err("明确选择2–32个独立目标".into())}
  let old=self.motion_record().ok_or("先确认有效外部计划和场景")?;let mut s=old.scenario.clone();let key=d.task_key.as_ref().ok_or("请选择外部任务")?;task(&s,key)?;let es=self.motion_source(s.space)?;s.rebind_review=None;s.plan_revision_review=None;
  if s.actions.len()+d.targets.len()>512{return Err("批量绑定将超过512条场景动作".into())}
  for id in &d.targets{let e=es.iter().find(|e|e.id==*id).ok_or("目标不存在")?;if s.actions.iter().any(|a|a.target_id==*id&&a.task_key==*key){return Err("该活动已绑定所选目标；不能重复批量绑定".into())}
   let kind=match d.kind{ActionMode::Install=>ImportedMotionKind::InstallAtFinish,ActionMode::Remove=>ImportedMotionKind::RemoveAtFinish,ActionMode::Move=>ImportedMotionKind::TranslatePath{waypoints:relative_paths(&d.relative_path,e)?}};
   s.actions.push(ImportedMotionAction{id:Uuid::new_v4(),plan_id:s.import.id,task_key:key.clone(),target_id:*id,target_geometry_sha256:eng_bundle::model_geometry_sha256(e),kind});
  }verify(&s,&es)?;Ok(s)
 }
 pub(super) fn batch_binding_panel(&mut self,ui:&mut Ui){
  let Some(mut d)=self.motion4d_state.external.batch_binding.clone()else{return};let current=self.batch_binding_current(&d);let old=self.doc.imported_motion.current.clone();let es=old.as_ref().and_then(|r|self.motion_source(r.scenario.space).ok()).unwrap_or_default();let mut changed=false;
  ui.strong(crate::localize::tr(ui.ctx(),"多个目标绑定同一外部活动"));ui.small(crate::localize::tr(ui.ctx(),"选择目标UUID，不按名称自动匹配；一次确认全部新动作。"));if !current{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"批量绑定来源已过期；取消后重新开始"));}
  if let Some(r)=&old{let s=&r.scenario;ui.small(format!("{} · SHA {:.12}",s.import.format,s.import.source_sha256));ui.small(crate::localize::tr(ui.ctx(),if s.space==MotionSpace::Design{"源设计模型"}else{"独立装配实例"}));
   egui::ComboBox::from_id_salt("r23b_task").selected_text(d.task_key.as_ref().and_then(|k|s.import.tasks.iter().find(|t|t.key==*k)).map(task_label).unwrap_or_else(||crate::localize::tr(ui.ctx(),"选择外部活动").into())).show_ui(ui,|ui|for t in &s.import.tasks{changed|=ui.selectable_value(&mut d.task_key,Some(t.key.clone()),task_label(t)).changed();});
   if let Some(t)=d.task_key.as_ref().and_then(|k|s.import.tasks.iter().find(|t|t.key==*k)){ui.small(format!("{} → {}",clock_label(t.start_second),clock_label(t.finish_second)));}
  }
  ui.horizontal_wrapped(|ui|for(mode,label)in [(ActionMode::Install,"安装完工显示"),(ActionMode::Remove,"拆除完工隐藏"),(ActionMode::Move,"相对路径移动")]{changed|=ui.selectable_value(&mut d.kind,mode,crate::localize::tr(ui.ctx(),label)).changed();});
  ui.label(format!("{}: {} / {}",crate::localize::tr(ui.ctx(),"已明确选择目标"),d.targets.len(),MAX_TARGETS));
  egui::ScrollArea::vertical().id_salt("r23b_targets").max_height(190.).show(ui,|ui|for e in &es{let mut pick=d.targets.contains(&e.id);let enabled=current&&(pick||d.targets.len()<MAX_TARGETS);if ui.add_enabled(enabled,egui::Checkbox::new(&mut pick,target_label(e))).on_hover_text(format!("{}\n{}",e.id,point_text(e.origin))).changed(){if pick{d.targets.insert(e.id);}else{d.targets.remove(&e.id);}changed=true;}});
  if d.kind==ActionMode::Move{ui.small(crate::localize::tr(ui.ctx(),"每个目标的原世界原点 + 同一相对位移路径；首点必须0,0,0 mm。"));let prior=d.relative_path.clone();waypoint_boxes(ui,&mut d.relative_path);changed|=prior!=d.relative_path;}
  if changed{self.motion4d_state.external.batch_binding=Some(d.clone());self.motion4d_state.external.preview=None;self.motion4d_state.external.error=None;}
  let ready=current&&d.task_key.is_some()&&(2..=MAX_TARGETS).contains(&d.targets.len());
  if crate::icons::action_button(ui,SwIcon::ProbeSensor,"预览批量活动绑定",ready,false).clicked(){let r=self.batch_candidate(&d).and_then(|s|self.make_motion_preview(s));self.external_error(r);}
  let valid=self.imported_preview_valid();if valid{if let Some(p)=self.motion4d_state.external.preview.as_ref(){let orig=old.as_ref().map_or(0,|r|r.scenario.actions.len());let new=&p.record.scenario.actions[orig..];ui.colored_label(SW_BLUE,format!("{}: {}",crate::localize::tr(ui.ctx(),"候选新动作"),new.len()));egui::ScrollArea::vertical().id_salt("r23b_preview").max_height(180.).show(ui,|ui|for a in new{let label=es.iter().find(|e|e.id==a.target_id).map(target_label).unwrap_or_else(||a.target_id.to_string());ui.label(label);if let ImportedMotionKind::TranslatePath{waypoints}=&a.kind{ui.small(format!("{} → {}",point_text(waypoints[0].origin),point_text(waypoints.last().unwrap().origin)));}else{ui.small(crate::localize::tr(ui.ctx(),action_label(&a.kind)));}});}}
  if crate::icons::action_button(ui,SwIcon::CheckOk,"确认批量活动绑定",valid,false).clicked(){let r=self.commit_motion();self.external_error(r);}
  if crate::icons::action_button(ui,SwIcon::ClearX,"取消批量活动绑定",true,false).clicked(){let u=&mut self.motion4d_state.external;u.batch_binding=None;u.preview=None;u.instant=d.prior_instant;u.error=None;self.playing_4d=false;}
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test]
 fn r23b_relative_path_requires_zero_origin_nonzero_motion_and_world_bounds(){
  let a=super::super::tests::fixture();let mut e=a.doc.entities[0].clone();assert!(relative_paths("0,1,0,0\n100,4000,0,0",&e).is_err());assert!(relative_paths("0,0,0,0\n100,0,0,0",&e).is_err());e.origin=FixedPoint3D::from_mm(1_000_000_000,0,0);assert!(relative_paths("0,0,0,0\n100,10000000000,0,0",&e).is_err());let p=relative_paths("0,0,0,0\n50,0,10,0\n100,0,0,0",&e).unwrap();assert_eq!(p[1].origin.y.to_decimal_mm(),dec!(10));assert_eq!(p[2].origin,e.origin);
 }
}
