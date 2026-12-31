//! R17H: independent NRM2 BBS/formwork review over a stable concrete source.
use super::*;
use eng_qto::{nrm2,nrm2_extra as x};
#[derive(Clone,Debug)]
struct Preview{sig:String,id:Uuid,binding:x::Binding,rows:Vec<x::Row>}
#[derive(Clone,Debug)]
pub(super) struct ExtraUi{target:Option<Uuid>,bbs:String,mass:String,table:String,face:Option<x::Face>,form_ref:String,propping:String,openings:String,confirmed:bool,preview:Option<Preview>,error:Option<String>}
impl Default for ExtraUi{fn default()->Self{Self{target:None,bbs:String::new(),mass:String::new(),table:String::new(),face:None,form_ref:String::new(),propping:String::new(),openings:String::new(),confirmed:false,preview:None,error:None}}}
fn parse_bars(s:&str)->Result<Vec<x::Bar>,String>{
 let mut bars=vec![];for (i,line) in s.lines().enumerate(){if line.trim().is_empty(){continue;}let a=line.split('|').map(str::trim).collect::<Vec<_>>();if a.len()!=10{return Err(format!("BBS row {}: expected 10 pipe-separated fields",i+1));}
 let err=||format!("BBS row {}: invalid field",i+1);
 bars.push(x::Bar{mark:a[0].into(),steel:match a[1]{"M"=>x::Steel::Mild,"H"=>x::Steel::High,_=>return Err(err())},grade:a[2].into(),diameter_mm:a[3].parse().map_err(|_|err())?,form:match a[4]{"S"=>x::Form::Straight,"B"=>x::Form::Bent,"C"=>x::Form::Curved,"L"=>x::Form::Link,_=>return Err(err())},count:a[5].parse().map_err(|_|err())?,cut_length_mm:Decimal::from_str_exact(a[6]).map_err(|_|err())?,kg_per_m:Decimal::from_str_exact(a[7]).map_err(|_|err())?,deformed:match a[8]{"Y"=>true,"N"=>false,_=>return Err(err())},restriction:a[9].into()});
 }Ok(bars)
}
fn bar_line(b:&x::Bar)->String{format!("{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",b.mark,if b.steel==x::Steel::Mild{"M"}else{"H"},b.grade,b.diameter_mm,match b.form{x::Form::Straight=>"S",x::Form::Bent=>"B",x::Form::Curved=>"C",x::Form::Link=>"L"},b.count,b.cut_length_mm,b.kg_per_m,if b.deformed{"Y"}else{"N"},b.restriction)}
impl ExtraUi{
 fn input(&self)->Result<x::Input,String>{Ok(x::Input{bbs_ref:self.bbs.trim().into(),mass_ref:self.mass.trim().into(),bars:parse_bars(&self.table)?,face:self.face.ok_or("请选择实际模板工作面 / Select actual formwork face")?,form_ref:self.form_ref.trim().into(),propping_mm:if self.propping.trim().is_empty(){None}else{Some(Decimal::from_str_exact(self.propping.trim()).map_err(|_|"支撑高度无效 / Invalid propping height")?)},formed_opening_ids:self.openings.split(',').map(str::trim).filter(|s|!s.is_empty()).map(str::to_owned).collect(),confirmed:self.confirmed})}
}
impl EngCraftDesktopApp{
 pub(crate) fn nrm2_extra_pending(&self)->bool{self.qto_cost_state.nrm2_extra.preview.is_some()}
 pub(crate) fn nrm2_extra_report(&self)->x::Report{x::report(&self.doc.entities,&self.doc.property_library)}
 fn extra_other_pending(&self)->bool{self.qto_cost_state.opening.single_pending()||self.manual_pending()||self.composite_pending()||self.precision_pending()||self.nrm2_concrete_pending()||self.collaboration_pending().iter().any(|r|*r!="计量规则候选")}
 fn extra_sig(&self)->String{let u=&self.qto_cost_state.nrm2_extra;eng_bundle::sha256_bytes(&serde_json::to_vec(&(&self.doc.project_id,self.doc.revision,&self.doc.entities,&self.doc.property_library,u.target,u.input().ok())).unwrap())}
 fn extra_select(&mut self,id:Uuid){if self.nrm2_pending(){self.notify("先取消或确认NRM2候选",true);return;}let Some(e)=self.doc.entities.iter().find(|e|e.id==id)else{return};let mut u=ExtraUi{target:Some(id),..Default::default()};if let Ok(b)=x::decode(e){let i=b.input;u.bbs=i.bbs_ref;u.mass=i.mass_ref;u.table=i.bars.iter().map(bar_line).collect::<Vec<_>>().join("\n");u.face=Some(i.face);u.form_ref=i.form_ref;u.propping=i.propping_mm.map(|v|v.to_string()).unwrap_or_default();u.openings=i.formed_opening_ids.join(",");u.confirmed=i.confirmed;}self.qto_cost_state.nrm2_extra=u;self.selected_id=Some(id);}
 fn extra_preview(&mut self)->Result<(),String>{if self.nrm2_pending()||self.extra_other_pending(){return Err("先确认或取消当前工作候选".into());}let u=&self.qto_cost_state.nrm2_extra;let id=u.target.ok_or("请选择构件")?;let mut it=self.doc.entities.iter().filter(|e|e.id==id);let e=it.next().ok_or("构件不存在")?;if it.next().is_some(){return Err("构件UUID重复".into());}let p=e.property_id.as_deref().and_then(|id|self.doc.property_library.get(id)).ok_or("缺材料")?;let binding=x::bind(e,p,u.input()?)?;let rows=x::measure_bound(e,p,&binding)?;self.qto_cost_state.nrm2_extra.preview=Some(Preview{sig:self.extra_sig(),id,binding,rows});Ok(())}
 fn extra_current(&self)->bool{self.qto_cost_state.nrm2_extra.preview.as_ref().is_some_and(|p|p.sig==self.extra_sig())}
 fn extra_commit(&mut self)->Result<(),String>{if !self.extra_current()||self.extra_other_pending(){return Err("来源/规则/输入或修订变化，须重新预览".into());}if self.doc.revision==u32::MAX||self.doc.qto_audit.len()>=4096{return Err("审计/修订达到容量上限，未覆盖旧记录".into());}let p=self.qto_cost_state.nrm2_extra.preview.clone().unwrap();let e=self.doc.entities.iter_mut().find(|e|e.id==p.id).ok_or("构件不存在")?;if e.locked_by.is_some(){return Err("构件锁定".into());}
 let before=e.property_overrides.insert(x::KEY.into(),serde_json::to_string(&p.binding).map_err(|e|e.to_string())?);let geometry=eng_bundle::model_geometry_sha256(e);let rev=self.doc.revision;self.qto_cost_state.nrm2_extra.preview=None;self.recompute_all();for i in [7,8,9,10]{if self.doc.workflow.steps[i]==eng_bundle::StepStatus::Done{self.doc.workflow.steps[i]=eng_bundle::StepStatus::Pending;self.doc.workflow.needs_review[i]=true;}}
 self.doc.qto_audit.push(serde_json::json!({"id":Uuid::new_v4(),"operation":"nrm2_ws11_extra_binding","entity_id":p.id,"geometry_sha256":geometry,"revision_before":rev,"revision_after":self.doc.revision,"previous":before,"binding":p.binding,"work_items":p.rows,"source":nrm2::SOURCE}));Ok(())}
 pub(super) fn nrm2_extra_panel(&mut self,ui:&mut Ui){
 let ctx=ui.ctx().clone();let tr=|s:&'static str|crate::localize::tr(&ctx,s);ui.strong(tr("NRM2 钢筋模板"));ui.small(tr("独立工作项：钢筋吨、模板平方米、成洞个数；09独立报价"));
 let mut pick=None;let mut preview=false;let mut confirm=false;let mut cancel=false;
 let u=&mut self.qto_cost_state.nrm2_extra;
 let label=u.target.and_then(|id|self.doc.entities.iter().find(|e|e.id==id)).map(|e|e.name.as_str()).unwrap_or(tr("请选择构件"));
 egui::ComboBox::from_id_salt("nrm2_extra_target").selected_text(label).show_ui(ui,|ui|for e in &self.doc.entities{if ui.selectable_label(u.target==Some(e.id),format!("{} · {:.8}",e.name,e.id.to_string())).clicked(){pick=Some(e.id);}});
 if crate::icons::action_button(ui,SwIcon::TreePart,"读取钢筋模板构件",self.selected_id.is_some(),false).clicked(){pick=self.selected_id;}
 if u.target.is_some(){
   ui.label(tr("BBS图纸编号/修订或素混凝土无筋依据"));ui.text_edit_singleline(&mut u.bbs);
   ui.label(tr("钢筋名义线质量来源"));ui.text_edit_singleline(&mut u.mass);
   ui.small(tr("每行：号|M低碳/H高强|等级|直径mm|S直/B弯/C曲/L箍|根数|切长mm|kg/m|Y/N带肋|弯曲限制"));
   ui.add(egui::TextEdit::multiline(&mut u.table).desired_rows(3).desired_width(f32::INFINITY).hint_text("A01|H|B500B|16|S|40|6000|1.58|Y|"));
   ui.label(tr("实际模板工作面（普通模板）"));
   ui.horizontal_wrapped(|ui|for (face,label) in [(x::Face::NotRequired,"无需模板"),(x::Face::WallFront,"墙正面(Y−)"),(x::Face::WallBack,"墙背面(Y+)"),(x::Face::WallBoth,"墙双面"),(x::Face::SlabSoffit,"平板底模")]{ui.selectable_value(&mut u.face,Some(face),crate::localize::tr(ui.ctx(),label));});
   ui.label(tr("模板/成洞施工依据；不适用须说明"));ui.text_edit_singleline(&mut u.form_ref);
   if u.face==Some(x::Face::SlabSoffit){ui.label(tr("底模支撑高度mm"));ui.text_edit_singleline(&mut u.propping);}
   if matches!(u.face,Some(x::Face::WallFront|x::Face::WallBack|x::Face::WallBoth)){ui.label(tr("已确认成洞编号（逗号分隔）"));ui.text_edit_singleline(&mut u.openings);if let Some(e)=self.doc.entities.iter().find(|e|Some(e.id)==u.target){ui.small(e.openings.iter().map(|o|o.id.as_str()).collect::<Vec<_>>().join(", "));}}
   ui.checkbox(&mut u.confirmed,tr("已核BBS及所选模板/开口依据；不含其他工项"));
   preview=crate::icons::action_button(ui,SwIcon::ProbeSensor,"预览钢筋模板工项",u.preview.is_none(),false).clicked();
 }
 if let Some(err)=&u.error{ui.colored_label(SW_ERR,err);}
 if let Some(id)=pick{self.extra_select(id);}if preview{self.qto_cost_state.nrm2_extra.error=self.extra_preview().err();}
 if let Some(p)=self.qto_cost_state.nrm2_extra.preview.clone(){let valid=self.extra_current();ui.separator();ui.strong(crate::localize::tr(ui.ctx(),"候选 / 未确认"));for r in p.rows.iter().take(12){ui.small(format!("11/{} · {} {}",r.item,r.exact,r.unit));ui.small(if crate::localize::english(ui.ctx()){&r.en}else{&r.zh});}if !valid{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"来源/规则/输入或修订变化，须重新预览"));}ui.horizontal(|ui|{confirm=crate::icons::action_button(ui,SwIcon::CheckOk,"确认钢筋模板工项",valid,false).clicked();cancel=crate::icons::action_button(ui,SwIcon::ClearX,"取消钢筋模板候选",true,false).clicked();});}
 if confirm{self.qto_cost_state.nrm2_extra.error=self.extra_commit().err();}if cancel{self.qto_cost_state.nrm2_extra.preview=None;self.qto_cost_state.nrm2_extra.error=None;}
 let r=self.nrm2_extra_report();ui.separator();ui.label(format!("{} {} · {} {}",crate::localize::tr(ui.ctx(),"已核工作项目"),r.groups.len(),crate::localize::tr(ui.ctx(),"待核构件"),r.pending.len()));for g in r.groups.iter().take(12){ui.small(format!("11/{} · {} → {} {}",g.item,g.exact,g.quantity,g.unit));ui.small(if crate::localize::english(ui.ctx()){&g.en}else{&g.zh});}if !r.pending.is_empty(){ui.collapsing(crate::localize::tr(ui.ctx(),"待核明细"),|ui|for p in r.pending.iter().take(20){ui.small(format!("{}: {}",p.name,p.reason));});}
 if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出NRM2清单与溯源",!self.nrm2_pending(),false).clicked(){self.export_nrm2_schedule();}
 }
}

#[test]
fn r17h_actual_work_item_bbs_faces_extra_over_export_reopen(){
 use crate::compact_ui_tests::{click,capture};
 use rust_decimal_macros::dec;
 use eng_core::ExactOpening;
 let mut a=EngCraftDesktopApp::blank();let seed=seed::build_seed_project();
 let base=seed.entities.iter().find(|e|e.category==EntityCategory::BimWall).unwrap().clone();
 let mut mat=seed.property_library.get("mat-concrete-c35").unwrap().clone();mat.id="synthetic-r17h-concrete".into();mat.name="C35/45 concrete only".into();mat.chemical.composition="Synthetic cement aggregate and water; no embedded steel allowance".into();mat.cost.unit="m3".into();
 let op=|id:&str,w:i128,h:i128,x:i128,y:i128|ExactOpening{id:id.into(),label:id.into(),orientation:None,width:FixedLength::from_mm(w),height:FixedLength::from_mm(h),offset_x:FixedLength::from_mm(x),sill_height:FixedLength::from_mm(y)};
 let mut wall=base.clone();wall.id=Uuid::new_v4();wall.name="W1 6×3×0.2".into();wall.origin=FixedPoint3D::ORIGIN;wall.dims=ExactDimension3D::from_mm(6000,200,3000);wall.openings=vec![op("W-large",2500,2200,500,400),op("W-small",1000,1000,3500,1000),op("W-edge",500,500,5000,0)];
 let mut slab=base;slab.id=Uuid::new_v4();slab.name="S1 4×3×0.3".into();slab.category=EntityCategory::BimSlab;slab.origin=FixedPoint3D::from_mm(0,4000,0);slab.dims=ExactDimension3D::from_mm(4000,3000,300);let mut hole=op("S-void",600,600,1000,1000);hole.orientation=Some(eng_core::OpeningOrientation::SlabXyThroughZ);slab.openings=vec![hole];
 for (index,e) in [&mut wall,&mut slab].into_iter().enumerate(){e.property_id=Some(mat.id.clone());e.param_bindings=Default::default();e.property_overrides.clear();if let TagClassification::Classified{ref mut pbs,ref mut cbs}=e.classification{pbs.sequence+=index as u32;cbs.unit="m3".into();cbs.composite_recipe=None;}
 let kind=if index==0{nrm2::Kind::Wall}else{nrm2::Kind::Slab};let intent=nrm2::Intent{kind,grade:"C35/45".into(),location:"L01 A".into()};e.property_overrides.insert(nrm2::INTENT_KEY.into(),serde_json::to_string(&intent).unwrap());let i=nrm2::Inputs{kind,grade:"C35/45".into(),location:"L01 A".into(),location_class:nrm2::Location::Super,concrete:nrm2::Concrete::ReinforcedLe5,spec:"Synthetic C-01 concrete scope".into(),scope_confirmed:true,rate_confirmed:false};let binding=nrm2::bind(e,&mat,i).unwrap();e.property_overrides.insert(nrm2::KEY.into(),serde_json::to_string(&binding).unwrap());}
 a.doc.property_library.profiles.insert(mat.id.clone(),mat);a.doc.entities=vec![wall.clone(),slab.clone()];a.recompute_all();let old_cost=a.cost.direct_cost_total;let old_qto=a.qto.total_mass_kg;let geometry=a.doc.entities.iter().map(eng_bundle::model_geometry_sha256).collect::<Vec<_>>();
 assert_eq!(a.nrm2_schedule().measurement.rows.len(),2);assert_eq!(a.nrm2_extra_report().pending.len(),2);
 a.switch_module(ModuleId::Qto);click(&mut a,"NRM2 钢筋模板");a.selected_id=Some(wall.id);click(&mut a,"读取钢筋模板构件");
 let fill=|a:&mut EngCraftDesktopApp,slab:bool|{let u=&mut a.qto_cost_state.nrm2_extra;u.bbs=if slab{"S-BBS-01 rev2"}else{"W-BBS-01 rev2"}.into();u.mass="Synthetic reviewed nominal mass table M-01 rev1".into();u.table=if slab{"S01|H|B500B|16|S|10|4000|1.58|Y|"}else{"W01|H|B500B|16|S|40|6000|1.58|Y|\nW02|H|B500B|12|L|10|2500|0.888|Y|"}.into();u.face=Some(if slab{x::Face::SlabSoffit}else{x::Face::WallBoth});u.form_ref="Synthetic temporary plain formwork plan F-01 rev2".into();u.propping=if slab{"3200"}else{""}.into();u.openings=if slab{""}else{"W-large,W-small,W-edge"}.into();u.confirmed=true;};
 fill(&mut a,false);click(&mut a,"预览钢筋模板工项");assert!(a.extra_current(),"{:?}",a.qto_cost_state.nrm2_extra.error);capture(&mut a,"R17H_zh_wall_preview");
 let rows=&a.qto_cost_state.nrm2_extra.preview.as_ref().unwrap().rows;let fw=rows.iter().find(|r|r.item==23).unwrap();assert_eq!(fw.physical,dec!(22.50));assert_eq!(fw.exact,dec!(24.50));assert_eq!(rows.iter().filter(|r|r.item==24).count(),3);assert_eq!(rows.iter().find(|r|r.item==34&&r.level2==Some(1)).unwrap().exact,dec!(0.3792));assert_eq!(rows.iter().find(|r|r.item==34&&r.level2==Some(4)).unwrap().exact,dec!(0.0222));
 click(&mut a,"取消钢筋模板候选");assert!(!a.doc.entities[0].property_overrides.contains_key(x::KEY));
 let good_bbs=a.qto_cost_state.nrm2_extra.table.clone();a.qto_cost_state.nrm2_extra.table=format!("{}\n{}",good_bbs,good_bbs.lines().next().unwrap());click(&mut a,"预览钢筋模板工项");assert!(!a.nrm2_extra_pending());assert!(a.qto_cost_state.nrm2_extra.error.as_ref().unwrap().contains("Duplicate"));
 a.qto_cost_state.nrm2_extra.table.clear();click(&mut a,"预览钢筋模板工项");assert!(!a.nrm2_extra_pending());assert!(a.qto_cost_state.nrm2_extra.error.as_ref().unwrap().contains("BBS conflicts"));fill(&mut a,false);
 a.qto_cost_state.nrm2_extra.openings="W-large,W-small".into();click(&mut a,"预览钢筋模板工项");assert!(!a.nrm2_extra_pending());assert!(a.qto_cost_state.nrm2_extra.error.is_some());fill(&mut a,false);click(&mut a,"预览钢筋模板工项");click(&mut a,"确认钢筋模板工项");assert!(!a.nrm2_extra_pending());assert!(a.doc.entities[0].property_overrides.contains_key(x::KEY));
 a.selected_id=Some(slab.id);click(&mut a,"读取钢筋模板构件");fill(&mut a,true);a.qto_cost_state.nrm2_extra.propping="4501".into();click(&mut a,"预览钢筋模板工项");assert!(!a.nrm2_extra_pending());fill(&mut a,true);click(&mut a,"预览钢筋模板工项");assert!(a.extra_current(),"{:?}",a.qto_cost_state.nrm2_extra.error);let fw=a.qto_cost_state.nrm2_extra.preview.as_ref().unwrap().rows.iter().find(|r|r.item==16).unwrap();assert_eq!(fw.exact,dec!(12));assert_eq!(fw.physical,dec!(11.64));assert_eq!(fw.level2,Some(2));capture(&mut a,"R17H_zh_slab_preview");click(&mut a,"确认钢筋模板工项");
 let r=a.nrm2_extra_report();assert!(r.pending.is_empty(),"{:?}",r.pending);assert_eq!(r.groups.iter().find(|g|g.item==23).unwrap().quantity,dec!(25));assert_eq!(r.groups.iter().filter(|g|g.item==24).map(|g|g.quantity).sum::<Decimal>(),dec!(3));let steel=r.groups.iter().find(|g|g.item==34&&g.level2==Some(1)).unwrap();assert_eq!(steel.exact,dec!(0.4424));assert_eq!(steel.quantity,dec!(0.44));assert_eq!(a.cost.direct_cost_total,old_cost);assert_eq!(a.qto.total_mass_kg,old_qto);assert_eq!(a.doc.entities.iter().map(eng_bundle::model_geometry_sha256).collect::<Vec<_>>(),geometry);
 // Independent R17I group pricing from actual R17H measured groups; legacy rates not inherited.
 let work=a.nrm2_schedule().prices;assert_eq!(work.len(),8);assert!(work.iter().all(|l|l.amount.is_none()));
 a.switch_module(ModuleId::Costing);click(&mut a,"NRM2 工作项计价");click(&mut a,"生成NRM2报价表");
 let today=Utc::now().date_naive();let until=today+chrono::Duration::days(30);
 let row=|l:&super::nrm2_price_review::Line,rate:Decimal|format!("{}|{}|USD|{}|Synthetic quote Q-2026/rev1|{}|{}",&l.work.id[..12],l.work.unit,rate,today,until);
 let rate=|l:&super::nrm2_price_review::Line|match l.work.unit.as_str(){"m3"=>dec!(120),"m2"=>dec!(40),"nr"=>dec!(60),"t"=>dec!(1500),_=>unreachable!()};
 let table=work.iter().map(|l|row(l,rate(l))).collect::<Vec<_>>().join("\n");
 a.qto_cost_state.nrm2_price.confirmed=true;a.qto_cost_state.nrm2_price.table=table.clone();click(&mut a,"预览NRM2报价");assert!(a.quote_current());capture(&mut a,"R17I_zh_price_preview");click(&mut a,"取消NRM2报价");assert!(a.doc.cost_audit.is_empty());
 a.qto_cost_state.nrm2_price.table=table.replace("|USD|","|EUR|");assert!(a.quote_preview().is_err());a.qto_cost_state.nrm2_price.table=table.replace("|m3|","|kg|");assert!(a.quote_preview().is_err());a.qto_cost_state.nrm2_price.table=table.replace(&until.to_string(),"2000-01-01");assert!(a.quote_preview().is_err());a.qto_cost_state.nrm2_price.table=table.clone();a.doc.entities[0].locked_by=Some("reviewer".into());assert!(a.quote_preview().is_err());a.doc.entities[0].locked_by=None;click(&mut a,"预览NRM2报价");click(&mut a,"确认NRM2报价");assert!(!a.nrm2_price_pending());assert_eq!(a.doc.cost_audit.len(),1);
 let priced=a.nrm2_schedule();assert_eq!(priced.unpriced,0);assert_eq!(priced.prices.iter().filter_map(|l|l.amount).sum::<Decimal>(),dec!(2950));assert_eq!(a.cost.direct_cost_total,old_cost);capture(&mut a,"R17I_zh_priced");a.ui_lang=UiLang::EnUs;capture(&mut a,"R17I_en_priced");
 let (_,saved)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();let mut reopened=EngCraftDesktopApp::blank();reopened.replace_document(saved);assert_eq!(reopened.nrm2_schedule().unpriced,0);assert_eq!(reopened.doc.cost_audit,a.doc.cost_audit);reopened.doc.costing_config.display_currency=Currency::EUR;assert_eq!(reopened.nrm2_schedule().unpriced,8);reopened.doc.costing_config.display_currency=Currency::USD;let one=&work[0];reopened.qto_cost_state.nrm2_price.confirmed=true;reopened.qto_cost_state.nrm2_price.table=format!("{}|{}|USD|-|Withdrawn synthetic quote|{}|{}",&one.work.id[..12],one.work.unit,today,until);assert!(reopened.quote_preview().is_ok());assert!(reopened.quote_commit().is_ok());assert_eq!(reopened.nrm2_schedule().unpriced,1);
 if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){for (name,data) in a.nrm2_output_files(){std::fs::write(std::path::PathBuf::from(&dir).join(format!("R17I-{name}")),data).unwrap();}}
 a.ui_lang=UiLang::ZhCn;a.switch_module(ModuleId::Qto);click(&mut a,"NRM2 钢筋模板");
 capture(&mut a,"R17H_zh_groups");a.qto_cost_state.nrm2_extra.target=None;capture(&mut a,"R17H_zh_summary");a.ui_lang=UiLang::EnUs;capture(&mut a,"R17H_en_summary");let out=a.nrm2_output_files();let csv=std::str::from_utf8(&out[0].1).unwrap();assert!(csv.contains("\"t\""));assert!(csv.contains("\"m2\""));assert!(csv.contains("\"nr\""));
 if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let dir=std::path::PathBuf::from(dir);for(name,data)in &out{std::fs::write(dir.join(name),data).unwrap();}}
 let export_dir=std::env::temp_dir().join(format!("engos-r17h-{}",Uuid::new_v4()));a.export_dir=export_dir.clone();click(&mut a,"Export NRM2 schedule and trace");for(name,data)in out{assert_eq!(std::fs::read(export_dir.join(name)).unwrap(),data);}std::fs::remove_dir_all(export_dir).unwrap();
 let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();assert_eq!(x::report(&doc.entities,&doc.property_library),r);
 let mut inputs=x::decode(&a.doc.entities[0]).unwrap().input;inputs.face=x::Face::WallFront;inputs.formed_opening_ids=vec!["W-5".into()];let p=a.doc.property_library.get(wall.property_id.as_deref().unwrap()).unwrap();
 for (width,expected,band) in [(2500,dec!(18),1),(2510,dec!(12.98),2)]{let mut e=wall.clone();e.openings=vec![op("W-5",width,2000,500,500)];let b=nrm2::bind(&e,p,nrm2::decode(&wall).unwrap().inputs).unwrap();e.property_overrides.insert(nrm2::KEY.into(),serde_json::to_string(&b).unwrap());let b=x::bind(&e,p,inputs.clone()).unwrap();let rows=x::measure_bound(&e,p,&b).unwrap();assert_eq!(rows.iter().find(|r|r.item==23).unwrap().exact,expected);assert_eq!(rows.iter().find(|r|r.item==24).unwrap().level2,Some(band));}

 a.doc.workflow.steps[7]=eng_bundle::StepStatus::Done;a.doc.entities[0].dims.length=FixedLength::from_mm(6100);a.refresh_document();assert_eq!(a.doc.workflow.steps[7],eng_bundle::StepStatus::Pending);assert_eq!(a.nrm2_extra_report().pending.len(),1);assert!(a.nrm2_schedule().unpriced>0||!a.nrm2_schedule().measurement.pending.is_empty());assert!(a.audit_payload()["findings"].as_array().unwrap().iter().any(|f|f["code"]=="nrm2_ws11_extra"&&f["status"]=="REVIEW"));a.ui_lang=UiLang::ZhCn;capture(&mut a,"R17H_zh_stale");
 a.doc.entities[1].locked_by=Some("reviewer".into());a.extra_select(slab.id);assert!(a.extra_preview().is_err());
}
