//! Explicit new geometry; no implicit upgrade or guessed historical thickness.
use super::*;
use eng_bim::BoxGirderSpec;
#[derive(Default)]
pub(super) struct BoxGirderUi{pub(super) open:bool,dims:[String;4],evidence:String,error:Option<String>}
impl BoxGirderUi{
 fn new()->Self{Self{open:true,dims:["14000".into(),"3200".into(),"1800".into(),String::new()],evidence:String::new(),error:None}}
 fn spec(&self)->Result<BoxGirderSpec,String>{
  let mut v=[0i64;4];for(i,s)in self.dims.iter().enumerate(){v[i]=s.trim().parse().map_err(|_|"箱梁尺寸和壁厚必须为明确整数mm / Enter explicit integer mm dimensions and thickness")?;}
  let spec=BoxGirderSpec{version:1,length_mm:v[0],width_mm:v[1],height_mm:v[2],wall_mm:v[3],axis:"X".into(),ends:"open_no_end_plates".into(),evidence:self.evidence.trim().into()};spec.validate()?;Ok(spec)
 }
}
impl EngCraftDesktopApp{
 pub(super) fn box_girder_pending(&self)->bool{self.box_girder.open}
 pub(super) fn open_box_girder(&mut self){
  if self.box_girder.open{return;}
  if !self.collaboration_pending().is_empty(){self.notify("请先确认或取消当前工作候选",true);return;}
  self.box_girder=BoxGirderUi::new();
 }
 pub(super) fn box_girder_window(&mut self,ctx:&egui::Context){
  if !self.box_girder.open{return;}
  let en=self.ui_lang==UiLang::EnUs;let mut open=true;let mut preview=false;let mut cancel=false;
  let spec=self.box_girder.spec();let other_pending=self.collaboration_pending().iter().any(|r|*r!="箱梁参数草稿");
  egui::Window::new(if en{"New hollow rectangular box girder"}else{"新建矩形空心箱梁"}).id(egui::Id::new("r14a-box-girder")).open(&mut open).collapsible(false).resizable(false).show(ctx,|ui|{
   ui.strong(if en{"World X axis · open at both ends · uniform wall"}else{"世界X轴 · 两端开口 · 四壁等厚"});
   ui.small(if en{"No end plates, diaphragms, prestress or bearing design. Default outer dimensions are editable examples; thickness has no default. Origin: (1000,3400,4800) mm."}else{"不含端板、横隔板、预应力或承载设计。外尺寸仅为可改示例；壁厚无默认值。放置原点 (1000,3400,4800) mm。"});
   egui::Grid::new("box-girder-inputs").show(ui,|ui|{for (i,label) in (if en{["Length X (mm)","Outer width Y (mm)","Outer height Z (mm)","Wall t (mm)"]}else{["长度 X (mm)","外宽 Y (mm)","外高 Z (mm)","壁厚 t (mm)"]}).iter().enumerate(){ui.label(*label);ui.add(egui::TextEdit::singleline(&mut self.box_girder.dims[i]).desired_width(120.));ui.end_row();}});
   ui.label(if en{"Section / dimensional evidence (required)"}else{"截面尺寸依据（必填）"});ui.add(egui::TextEdit::multiline(&mut self.box_girder.evidence).desired_rows(2));
   if let Ok(s)=&spec{ui.label(format!("{} = {} m²",if en{"Net material section"}else{"材料净截面积"},s.section_m2()));ui.label(format!("{} = {} m³",if en{"Net material volume"}else{"材料净体积"},s.volume_m3()));ui.small(if en{"Mass and commercial quantities remain pending until material and PBS/CBS classification are reviewed."}else{"质量及商业量待04材料、PBS/CBS分类复核。"});}
   else if let Err(e)=&spec{ui.colored_label(SW_ERR,e);}
   if other_pending{ui.colored_label(SW_ERR,if en{"Resolve the other pending candidate first."}else{"请先处理其他候选。"});}
   if let Some(e)=&self.box_girder.error{ui.colored_label(SW_ERR,e);}
   ui.horizontal(|ui|{preview=crate::icons::action_button(ui,SwIcon::SearchGlass,"预览真实箱梁",spec.is_ok()&&!other_pending,false).clicked();cancel=crate::icons::action_button(ui,SwIcon::ClearX,"取消箱梁参数",true,false).clicked();});
  });
  if !open||cancel{self.box_girder=Default::default();return;}
  if preview{if let Ok(s)=spec{
    let mut e=EngineeringEntity{id:Uuid::new_v4(),name:"Open-ended rectangular box girder".into(),assembly_group:"Bridge-Super".into(),storey:"L01".into(),category:EntityCategory::BimBeam,origin:FixedPoint3D::from_mm(1000,3400,4800),dims:s.dims(),cylinder:None,openings:vec![],param_bindings:Default::default(),classification:TagClassification::Draft,property_id:None,property_overrides:Default::default(),time:Default::default(),locked_by:None,color_hex:"#475569".into()};
    let result=s.apply_new(&mut e).and_then(|_|eng_qto::measurement_trace(&e).map(|_|()));
    match result{Ok(())=>{self.stage("矩形空心箱梁候选 / Hollow box girder candidate".into(),vec![e]);if self.proposal_has_pending(){self.box_girder=Default::default();}else{self.box_girder.error=Some("候选未建立；原工程未改变 / Candidate not staged".into());}},Err(err)=>self.box_girder.error=Some(err)}
  }}
 }
}
#[cfg(test)]
pub(crate) fn fixture()->EngineeringEntity{
 let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::from_u128(1401);e.name="Synthetic open box girder".into();e.assembly_group="Bridge-Super".into();e.category=EntityCategory::BimBeam;e.origin=FixedPoint3D::from_mm(1000,3400,4800);e.cylinder=None;e.openings.clear();e.property_overrides.clear();e.param_bindings=Default::default();e.locked_by=None;e.property_id=None;e.classification=TagClassification::Draft;e.time=Default::default();
 BoxGirderSpec{version:1,length_mm:14000,width_mm:3200,height_mm:1800,wall_mm:200,axis:"X".into(),ends:"open_no_end_plates".into(),evidence:"Synthetic test dimensions, not project design".into()}.apply_new(&mut e).unwrap();e
}
#[cfg(test)]
mod tests{
 use super::*;use crate::compact_ui_tests::{stable_dialog_click as click,capture};
 #[test]
 fn r14a_actual_box_form_preview_cancel_confirm_qto_and_reopen(){
  let mut a=EngCraftDesktopApp::blank();a.active_industry=IndustrySector::Bridge;let ctx=egui::Context::default();install_solidworks_theme(&ctx);let before=serde_json::to_value(&a.doc).unwrap();
  click(&mut a,&ctx,"行业库");click(&mut a,&ctx,"新建矩形空心箱梁");assert!(a.box_girder_pending());assert!(a.box_girder.dims[3].is_empty());capture(&mut a,"R14A_zh_missing_thickness");click(&mut a,&ctx,"预览真实箱梁");assert!(a.box_girder_pending()&&!a.proposal_has_pending());
  a.box_girder.dims[3]="900".into();a.box_girder.evidence="Synthetic test only".into();click(&mut a,&ctx,"预览真实箱梁");assert!(a.box_girder_pending()&&!a.proposal_has_pending());assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
  a.box_girder.dims[3]="200".into();let s=a.box_girder.spec().unwrap();assert_eq!(s.section_m2(),dec!(1.84));assert_eq!(s.volume_m3(),dec!(25.76));assert_eq!(s.surface_m2(),dec!(261.28));capture(&mut a,"R14A_zh_dimensions");a.ui_lang=UiLang::EnUs;capture(&mut a,"R14A_en_dimensions");click(&mut a,&ctx,"预览真实箱梁");assert!(!a.box_girder_pending()&&a.proposal_has_pending());assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);capture(&mut a,"R14A_en_preview");click(&mut a,&ctx,"取消");assert!(!a.proposal_has_pending());assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
  click(&mut a,&ctx,"行业库");click(&mut a,&ctx,"新建矩形空心箱梁");a.box_girder.dims[3]="200".into();a.box_girder.evidence="Synthetic profile X open ends, 200 mm walls".into();click(&mut a,&ctx,"预览真实箱梁");assert!(a.proposal_has_pending());click(&mut a,&ctx,"确认添加");assert_eq!(a.doc.entities.len(),1);assert!(!a.proposal_has_pending());let id=a.doc.entities[0].id;let hash=eng_bundle::model_geometry_sha256(&a.doc.entities[0]);assert!(a.qto.lines.is_empty());assert_eq!(eng_qto::measurement_trace(&a.doc.entities[0]).unwrap().physical_net_volume_m3,Some(dec!(25.76)));assert!(a.doc.entities[0].property_id.is_none());
  a.vp.orient([1,0,0]);a.vp.fit_next=true;capture(&mut a,"R14A_en_hollow_end");a.ui_lang=UiLang::ZhCn;capture(&mut a,"R14A_zh_hollow_end");
  // Existing real material/paired-classification transactions establish mass and commercial quantity.
  a.switch_module(ModuleId::Props);a.assign_material(id,"mat-concrete-c35".into());assert!(a.manager.rules.is_some(),"{:?}",a.status_toast);click(&mut a,&ctx,"确认批配");assert_eq!(a.doc.entities[0].property_id.as_deref(),Some("mat-concrete-c35"));
  a.selected_tpl_idx=default_paired_templates().iter().position(|t|t.id=="tpl-bridge");a.preview_current_classification();click(&mut a,&ctx,"确认批配");assert!(a.doc.entities[0].classification.is_classified());assert_eq!(a.qto.lines.len(),1);let density=a.doc.property_library.get("mat-concrete-c35").unwrap().physical.density_kg_m3;assert_eq!(a.qto.lines[0].raw_quantity,dec!(25.76));assert_eq!(a.qto.total_mass_kg,dec!(25.76)*density);assert_eq!(eng_bundle::model_geometry_sha256(&a.doc.entities[0]),hash);a.switch_module(ModuleId::Qto);capture(&mut a,"R14A_zh_qto");a.ui_lang=UiLang::EnUs;capture(&mut a,"R14A_en_qto");
  let e=a.doc.entities[0].clone();let pack=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,d)=unpack_ecp_bundle(&pack).unwrap();assert_eq!(d.entities[0],e);a.replace_document(d);assert_eq!(a.qto.total_mass_kg,dec!(25.76)*density);assert_eq!(eng_bundle::model_geometry_sha256(&a.doc.entities[0]),hash);
  // No solid-beam or solid-section VE substitution, even if a steel material is bound.
  let mut beam=e.clone();beam.property_id=Some("mat-steel-s355".into());let req=eng_sim::SimulationRequest{entity_id:id,domain:SimulationDomain::PhysicalStructural,load_param:dec!(1),secondary_param:dec!(250),structural_load_kind:Default::default(),structural_point_kn:Decimal::ZERO,structural_screen_factor:dec!(1.5),plate:None};assert!(eng_sim::run_case(&beam,&a.doc.property_library,&req,eng_sim::Support::Simple,false,10).unwrap_err().contains("box girder"));assert!(eng_phase4::screening_variant(&beam,"mat-steel-s355",dec!(1800)).is_err());
  // Independent geometric evidence; cavity obstacle clear, web intersection true.
  let mut obstacle=fixture();obstacle.id=Uuid::new_v4();obstacle.name="cavity obstacle".into();obstacle.assembly_group="Test".into();obstacle.category=EntityCategory::BimColumn;obstacle.property_overrides.clear();obstacle.origin=FixedPoint3D::from_mm(2000,3800,5200);obstacle.dims=ExactDimension3D::from_mm(1000,100,100);let pair=eng_constraints::spatial_pair(&e,&obstacle);assert_eq!(pair.basis,eng_constraints::SpatialBasis::LayeredPolygon);assert_eq!(pair.overlap_volume_m3,Decimal::ZERO);obstacle.origin.y=FixedLength::from_mm(3400);assert_eq!(eng_constraints::spatial_pair(&e,&obstacle).overlap_volume_m3,dec!(0.01));
  let mut stale=e.clone();stale.dims.height=FixedLength::from_mm(1900);assert!(eng_qto::measurement_trace(&stale).is_err());assert!(eng_interop::validate_solid_export(&[stale]).is_err());assert!(crate::cad::quarter_turn_instance_shape(&e,1).is_err());
  let mut old=e.clone();old.property_overrides.clear();old.name="Prestressed Box Girder #99".into();assert!(eng_bim::legacy_box_girder(&old));assert!(eng_qto::measurement_trace(&old).is_err());let q=eng_qto::run_qto(&[old.clone()],&a.doc.property_library);assert!(q.lines.is_empty());assert_eq!(q.geometry_issues.len(),1);assert!(eng_interop::validate_solid_export(&[old.clone()]).is_err());assert!(eng_sim::run_case(&old,&a.doc.property_library,&req,eng_sim::Support::Simple,false,10).is_err());
  a.doc.entities=vec![old.clone()];a.recompute_all();a.switch_module(ModuleId::Qto);a.ui_lang=UiLang::ZhCn;capture(&mut a,"R14A_zh_legacy_pending");let pack=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,d)=unpack_ecp_bundle(&pack).unwrap();assert_eq!(d.entities[0],old);assert!(eng_bim::legacy_box_girder(&d.entities[0]));
 }
}
