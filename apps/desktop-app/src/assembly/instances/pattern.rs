//! Bounded instance replication. Only the independent layout is changed.
//! Linear translation can reuse verified box/layered geometry. A mirror is
//! supported only for a plain symmetric rectangular solid, across world Y.
use super::*;

#[derive(Clone,Copy,Debug,PartialEq,Eq,serde::Serialize)]
pub(super) enum PatternKind{Linear,MirrorY}
impl PatternKind{
 fn op(self)->Op{match self{Self::Linear=>Op::LinearPattern,Self::MirrorY=>Op::MirrorY}}
}
#[derive(Clone,Copy,Debug,serde::Serialize)]
enum Base{Design(Uuid),Occurrence(Uuid)}
#[derive(Clone,Debug,serde::Serialize)]
pub(super) struct PatternDraft{
 kind:PatternKind,base:Base,source:Uuid,origin:String,rev:u32,
 axis:usize,count:String,spacing:String,plane:String,
}
fn exact_len(text:&str)->Result<FixedLength,String>{
 let d=Decimal::from_str_exact(text.trim()).map_err(|_|"阵列间距或镜像平面须为精确十进制毫米")?;
 if d.abs()>dec!(1000000000){return Err("阵列间距或镜像平面超出±10^9 mm".into());}
 let x=FixedLength::from_decimal_mm(d).map_err(|e|e.to_string())?;
 if x.to_decimal_mm()!=d{return Err("坐标必须可精确表达为整数纳米".into());}
 Ok(x)
}
fn source(doc:&ProjectDocument,id:Uuid)->Result<&EngineeringEntity,String>{
 let mut matching=doc.entities.iter().filter(|e|e.id==id);
 let e=matching.next().ok_or("源构件不存在")?;
 if matching.next().is_some(){return Err("源构件ID重复，不能选择任一记录代替".into());}
 if e.locked_by.is_some(){return Err("源构件被锁定，不能建立新绑定".into());}
 source_valid(e)?;
 Ok(e)
}
fn supported(e:&EngineeringEntity,kind:PatternKind)->Result<(),String>{
 if kind==PatternKind::MirrorY{
  if !eng_constraints::is_plain_solid_box(e){return Err("镜像仅支持已验证实心长方体；洞口、非对称轮廓、圆管或网格不支持".into());}
 }else if spatial_pair(e,e).basis==SpatialBasis::BoundsOnly{
  return Err("线性阵列仅支持可核验长方体或水平层体；包络候选不生成新实例".into());
 }
 Ok(())
}
fn occurrence(e:&EngineeringEntity,rev:u32)->AssemblyOccurrence{
 AssemblyOccurrence{id:Uuid::new_v4(),name:format!("{} [Base]",e.name.chars().take(68).collect::<String>()),group:None,source_id:e.id,source_revision:rev,source_geometry_sha256:local_source_hash(e),local_origin:e.origin,fixed:false,suppressed:false,quarter_turns:0}
}
fn base(doc:&ProjectDocument,selection:Base,kind:PatternKind)->Result<(AssemblyOccurrence,EngineeringEntity,bool),String>{
 match selection{
  Base::Design(id)=>{
   let e=source(doc,id)?;
   supported(e,kind)?;
   let i=occurrence(e,doc.revision);let scene=materialize(&i,&doc.assembly_instances.layout,&doc.entities)?;
   Ok((i,scene,true))
  }
  Base::Occurrence(id)=>{
   let i=doc.assembly_instances.layout.instances.iter().find(|i|i.id==id).ok_or("请选择独立实例")?.clone();
   if i.fixed||i.suppressed{return Err("固定或抑制实例不能作为阵列/镜像基准".into());}
   source(doc,i.source_id)?;
   let scene=materialize(&i,&doc.assembly_instances.layout,&doc.entities)?;
   supported(&scene,kind)?;
   Ok((i,scene,false))
  }
 }
}
fn replicated(i:&AssemblyOccurrence,local:FixedPoint3D,n:usize,kind:PatternKind)->AssemblyOccurrence{
 // Copy only the explicitly bound source identity and placement, not another
 // instance identity, lock, commercial tag, mate or activity association.
 let suffix=if kind==PatternKind::Linear{format!(" [Array {n}]")}else{" [Mirror Y]".into()};
 AssemblyOccurrence{id:Uuid::new_v4(),name:format!("{}{}",i.name.chars().take(64).collect::<String>(),suffix),group:i.group,source_id:i.source_id,source_revision:i.source_revision,source_geometry_sha256:i.source_geometry_sha256.clone(),local_origin:local,fixed:false,suppressed:false,quarter_turns:i.quarter_turns}
}
pub(super) fn expand(doc:&ProjectDocument,d:&PatternDraft,l:&mut AssemblyLayout)->Result<(Uuid,Option<Uuid>),String>{
 if d.rev!=doc.revision||d.origin!=whole_signature(doc){return Err("阵列/镜像基准已过期；取消后重新选择".into());}
 let (i,scene,insert_base)=base(doc,d.base,d.kind)?;
 let mut additions=vec![];
 if insert_base{additions.push(i.clone());}
 let world=l.world_pose(&i)?;
 let parent=l.group_world(i.group)?;
 match d.kind{
  PatternKind::Linear=>{
   let count=d.count.trim().parse::<usize>().map_err(|_|"阵列总数须为2–20的整数")?;
   if !(2..=20).contains(&count){return Err("阵列总数须为2–20的整数".into());}
   if d.axis>2{return Err("阵列轴向无效".into());}
   let spacing=exact_len(&d.spacing)?;if spacing==FixedLength::ZERO{return Err("阵列有符号间距不得为零".into());}
   for n in 1..count{
    let mut delta=[FixedLength::ZERO;3];delta[d.axis]=spacing.checked_mul_int(n as i128).map_err(|e|e.to_string())?;
    let at=world.translate(delta[0],delta[1],delta[2]).map_err(|e|e.to_string())?;
    let local=at.relative_to(&parent).map_err(|e|e.to_string())?;
    additions.push(replicated(&i,local,n+1,d.kind));
   }
  }
  PatternKind::MirrorY=>{
   // Reflection of a symmetric axis-aligned rectangular solid is congruent.
   // No attempt to mirror handed/asymmetric CAD geometry. Minimum Y anchor:
   // y' = 2*plane - (world_y + world_width).
   let plane=exact_len(&d.plane)?;
   let y=plane.checked_mul_int(2).and_then(|v|v.checked_sub(world.y)).and_then(|v|v.checked_sub(scene.dims.width)).map_err(|e|e.to_string())?;
   let at=FixedPoint3D{x:world.x,y,z:world.z};let local=at.relative_to(&parent).map_err(|e|e.to_string())?;
   additions.push(replicated(&i,local,2,d.kind));
  }
 }
 if l.instances.len()+additions.len()>512{return Err("超过本阶段512组/512实例/1024配合边界".into());}
 let selected=additions.last().ok_or("布局无变化")?.id;
 l.instances.extend(additions);
 Ok((selected,i.group))
}
pub(super) fn matches_op(d:&PatternDraft,op:&Op)->bool{matches!((d.kind,op),(PatternKind::Linear,Op::LinearPattern)|(PatternKind::MirrorY,Op::MirrorY))}
pub(super) fn preview_details(ui:&mut Ui,d:&PatternDraft,p:&Plan){
 match d.kind{
  PatternKind::Linear=>{
   ui.label(format!("{}: {} · {}",crate::localize::tr(ui.ctx(),"总数（含基准）"),d.count.trim(),["X","Y","Z"].get(d.axis).unwrap_or(&"?")));
   ui.label(format!("{}: {} mm",crate::localize::tr(ui.ctx(),"有符号间距 mm"),d.spacing.trim()));
  }
  PatternKind::MirrorY=>{ui.label(format!("{}: {}",crate::localize::tr(ui.ctx(),"世界 Y 平面 mm"),d.plane.trim()));}
 }
 ui.small(crate::localize::tr(ui.ctx(),"独立UUID · 不继承PBS/CBS或施工身份 · 不计项目BOQ"));
 let new=p.after.rows.iter().filter(|r|!p.before.rows.iter().any(|b|b.id==r.id)).collect::<Vec<_>>();
 for row in new.iter().take(6){
  ui.small(format!("ID {:.8} · {}",row.id.to_string(),row.world.map(coords_text).unwrap_or_else(||"—".into())));
 }
 if new.len()>6{ui.small(crate::localize::tr_message(ui.ctx(),format!("另有 {} 个新实例",new.len()-6)));}
}
pub(super) fn audit_action(d:&PatternDraft)->String{
 match d.kind{
  PatternKind::Linear=>format!("R03 linear instance array | base {:?} | axis {} | total {} | spacing {} mm",d.base,["X","Y","Z"].get(d.axis).unwrap_or(&"?"),d.count.trim(),d.spacing.trim()),
  PatternKind::MirrorY=>format!("R03 symmetric-box instance mirror | base {:?} | world Y={} mm",d.base,d.plane.trim())
 }
}

impl EngCraftDesktopApp{
 pub(crate) fn begin_instance_pattern(&mut self,mirror:bool){
  if self.instance_has_pending_preview()||!self.collaboration_pending().is_empty(){self.notify("请先确认或取消其他工作候选",true);return;}
  if self.active_module!=ModuleId::Assembly{self.notify("阵列/镜像仅在装配模块执行",true);return;}
  let selection=if self.instance_mode(){self.assembly_state.instances.selected.map(Base::Occurrence)}else{self.selected_id.map(Base::Design)};
  let Some(selection)=selection else{self.notify("请选择源构件或独立实例",true);return;};
  let kind=if mirror{PatternKind::MirrorY}else{PatternKind::Linear};
  let (i,_,_)=match base(&self.doc,selection,kind){Ok(v)=>v,Err(e)=>{self.notify(e.clone(),true);self.assembly_state.instances.error=Some(e);return;}};
  let s=&mut self.assembly_state.instances;
  s.pattern=Some(PatternDraft{kind,base:selection,source:i.source_id,origin:whole_signature(&self.doc),rev:self.doc.revision,axis:0,count:String::new(),spacing:String::new(),plane:String::new()});
  s.error=None;s.mode=true;if matches!(selection,Base::Design(_)){s.selected=None;}self.selected_id=None;self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;self.drawer_open=false;self.sidebar.pages[5]=15;self.vp.fit_next=true;self.vp.context_menu_entity=None;
 }
 pub(crate) fn instance_pattern_pending(&self)->bool{self.assembly_state.instances.pattern.is_some()}
 pub(super) fn cancel_instance_pattern(&mut self){
  let s=&mut self.assembly_state.instances;s.pattern=None;s.plan=None;s.error=None;self.vp.fit_next=true;self.sidebar.pages[5]=11;
 }
 pub(super) fn pattern_panel(&mut self,ui:&mut Ui)->Option<Op>{
  let mut requested=None;let mut cancel=false;
  if let Some(d)=self.assembly_state.instances.pattern.as_mut(){
   let title=if d.kind==PatternKind::Linear{"独立实例线性阵列"}else{"对称长方体镜像"};
   ui.strong(crate::localize::tr(ui.ctx(),title));
   if let Some(e)=self.doc.entities.iter().find(|e|e.id==d.source){ui.label(&e.name);ui.small(format!("SHA {:.12}",local_source_hash(e)));}
   ui.small(crate::localize::tr(ui.ctx(),match d.base{Base::Design(_)=>"设计源位置作为首个独立实例；源CAD与工程量不变。",Base::Occurrence(_)=>"复用选中实例位姿；不复制配合、锁或施工绑定。"}));
   if d.kind==PatternKind::Linear{
    ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"世界轴"));for (n,l) in ["X","Y","Z"].iter().enumerate(){ui.selectable_value(&mut d.axis,n,*l);}});
    Self::inst_field(ui,"总数（含基准）",&mut d.count);
    Self::inst_field(ui,"有符号间距 mm",&mut d.spacing);
    ui.small(crate::localize::tr(ui.ctx(),"2–20个；外包最小点间距，非净间隙。"));
   }else{
    Self::inst_field(ui,"世界 Y 平面 mm",&mut d.plane);
    ui.small(crate::localize::tr(ui.ctx(),"仅对称实心长方体；非通用实体镜像。"));
   }
   ui.small(crate::localize::tr(ui.ctx(),"独立UUID · 不继承PBS/CBS或施工身份 · 不计项目BOQ"));
   ui.horizontal_wrapped(|ui|{
    if crate::icons::action_button(ui,crate::icons::SwIcon::SearchGlass,"预览阵列/镜像",true,false).clicked(){requested=Some(d.kind.op());}
    if crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消阵列/镜像",true,false).clicked(){cancel=true;}
   });
  }else{
   ui.small(crate::localize::tr(ui.ctx(),"选中独立实例，再选择线性阵列或镜像。"));
   if crate::icons::action_button(ui,crate::icons::SwIcon::LinearPattern,"线性阵列",true,false).clicked(){self.begin_instance_pattern(false);}
   if crate::icons::action_button(ui,crate::icons::SwIcon::MirrorFeature,"镜像零件",true,false).clicked(){self.begin_instance_pattern(true);}
  }
  if cancel{self.cancel_instance_pattern();}
  requested
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::compact_ui_tests::{click,full_click};
 use super::super::tests::capture;
 fn fixture()->EngCraftDesktopApp{
  let mut a=EngCraftDesktopApp::blank();
  let src=seed::build_seed_project();
  let mut e=src.entities.iter().find(|e|e.category==EntityCategory::BimSlab&&e.classification.is_classified()).unwrap().clone();
  e.id=Uuid::new_v4();e.name="合成2m³源构件".into();e.dims=ExactDimension3D::from_mm(2000,1000,1000);e.origin=FixedPoint3D::from_mm(10000,2000,0);
  e.cylinder=None;e.openings.clear();e.property_overrides.clear();e.param_bindings=Default::default();e.locked_by=None;
  // Source commercial/feature and program identity must not be inherited.
  e.property_overrides.insert("cad.feature_id".into(),"Original-F".into());
  e.property_overrides.insert("pricing.source_id".into(),"Original-Price".into());
  e.time.start_day=7;e.time.end_day=42;e.time.predecessors=vec![Uuid::new_v4()];e.time.phase_label="Original activity".into();
  a.doc.entities=vec![e];a.doc.property_library=src.property_library;a.recompute_all();a.switch_module(ModuleId::Assembly);a.selected_id=Some(a.doc.entities[0].id);a
 }
 fn input(a:&mut EngCraftDesktopApp,axis:usize,count:&str,pitch:&str){
  let d=a.assembly_state.instances.pattern.as_mut().unwrap();d.axis=axis;d.count=count.into();d.spacing=pitch.into();
 }
 fn click_ribbon(a:&mut EngCraftDesktopApp,ctx:&egui::Context,label:&str){full_click(a,ctx,label);}
 #[test]
 fn r03_real_ribbon_linear_cancel_confirm_and_reopen(){
  let mut a=fixture();let source=a.doc.entities[0].clone();assert!(source.classification.is_classified());let qto=serde_json::to_value(&a.qto).unwrap();
  let old=serde_json::to_value(&a.doc.assembly_instances).unwrap();let book=serde_json::to_value(&a.doc.imported_motion).unwrap();let oldrev=a.doc.revision;
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);a.ui_lang=UiLang::EnUs;
  click_ribbon(&mut a,&ctx,"Linear pattern");assert!(a.instance_pattern_pending());assert!(a.instance_mode());assert_eq!(a.sidebar.pages[5],15);
  assert_eq!(a.doc.revision,oldrev);assert_eq!(serde_json::to_value(&a.doc.assembly_instances).unwrap(),old);
  input(&mut a,0,"3","3000");click(&mut a,"Preview array/mirror");
  let p=a.assembly_state.instances.plan.as_ref().unwrap();
  assert!(p.blockers.is_empty(),"{:?}",p.blockers);assert_eq!(p.after.resolved,3);assert_eq!(p.after.instance_known_volume_m3,dec!(6));assert_eq!(p.after.source_known_volume_m3,dec!(2));assert_eq!(p.after.clashes.len(),0);
  assert_eq!(p.after.rows.iter().map(|r|r.world.unwrap().x.to_decimal_mm()).collect::<Vec<_>>(),vec![dec!(10000),dec!(13000),dec!(16000)]);
  assert_eq!(a.doc.entities,vec![source.clone()]);assert_eq!(serde_json::to_value(&a.qto).unwrap(),qto);
  capture(&mut a,"R03_en_array_preview");click(&mut a,"Cancel instance preview");assert!(!a.instance_has_pending_preview());assert_eq!(a.doc.revision,oldrev);assert_eq!(serde_json::to_value(&a.doc.assembly_instances).unwrap(),old);
  // Return to the actual design-space ribbon, reselect the design source, and commit.
  click_ribbon(&mut a,&ctx,"Source components");assert!(!a.instance_mode());a.selected_id=Some(source.id);
  click_ribbon(&mut a,&ctx,"Linear pattern");input(&mut a,0,"3","3000");click(&mut a,"Preview array/mirror");click(&mut a,"Confirm instance transaction");
  assert!(!a.instance_has_pending_preview());assert_eq!(a.doc.revision,oldrev+1);assert_eq!(a.doc.assembly_instances.revision,1);assert_eq!(a.doc.assembly_instances.audit.len(),1);
  let rows=&a.doc.assembly_instances.layout.instances;let ids=rows.iter().map(|i|i.id).collect::<BTreeSet<_>>();
  assert_eq!(ids.len(),3);assert!(!ids.contains(&source.id));assert!(rows.iter().all(|i|i.source_id==source.id&&!i.fixed&&!i.suppressed&&i.source_geometry_sha256==local_source_hash(&source)));
  assert!(a.doc.assembly_instances.layout.mates.is_empty());assert_eq!(a.doc.entities,vec![source.clone()]);assert_eq!(serde_json::to_value(&a.qto).unwrap(),qto);assert_eq!(serde_json::to_value(&a.doc.imported_motion).unwrap(),book);
  let scene=a.instance_scene_for_motion().unwrap();assert_eq!(scene.len(),3);assert!(scene.iter().all(|e|e.classification==TagClassification::Draft&&e.locked_by.is_none()&&e.property_id.is_none()&&e.time.predecessors.is_empty()&&e.time.phase_label!="Original activity"&&!e.property_overrides.contains_key("cad.feature_id")&&!e.property_overrides.contains_key("pricing.source_id")&&e.property_overrides.get("assembly.scene_occurrence").is_some_and(|v|v=="true")));assert!(a.instance_scene().unwrap().iter().all(|e|e.color_hex==source.color_hex));
  assert!(a.doc.assembly_instances.audit[0].action.contains("spacing 3000 mm"));assert!(validate_audit(&a.doc.assembly_instances).is_ok());
  a.ui_lang=UiLang::ZhCn;click(&mut a,"碰撞与计量");capture(&mut a,"R03_zh_array_committed");
  let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);
  assert_eq!(a.doc.assembly_instances,b.doc.assembly_instances);assert_eq!(b.doc.entities,vec![source]);assert_eq!(serde_json::to_value(&b.qto).unwrap(),qto);assert_eq!(b.current_instance_report().instance_known_volume_m3,dec!(6));assert!(validate_audit(&b.doc.assembly_instances).is_ok());
 }
 #[test]
 fn r03_actual_instance_mirror_exact_plane_preserve_source_and_reject_asymmetry(){
  let mut a=fixture();let original=a.doc.entities[0].clone();let q=serde_json::to_value(&a.qto).unwrap();a.ui_lang=UiLang::ZhCn;
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);
  // Real design-space Ribbon Mirror opens its own scoped draft; no mutation.
  click_ribbon(&mut a,&ctx,"镜像零件");assert!(a.instance_pattern_pending());
  a.assembly_state.instances.pattern.as_mut().unwrap().plane="5000".into();click(&mut a,"预览阵列/镜像");
  let p=a.assembly_state.instances.plan.as_ref().unwrap();assert!(p.blockers.is_empty());assert_eq!(p.after.resolved,2);assert_eq!(p.after.instance_known_volume_m3,dec!(4));
  assert_eq!(p.after.rows.iter().map(|i|i.world.unwrap().y.to_decimal_mm()).collect::<Vec<_>>(),vec![dec!(2000),dec!(7000)]);
  capture(&mut a,"R03_zh_mirror_preview");click(&mut a,"确认实例事务");assert_eq!(a.doc.entities,vec![original]);assert_eq!(serde_json::to_value(&a.qto).unwrap(),q);
  // Existing occurrence path in the independent-space ribbon. Use the mirror
  // occurrence (at y=7000) and reflect about y=10000: new y=12000.
  a.ui_lang=UiLang::EnUs;click_ribbon(&mut a,&ctx,"Mirror parts");assert!(a.instance_pattern_pending());
  a.assembly_state.instances.pattern.as_mut().unwrap().plane="10000".into();click(&mut a,"Preview array/mirror");
  let p=a.assembly_state.instances.plan.as_ref().unwrap();assert_eq!(p.after.resolved,3);assert_eq!(p.after.rows.last().unwrap().world.unwrap().y.to_decimal_mm(),dec!(12000));assert!(p.blockers.is_empty());
  capture(&mut a,"R03_en_mirror_occurrence_preview");click(&mut a,"Cancel instance preview");assert_eq!(a.doc.assembly_instances.layout.instances.len(),2);
  // A verified body with original hole metadata is not a symmetric plain box.
  let mut b=fixture();b.doc.entities[0].openings.push(eng_core::ExactOpening{orientation:Some(eng_core::OpeningOrientation::SlabXyThroughZ),id:"hole".into(),label:"Asymmetric hole".into(),width:FixedLength::from_mm(200),height:FixedLength::from_mm(200),offset_x:FixedLength::from_mm(100),sill_height:FixedLength::from_mm(100)});
  b.refresh_document();b.begin_instance_pattern(true);assert!(!b.instance_pattern_pending());assert!(b.doc.assembly_instances.is_empty());assert!(b.assembly_state.instances.error.as_ref().is_some_and(|s|s.contains("镜像")||s.contains("源几何")));
 }
 #[test]
 fn r03_conflict_locked_stale_and_invalid_parameters_never_commit(){
  let mut a=fixture();let source=a.doc.entities[0].clone();let oldrev=a.doc.revision;let oldq=serde_json::to_value(&a.qto).unwrap();
  a.begin_instance_pattern(false);input(&mut a,0,"1","3000");click(&mut a,"预览阵列/镜像");assert!(a.assembly_state.instances.plan.is_none());assert!(a.instance_pattern_pending());
  input(&mut a,0,"2","0");click(&mut a,"预览阵列/镜像");assert!(a.assembly_state.instances.plan.is_none());
  input(&mut a,0,"2","1000");click(&mut a,"预览阵列/镜像");let p=a.assembly_state.instances.plan.as_ref().unwrap();assert_eq!(p.after.clashes.len(),1);assert_eq!(p.after.clashes[0].overlap_volume_m3,dec!(1));assert!(!p.blockers.is_empty());assert!(a.instance_scene().unwrap().iter().all(|e|e.color_hex=="#dc2626"));capture(&mut a,"R03_zh_conflict_blocked");assert!(a.commit_instance().is_err());assert!(a.instance_pattern_pending());assert_eq!(a.doc.revision,oldrev);assert!(a.doc.assembly_instances.is_empty());click(&mut a,"取消实例预览");
  a.assembly_state.instances.mode=false;a.selected_id=Some(source.id);a.doc.entities[0].locked_by=Some("Reviewer".into());a.begin_instance_pattern(false);assert!(!a.instance_has_pending_preview());assert!(a.doc.assembly_instances.is_empty());a.doc.entities[0].locked_by=None;
  a.begin_instance_pattern(false);input(&mut a,0,"2","3000");click(&mut a,"预览阵列/镜像");
  a.doc.entities[0].dims.length=FixedLength::from_mm(2200);assert!(!a.instance_plan_current());assert!(a.commit_instance().is_err());assert!(a.doc.assembly_instances.is_empty());capture(&mut a,"R03_zh_stale_blocked");click(&mut a,"取消实例预览");
  a.doc.entities[0]=source.clone();a.refresh_document();assert_eq!(serde_json::to_value(&a.qto).unwrap(),oldq);
  a.assembly_state.instances.mode=false;a.selected_id=Some(source.id);a.begin_instance_pattern(false);input(&mut a,2,"2","-3000");click(&mut a,"预览阵列/镜像");let p=a.assembly_state.instances.plan.as_ref().unwrap();assert!(p.blockers.is_empty());assert_eq!(p.after.rows[1].world.unwrap().z.to_decimal_mm(),dec!(-3000));click(&mut a,"确认实例事务");assert_eq!(a.doc.assembly_instances.layout.instances.len(),2);
 }
 #[test]
 fn r03_fixed_suppressed_pending_and_reference_envelope_reject(){
  let mut a=fixture();a.begin_instance_pattern(false);input(&mut a,0,"2","3000");click(&mut a,"预览阵列/镜像");click(&mut a,"确认实例事务");
  // Fix the selected real instance through its existing transaction.
  click(&mut a,"实例与位姿");click(&mut a,"预览固定/解固");click(&mut a,"确认实例事务");assert!(a.doc.assembly_instances.layout.instances.last().unwrap().fixed);
  a.begin_instance_pattern(false);assert!(!a.instance_pattern_pending());
  let mut b=fixture();b.preview_vo_baseline();assert!(b.vo_has_pending());b.begin_instance_pattern(false);assert!(b.vo_has_pending());assert!(!b.instance_pattern_pending());
  let mut c=fixture();c.doc.entities[0].assembly_group="OBJ".into();c.begin_instance_pattern(false);assert!(!c.instance_pattern_pending());assert!(c.doc.assembly_instances.is_empty());
  c.doc.entities[0].assembly_group="Native".into();c.doc.entities[0].category=EntityCategory::MepEquipment;c.begin_instance_pattern(false);assert!(!c.instance_pattern_pending());assert!(c.doc.assembly_instances.is_empty());
 }
 #[test]
 fn r03_real_layered_array_preserves_opening_and_rotated_group_mirror(){
  let mut a=fixture();let e=&mut a.doc.entities[0];e.category=EntityCategory::SketchExtrusion;e.dims=ExactDimension3D::from_mm(1000,600,100);
  e.property_overrides.insert("engcraft.profile.v1".into(),r#"[{"lo":0,"hi":100,"area":[{"exterior":[{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":600},{"x":0,"y":600},{"x":0,"y":0}],"interiors":[[{"x":100,"y":100},{"x":100,"y":300},{"x":300,"y":300},{"x":300,"y":100},{"x":100,"y":100}]]}]}]"#.into());
  e.property_overrides.insert("cad.volume_m3".into(),"0.056".into());a.refresh_document();let source=a.doc.entities[0].clone();
  a.begin_instance_pattern(false);input(&mut a,0,"2","2000");click(&mut a,"预览阵列/镜像");let p=a.assembly_state.instances.plan.as_ref().unwrap();
  assert!(p.blockers.is_empty(),"{:?}",p.blockers);assert_eq!(p.after.source_known_volume_m3,dec!(0.056));assert_eq!(p.after.instance_known_volume_m3,dec!(0.112));
  assert!(p.after.entities.iter().all(|e|spatial_pair(e,e).basis==SpatialBasis::LayeredPolygon&&e.property_overrides["engcraft.profile.v1"]==source.property_overrides["engcraft.profile.v1"]));
  click(&mut a,"确认实例事务");assert_eq!(a.doc.entities,vec![source]);a.begin_instance_pattern(true);assert!(!a.instance_pattern_pending());

  let mut b=fixture();b.assembly_state.instances.mode=true;b.selected_id=None;let source=b.doc.entities[0].id;
  let u=&mut b.assembly_state.instances;u.source=Some(source);u.name="Group test".into();u.coords=["0".into(),"1000".into(),"0".into()];
  click(&mut b,"实例与位姿");click(&mut b,"预览新组");click(&mut b,"确认实例事务");let group=b.assembly_state.instances.group.unwrap();
  let u=&mut b.assembly_state.instances;u.source=Some(source);u.name="Rotated member".into();u.coords=["1000".into(),"2000".into(),"0".into()];
  click(&mut b,"预览插入实例");click(&mut b,"确认实例事务");b.assembly_state.instances.turns=1;
  click(&mut b,"预览旋转实例");click(&mut b,"确认实例事务");
  let old=b.doc.assembly_instances.layout.instances[0].clone();assert_eq!(old.group,Some(group));assert_eq!(old.quarter_turns,1);
  // world Y=3000, rotated width=2000, plane=10000: new Y=15000;
  // same translated group means local Y=14000.
  b.begin_instance_pattern(true);b.assembly_state.instances.pattern.as_mut().unwrap().plane="10000".into();click(&mut b,"预览阵列/镜像");
  let p=b.assembly_state.instances.plan.as_ref().unwrap();assert!(p.blockers.is_empty(),"{:?}",p.blockers);
  assert_eq!(p.after.rows[1].world.unwrap().y.to_decimal_mm(),dec!(15000));assert_eq!(p.after.rows[1].local.y.to_decimal_mm(),dec!(14000));assert_eq!(p.after.rows[1].quarter_turns,1);assert_eq!(p.after.rows[1].group,Some(group));
  click(&mut b,"确认实例事务");assert_eq!(b.doc.assembly_instances.layout.instances[0],old);let published=b.doc.assembly_instances.layout.clone();
  b.instance_history(false);assert_eq!(b.doc.assembly_instances.layout.instances.len(),1);b.instance_history(true);assert_eq!(b.doc.assembly_instances.layout,published);assert!(validate_audit(&b.doc.assembly_instances).is_ok());
 }

}
