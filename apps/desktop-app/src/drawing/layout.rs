//! Independent paper-space layout with source-bound preview; preserve exact model dimensions.
use super::*;

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub(super) struct ViewLayout{pub(super) scale:f32,pub(super) offset_mm:[f32;2]}
impl ViewLayout{pub(super) fn valid(&self)->bool{self.scale.is_finite()&&(1.0..=100000.).contains(&self.scale)&&self.offset_mm.iter().all(|v|v.is_finite()&&v.abs()<=180.)}}
#[derive(Clone)]
pub(super) struct LayoutDraft{
    source:String,original:Sheet,view:View,input:ViewLayout,inherit:bool,
    pub(super) preview:Option<Sheet>,error:Option<String>,
}
fn available(s:&Sheet,scene:&Scene)->Vec<View>{scene.views.iter().map(|f|f.kind).filter(|v|*v!=View::Detail&&!(s.local&&*v==View::Section)).collect()}
fn initial(s:&Sheet,scene:&Scene,v:View)->ViewLayout{s.view_layouts.get(&v).cloned().unwrap_or(ViewLayout{scale:scene.frame(v).map_or(50.,|f|1./f.k),offset_mm:[0.,0.]})}
impl Drawing{
    pub(super) fn layout_preview(&self,doc:&ProjectDocument,hidden:&HashSet<Uuid>,limit:usize)->Option<Scene>{
        let d=self.layout_draft.as_ref()?;
        if self.sheet!=d.original||self.issue_source(doc,hidden,limit)!=d.source{return None;}
        d.preview.as_ref().map(|s|Scene::build(s,&self.list(doc,hidden,limit),&doc.project_code,doc.revision))
    }
}
impl EngCraftDesktopApp{
    pub(super) fn begin_view_layout(&mut self){
        if self.drawing.has_pending_edit()||self.proposal_has_pending(){self.notify("请先完成或取消图纸候选；原候选保留",true);return;}
        if self.drawing.issue_error.is_some(){self.notify("发图档案完整性异常，禁止覆盖原档案",true);return;}
        let scene=self.drawing.scene(&self.doc,&self.hidden_ids,self.rollback_limit);
        let Some(view)=available(&self.drawing.sheet,&scene).first().copied()else{self.notify("先明确插入支持的模型投影视图",true);return;};
        self.sheet_edit(0,Tool::Select);
        self.drawing.layout_draft=Some(LayoutDraft{source:self.drawing.issue_source(&self.doc,&self.hidden_ids,self.rollback_limit),original:self.drawing.sheet.clone(),view,input:initial(&self.drawing.sheet,&scene,view),inherit:!self.drawing.sheet.view_layouts.contains_key(&view),preview:None,error:None});
    }
    fn layout_candidate(&self,d:&LayoutDraft)->Result<Sheet,String>{
        if self.drawing.sheet!=d.original||self.drawing.issue_source(&self.doc,&self.hidden_ids,self.rollback_limit)!=d.source{return Err("独立视图布置来源已变化；原图不变，请取消后重新开始".into());}
        let scene=self.drawing.scene(&self.doc,&self.hidden_ids,self.rollback_limit);
        if !available(&d.original,&scene).contains(&d.view){return Err("选定视图不支持独立布置".into());}
        if !d.inherit&&!d.input.valid(){return Err("独立比例或纸面偏移超出支持范围".into());}
        // Paper labels are fixed inside each cell. Legacy/manual anchors and
        // approximate leaders cannot safely claim re-association under layout changes.
        if d.original.marks.iter().any(|m|m.anchors.iter().any(|a|a.view==d.view)&&(!matches!(m.kind,Tool::Dim|Tool::LeaderNote)||m.anchors.iter().any(|a|a.binding.is_none()))){return Err("此视图存在非精确关联标注；先独立复核并重建标注，再调整布置".into());}
        let mut candidate=d.original.clone();
        if d.inherit{candidate.view_layouts.remove(&d.view);}else{candidate.view_layouts.insert(d.view,d.input.clone());}
        if candidate==d.original{return Err("视图布置未变化".into());}
        let proposed=Drawing{sheet:candidate.clone(),issue_book:self.drawing.issue_book.clone(),..Default::default()};
        let sc=proposed.scene(&self.doc,&self.hidden_ids,self.rollback_limit);
        let issues=self.check_sheet_scene_for(&proposed,&sc,&self.hidden_ids,self.rollback_limit);
        if !issues.is_empty(){return Err(issues.join("；"));}
        // Compare true measured projected lengths, never infer from paper offsets.
        for m in &d.original.marks{if m.kind==Tool::Dim&&m.anchors.iter().all(|a|a.binding.is_some())&&scene.exact_distance(m)!=sc.exact_distance(m){return Err("关联尺寸真值或来源改变，禁止布置确认".into());}}
        Ok(candidate)
    }
    fn confirm_view_layout(&mut self)->Result<(),String>{
        let d=self.drawing.layout_draft.as_ref().ok_or("没有待确认视图布置")?;
        let candidate=self.layout_candidate(d)?;
        if d.preview.as_ref()!=Some(&candidate){return Err("独立视图布置参数已变化；请重新预览".into());}
        let old=self.drawing.sheet.clone();self.drawing.sheet=candidate;self.drawing.layout_draft=None;self.drawing.save_change(old,&mut self.doc);self.drawing.message="已确认独立视图布置，模型与尺寸源不变".into();Ok(())
    }
    pub(super) fn view_layout_panel(&mut self,ui:&mut Ui){
        let scene=self.drawing.scene(&self.doc,&self.hidden_ids,self.rollback_limit);
        let current_source=self.drawing.issue_source(&self.doc,&self.hidden_ids,self.rollback_limit);
        let Some(d)=self.drawing.layout_draft.as_mut()else{return;};
        ui.strong(crate::localize::tr(ui.ctx(),"独立视图布置"));ui.small(crate::localize::tr(ui.ctx(),"比例和XY偏移均为纸面设置；不改变实际模型尺寸。独立视图不承诺投影对齐。"));
        let prior=(d.view,d.input.clone(),d.inherit);
        egui::ComboBox::from_id_salt("r18h_layout_view").selected_text(crate::localize::tr(ui.ctx(),d.view.label())).show_ui(ui,|ui|for v in available(&d.original,&scene){ui.selectable_value(&mut d.view,v,crate::localize::tr(ui.ctx(),v.label()));});
        if d.view!=prior.0{d.input=initial(&d.original,&scene,d.view);d.inherit=!d.original.view_layouts.contains_key(&d.view);}
        ui.checkbox(&mut d.inherit,crate::localize::tr(ui.ctx(),"恢复图纸比例与居中"));
        if !d.inherit{
            ui.horizontal(|ui|{ui.label("1 :");ui.add(egui::DragValue::new(&mut d.input.scale).range(1.0..=100000.).speed(1.));});
            ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"纸面 X / mm"));ui.add(egui::DragValue::new(&mut d.input.offset_mm[0]).range(-180.0..=180.).speed(0.5));});
            ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"纸面 Y / mm"));ui.add(egui::DragValue::new(&mut d.input.offset_mm[1]).range(-180.0..=180.).speed(0.5));});
        }
        if prior!=(d.view,d.input.clone(),d.inherit){d.preview=None;d.error=None;}
        let do_preview=crate::icons::action_button(ui,SwIcon::ProbeSensor,"预览独立视图布置",true,false).clicked();
        let current=d.source==current_source&&d.original==self.drawing.sheet;
        if !current{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"独立视图布置来源已变化；原图不变，请取消后重新开始"));}
        let do_confirm=crate::icons::action_button(ui,SwIcon::CheckOk,"确认独立视图布置",d.preview.is_some()&&current,false).clicked();
        let cancel=crate::icons::action_button(ui,SwIcon::ClearX,"取消独立视图布置",true,false).clicked();
        if let Some(err)=&d.error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),err));}
        if d.preview.is_some(){ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"当前为纸面候选，原图尚未修改"));}
        if cancel{self.drawing.cancel_tool();return;}
        if do_preview{let result=self.layout_candidate(self.drawing.layout_draft.as_ref().unwrap());let d=self.drawing.layout_draft.as_mut().unwrap();match result{Ok(s)=>{d.preview=Some(s);d.error=None;},Err(e)=>{d.preview=None;d.error=Some(e);}}}
        if do_confirm{if let Err(e)=self.confirm_view_layout(){self.drawing.layout_draft.as_mut().unwrap().error=Some(e);}}
    }
}

#[cfg(test)]
mod tests{
use super::*;
use crate::compact_ui_tests::{full_click,capture_context};
fn fixture()->EngCraftDesktopApp{
    let mut a=EngCraftDesktopApp::blank();let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::from_u128(18);e.category=EntityCategory::BimSlab;e.name="R18H 4000×2500×1000".into();e.origin=FixedPoint3D::ORIGIN;e.dims=ExactDimension3D::from_mm(4000,2500,1000);e.cylinder=None;e.openings.clear();e.property_overrides.clear();e.param_bindings=Default::default();e.locked_by=None;a.doc.entities=vec![e];a.recompute_all();a.switch_module(ModuleId::Drawing2D);a
}
fn current(a:&EngCraftDesktopApp)->Scene{a.drawing.scene(&a.doc,&a.hidden_ids,a.rollback_limit)}
#[test]
fn r18h_actual_independent_scale_offset_preserves_linked_measurement_and_frozen_issue(){
    let mut a=fixture();let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    assert!(a.drawing.is_blank_sheet());capture_context(&mut a,&ctx,"R18H_zh_blank");full_click(&mut a,&ctx,"标准三视图");
    let old=a.drawing.sheet.clone();a.drawing.sheet.scale=50.;a.drawing.sheet.number="GA-R18H".into();a.drawing.sheet.title="独立视图布置验证".into();a.drawing.sheet.author="Reviewer".into();a.drawing.save_change(old,&mut a.doc);
    let s=current(&a);let f=s.frame(View::Top).unwrap();let b=bounds(&a.doc.entities[0],View::Top);let (p,q)=(f.paper(b.left_top()),f.paper(b.right_top()));assert!((p.distance(q)-80.).abs()<1e-4);
    // Real drawing anchor placement through the same actual canvas pick handler.
    let old=a.drawing.sheet.clone();a.drawing.set_tool(Tool::Dim);a.drawing.axis=1;a.drawing.place(&s,p).unwrap();a.drawing.place(&s,q).unwrap();a.drawing.place(&s,(p+q.to_vec2())*0.5+vec2(0.,-5.)).unwrap();a.drawing.save_change(old,&mut a.doc);
    let mark=a.drawing.sheet.marks[0].clone();assert_eq!(Scene::stored_distance(&mark),Some(4000.));assert!(a.sheet_issues().is_empty(),"{:?}",a.sheet_issues());
    a.drawing.group=4;a.drawing.issue_purpose="Original reviewed working layout".into();full_click(&mut a,&ctx,"预览发图快照");full_click(&mut a,&ctx,"确认冻结快照");let frozen=a.drawing.issue_book.records[0].clone();let original=a.drawing.sheet.clone();let doc_rev=a.doc.revision;let dr=a.drawing.issue_book.revision;let model=a.doc.entities.clone();
    full_click(&mut a,&ctx,"独立视图布置");assert!(a.drawing.has_pending_edit());assert_eq!(a.drawing.layout_draft.as_ref().unwrap().view,View::Top);full_click(&mut a,&ctx,"恢复图纸比例与居中");
    {let d=a.drawing.layout_draft.as_mut().unwrap();d.input.scale=100.;d.input.offset_mm=[10.,5.];}full_click(&mut a,&ctx,"预览独立视图布置");let draft=a.drawing.layout_draft.as_ref().unwrap();assert!(draft.preview.is_some(),"{:?}",draft.error);let prev=a.drawing.layout_preview(&a.doc,&a.hidden_ids,a.rollback_limit).unwrap();let pf=prev.frame(View::Top).unwrap();assert!((pf.paper(b.left_top()).distance(pf.paper(b.right_top()))-40.).abs()<1e-4);assert!(pf.paper(b.center()).distance(f.window.center()+vec2(10.,5.))<1e-4);assert!((prev.frame(View::Front).unwrap().k-1./50.).abs()<1e-6);assert_eq!(prev.exact_distance(&mark),Some(4000.));assert!(prev.svg().contains("AS SHOWN"));assert_eq!(a.drawing.sheet,original);capture_context(&mut a,&ctx,"R18H_zh_preview");
    // A changed source cannot quietly display or submit a stale layout proposal.
    a.doc.entities[0].name.push_str(" changed");assert!(a.drawing.layout_preview(&a.doc,&a.hidden_ids,a.rollback_limit).is_none());assert!(a.confirm_view_layout().is_err());a.doc.entities[0]=model[0].clone();
    a.drawing.layout_draft.as_mut().unwrap().input.offset_mm=[170.,0.];full_click(&mut a,&ctx,"预览独立视图布置");assert!(a.drawing.layout_draft.as_ref().unwrap().preview.is_none());assert_eq!(a.drawing.sheet,original);capture_context(&mut a,&ctx,"R18H_zh_outside_refused");full_click(&mut a,&ctx,"取消独立视图布置");assert_eq!(a.drawing.sheet,original);
    a.ui_lang=UiLang::EnUs;let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"Independent view layout");full_click(&mut a,&ctx,"Inherit sheet scale and center");{let d=a.drawing.layout_draft.as_mut().unwrap();d.input.scale=100.;d.input.offset_mm=[10.,5.];}full_click(&mut a,&ctx,"Preview independent view layout");capture_context(&mut a,&ctx,"R18H_en_preview");full_click(&mut a,&ctx,"Confirm independent view layout");
    assert!(!a.drawing.has_pending_edit());assert_eq!(a.doc.revision,doc_rev);assert_eq!(a.doc.entities,model);assert_eq!(a.drawing.issue_book.revision,dr+1);assert_eq!(a.drawing.issue_book.records[0],frozen);assert_eq!(a.drawing.sheet.marks[0],mark);assert_eq!(current(&a).exact_distance(&mark),Some(4000.));
    let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();let mut reopened=EngCraftDesktopApp::blank();reopened.replace_document(doc);assert_eq!(reopened.drawing.sheet.view_layouts,a.drawing.sheet.view_layouts);assert_eq!(reopened.drawing.issue_book.records[0],frozen);assert_eq!(current(&reopened).exact_distance(&mark),Some(4000.));
    a.ui_lang=UiLang::ZhCn;let ctx=egui::Context::default();install_solidworks_theme(&ctx);capture_context(&mut a,&ctx,"R18H_zh_committed");a.export_dir=std::env::temp_dir().join(format!("engos-r18h-{}",Uuid::new_v4()));full_click(&mut a,&ctx,"导出DXF");a.export_sheet(true);assert!(a.export_dir.join("drawing_A3.dxf").exists());assert!(a.export_dir.join("drawing_A3.svg").exists());
    if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let d=std::path::PathBuf::from(dir);std::fs::copy(a.export_dir.join("drawing_A3.dxf"),d.join("R18H_layout.dxf")).unwrap();std::fs::copy(a.export_dir.join("drawing_A3.svg"),d.join("R18H_layout.svg")).unwrap();std::fs::write(d.join("R18H_layout.ecp"),pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();}
    std::fs::remove_dir_all(&a.export_dir).unwrap();a.drawing.history(false,&mut a.doc);assert_eq!(a.drawing.sheet,original);a.drawing.history(true,&mut a.doc);assert_eq!(a.drawing.sheet.view_layouts.get(&View::Top).unwrap().scale,100.);
    println!("R18H projected top 4000mm: 80mm→40mm; front80mm unchanged, paper-offset(10,5)mm, exact4000mm dimension and old frozen issue unchanged; out-of-cell/source guards, real ECP/SVG/DXF.");
}
}
