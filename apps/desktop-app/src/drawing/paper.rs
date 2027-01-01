//! Actual landscape A-series paper dimensions; layout is not a scaling of model geometry.
use super::*;
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
pub(super) enum PaperFormat{A4,#[default] A3,A2,A1,A0}
impl PaperFormat{
    pub(super) const ALL:[Self;5]=[Self::A4,Self::A3,Self::A2,Self::A1,Self::A0];
    pub(super) fn mm(self)->[f32;2]{match self{Self::A4=>[297.,210.],Self::A3=>[420.,297.],Self::A2=>[594.,420.],Self::A1=>[841.,594.],Self::A0=>[1189.,841.]}}
    pub(super) fn label(self)->&'static str{match self{Self::A4=>"A4",Self::A3=>"A3",Self::A2=>"A2",Self::A1=>"A1",Self::A0=>"A0"}}
    pub(super) fn is_a3(&self)->bool{*self==Self::A3}
}
impl Sheet{
    pub(super) fn paper(&self)->PaperFormat{if self.frame_style==FrameStyle::LegacyA3{PaperFormat::A3}else{self.paper_format}}
    pub(super) fn table_rows(&self)->usize{if self.paper().is_a3(){ROWS}else{(((self.paper().mm()[1]-55.-12.-20.)/11.).floor() as usize).clamp(1,ROWS)}}
}
impl Scene{
    pub(super) fn footer_stamp(&self)->Pos2{let [w,h]=self.paper.mm();pos2((20.+w-204.)*0.5,h-13.)}
}
#[derive(Clone)]
pub(super) struct PaperDraft{source:String,original:Sheet,format:PaperFormat,preview:Option<Sheet>,error:Option<String>}
impl Drawing{
    pub(crate) fn paper_label(&self)->&'static str{self.sheet.paper().label()}
    pub(crate) fn is_a3_paper(&self)->bool{self.sheet.paper().is_a3()}
    pub(super) fn paper_preview(&self,doc:&ProjectDocument,hidden:&HashSet<Uuid>,limit:usize)->Option<Scene>{let d=self.paper_draft.as_ref()?;if self.sheet!=d.original||self.issue_source(doc,hidden,limit)!=d.source{return None;}d.preview.as_ref().map(|s|Scene::build(s,&self.list(doc,hidden,limit),&doc.project_code,doc.revision))}
}
impl EngCraftDesktopApp{
    pub(super) fn begin_paper_change(&mut self){
        if self.drawing.has_pending_edit()||self.proposal_has_pending(){self.notify("请先完成或取消图纸候选；原候选保留",true);return;}
        if self.drawing.issue_error.is_some(){self.notify("发图档案完整性异常，禁止覆盖原档案",true);return;}
        if self.drawing.sheet.frame_style==FrameStyle::LegacyA3{self.notify("历史图框仅允许原A3幅面；可新建独立标准图纸",true);return;}
        self.sheet_edit(0,Tool::Select);self.drawing.paper_draft=Some(PaperDraft{source:self.drawing.issue_source(&self.doc,&self.hidden_ids,self.rollback_limit),original:self.drawing.sheet.clone(),format:self.drawing.sheet.paper(),preview:None,error:None});
    }
    fn paper_candidate(&self,d:&PaperDraft)->Result<Sheet,String>{
        if self.drawing.sheet!=d.original||self.drawing.issue_source(&self.doc,&self.hidden_ids,self.rollback_limit)!=d.source{return Err("图纸幅面来源已变化；原图不变，请取消后重新开始".into());}
        if d.original.frame_style!=FrameStyle::ProfessionalA3{return Err("历史图框仅允许原A3幅面".into());}
        if d.original.paper()==d.format{return Err("图纸幅面未变化".into());}
        if d.original.marks.iter().any(|m|!matches!(m.kind,Tool::Dim|Tool::LeaderNote)||m.anchors.iter().any(|a|a.binding.is_none())){return Err("图纸含非精确关联标注；先独立复核并重建标注，再调整幅面".into());}
        let mut s=d.original.clone();s.paper_format=d.format;s.page=0;
        let proposed=Drawing{sheet:s.clone(),issue_book:self.drawing.issue_book.clone(),..Default::default()};let sc=proposed.scene(&self.doc,&self.hidden_ids,self.rollback_limit);
        if proposed.is_blank_sheet(){return Ok(s);}
        let issues=self.check_sheet_scene_for(&proposed,&sc,&self.hidden_ids,self.rollback_limit);if !issues.is_empty(){return Err(issues.join("；"));}
        let old=self.drawing.scene(&self.doc,&self.hidden_ids,self.rollback_limit);if d.original.marks.iter().any(|m|old.exact_distance(m)!=sc.exact_distance(m)){return Err("关联尺寸真值或来源改变，禁止幅面确认".into());}Ok(s)
    }
    fn confirm_paper_change(&mut self)->Result<(),String>{let d=self.drawing.paper_draft.as_ref().ok_or("没有待确认图纸幅面")?;let candidate=self.paper_candidate(d)?;if d.preview.as_ref()!=Some(&candidate){return Err("图纸幅面参数已变化；请重新预览".into());}let old=self.drawing.sheet.clone();self.drawing.sheet=candidate;self.drawing.paper_draft=None;self.drawing.save_change(old,&mut self.doc);self.drawing.reset_camera();self.drawing.message="已确认标准图纸幅面，旧冻结档案不变".into();Ok(())}
    pub(super) fn paper_change_panel(&mut self,ui:&mut Ui){
        let current_source=self.drawing.issue_source(&self.doc,&self.hidden_ids,self.rollback_limit);let Some(d)=self.drawing.paper_draft.as_mut()else{return;};ui.strong(crate::localize::tr(ui.ctx(),"图纸幅面"));ui.small(crate::localize::tr(ui.ctx(),"A系列横向真实尺寸，固定纸面边距；明确比例保持，自动比例按新窗口计算。"));let prior=d.format;
        for f in PaperFormat::ALL{let [w,h]=f.mm();ui.selectable_value(&mut d.format,f,format!("{} · {w} × {h} mm",f.label()));}
        if prior!=d.format{d.preview=None;d.error=None;}
        let current=current_source==d.source&&d.original==self.drawing.sheet;if !current{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"图纸幅面来源已变化；原图不变，请取消后重新开始"));}
        let preview=crate::icons::action_button(ui,SwIcon::ProbeSensor,"预览图纸幅面",true,false).clicked();let confirm=crate::icons::action_button(ui,SwIcon::CheckOk,"确认图纸幅面",d.preview.is_some()&&current,false).clicked();let cancel=crate::icons::action_button(ui,SwIcon::ClearX,"取消图纸幅面",true,false).clicked();
        if let Some(err)=&d.error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),err));}if d.preview.is_some(){ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"当前为纸面候选，原图尚未修改"));}
        if cancel{self.drawing.cancel_tool();return;}
        if preview{let result=self.paper_candidate(self.drawing.paper_draft.as_ref().unwrap());let d=self.drawing.paper_draft.as_mut().unwrap();match result{Ok(s)=>{d.preview=Some(s);d.error=None;},Err(e)=>{d.preview=None;d.error=Some(e);}}}
        if confirm{if let Err(e)=self.confirm_paper_change(){self.drawing.paper_draft.as_mut().unwrap().error=Some(e);}}
    }
}

#[cfg(test)]
mod tests{
use super::*;
use crate::compact_ui_tests::{full_click,capture_context};
fn fixture()->EngCraftDesktopApp{let mut a=EngCraftDesktopApp::blank();let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::from_u128(20);e.category=EntityCategory::BimSlab;e.name="R18J solid 4000×2500×1000".into();e.origin=FixedPoint3D::ORIGIN;e.dims=ExactDimension3D::from_mm(4000,2500,1000);e.cylinder=None;e.openings.clear();e.property_overrides.clear();e.param_bindings=Default::default();e.locked_by=None;a.doc.entities=vec![e];a.recompute_all();a.switch_module(ModuleId::Drawing2D);a}
fn current(a:&EngCraftDesktopApp)->Scene{a.drawing.scene(&a.doc,&a.hidden_ids,a.rollback_limit)}
fn choose(a:&mut EngCraftDesktopApp,ctx:&egui::Context,label:&str){full_click(a,ctx,"图纸幅面");full_click(a,ctx,label);full_click(a,ctx,"预览图纸幅面");}
#[test]
fn r18j_actual_a_series_paper_and_fixed_scale_reflow(){
    let mut a=fixture();let ctx=egui::Context::default();install_solidworks_theme(&ctx);assert!(a.drawing.is_blank_sheet());assert_eq!(a.drawing.sheet.paper().mm(),[420.,297.]);capture_context(&mut a,&ctx,"R18J_zh_blank_a3");
    // Real paper selector changes blank physical page without inserting a view.
    choose(&mut a,&ctx,"A2 · 594 × 420 mm");assert!(a.drawing.paper_preview(&a.doc,&a.hidden_ids,a.rollback_limit).unwrap().views.is_empty());capture_context(&mut a,&ctx,"R18J_zh_blank_a2_preview");full_click(&mut a,&ctx,"取消图纸幅面");assert_eq!(a.drawing.sheet.paper(),PaperFormat::A3);
    full_click(&mut a,&ctx,"标准三视图");let old=a.drawing.sheet.clone();a.drawing.sheet.scale=30.;a.drawing.sheet.number="GA-A2".into();a.drawing.sheet.title="A系列图幅验证".into();a.drawing.sheet.author="Reviewer".into();a.drawing.save_change(old,&mut a.doc);
    let orig=current(&a);let f=orig.frame(View::Top).unwrap();let b=bounds(&a.doc.entities[0],View::Top);assert!((f.paper(b.left_top()).distance(f.paper(b.right_top()))-4000./30.).abs()<1e-3);assert!(!orig.cropped);
    // Fixed scale must not quietly fit smaller paper; A4 refuses the overrun.
    let original=a.drawing.sheet.clone();choose(&mut a,&ctx,"A4 · 297 × 210 mm");assert!(a.drawing.paper_draft.as_ref().unwrap().preview.is_none());assert_eq!(a.drawing.sheet,original);capture_context(&mut a,&ctx,"R18J_zh_a4_clipped_refusal");full_click(&mut a,&ctx,"取消图纸幅面");
    choose(&mut a,&ctx,"A2 · 594 × 420 mm");let preview=a.drawing.paper_preview(&a.doc,&a.hidden_ids,a.rollback_limit).unwrap();assert_eq!(preview.paper,PaperFormat::A2);assert!(!preview.cropped);let pf=preview.frame(View::Top).unwrap();assert!((pf.paper(b.left_top()).distance(pf.paper(b.right_top()))-4000./30.).abs()<1e-3);capture_context(&mut a,&ctx,"R18J_zh_a2_preview");
    let model=a.doc.entities.clone();let rev=a.doc.revision;a.doc.entities[0].name.push_str(" changed");assert!(a.confirm_paper_change().is_err());a.doc.entities=model.clone();full_click(&mut a,&ctx,"确认图纸幅面");assert_eq!(a.drawing.sheet.paper(),PaperFormat::A2);assert!(a.step_context().contains("A2"));assert!(!a.step_context().contains("A3"));a.ui_lang=UiLang::EnUs;assert!(a.step_context().starts_with("A2 sheet"));a.ui_lang=UiLang::ZhCn;assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.entities,model);assert_eq!(a.drawing.sheet.scale,30.);let s=current(&a);assert!(s.svg().contains("width=\"594mm\" height=\"420mm\""));capture_context(&mut a,&ctx,"R18J_zh_a2_committed");
    let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();let mut r=EngCraftDesktopApp::blank();r.replace_document(doc);assert_eq!(r.drawing.sheet.paper(),PaperFormat::A2);assert_eq!(r.drawing.sheet.scale,30.);
    for (paper,wh) in [(PaperFormat::A4,[297.,210.]),(PaperFormat::A3,[420.,297.]),(PaperFormat::A2,[594.,420.]),(PaperFormat::A1,[841.,594.]),(PaperFormat::A0,[1189.,841.])]{let mut sheet=Sheet::default();sheet.paper_format=paper;let scene=Scene::build(&sheet,&[],"",0);assert_eq!(scene.paper.mm(),wh);assert!(scene.views.is_empty());let svg=scene.svg();assert!(svg.contains(&format!("width=\"{}mm\" height=\"{}mm\"",wh[0],wh[1])));assert!(scene.items.iter().any(|i|matches!(&i.ink,Ink::Label(_,_,label) if label==paper.label())));}
    a.export_dir=std::env::temp_dir().join(format!("engos-r18j-{}",Uuid::new_v4()));full_click(&mut a,&ctx,"导出DXF");a.export_sheet(true);assert!(a.export_dir.join("drawing_A2.dxf").exists()&&a.export_dir.join("drawing_A2.svg").exists());
    if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let d=std::path::PathBuf::from(dir);std::fs::copy(a.export_dir.join("drawing_A2.dxf"),d.join("R18J_A2.dxf")).unwrap();std::fs::copy(a.export_dir.join("drawing_A2.svg"),d.join("R18J_A2.svg")).unwrap();std::fs::write(d.join("R18J_A2.ecp"),pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();}
    std::fs::remove_dir_all(&a.export_dir).unwrap();a.drawing.history(false,&mut a.doc);assert_eq!(a.drawing.sheet.paper(),PaperFormat::A3);a.drawing.history(true,&mut a.doc);assert_eq!(a.drawing.sheet.paper(),PaperFormat::A2);println!("R18J real A4→A0 blank paper dimensions, A3→A2 actual 4000/30=133.333mm preserved, A4 fixed oversize refused, actual SVG/DXF + ECP; model unchanged.");
}
#[test]
#[ignore="requires explicit installed Noto CJK font for real mixed-size PDF readback"]
fn r18j_actual_mixed_paper_pdf_preserves_original_frozen_a3(){
    let mut a=fixture();let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"标准三视图");let old=a.drawing.sheet.clone();a.drawing.sheet.scale=50.;a.drawing.sheet.number="A-002".into();a.drawing.sheet.title="原A3源图".into();a.drawing.sheet.author="Reviewer".into();a.drawing.save_change(old,&mut a.doc);a.drawing.group=4;a.drawing.issue_purpose="Original A3 sheet".into();full_click(&mut a,&ctx,"冻结时同时保存原始PDF");full_click(&mut a,&ctx,"预览发图快照");assert!(a.drawing.issue_preview.is_some(),"{}",a.drawing.message);full_click(&mut a,&ctx,"确认冻结快照");let frozen=a.drawing.issue_book.records[0].clone();
    choose(&mut a,&ctx,"A2 · 594 × 420 mm");full_click(&mut a,&ctx,"确认图纸幅面");assert_eq!(a.drawing.issue_book.records[0],frozen);full_click(&mut a,&ctx,"新建图纸");full_click(&mut a,&ctx,"确认新建空白图框");assert_eq!(a.drawing.sheet.paper(),PaperFormat::A3);choose(&mut a,&ctx,"A4 · 297 × 210 mm");full_click(&mut a,&ctx,"确认图纸幅面");full_click(&mut a,&ctx,"标准三视图");let old=a.drawing.sheet.clone();a.drawing.sheet.scale=100.;a.drawing.sheet.number="A-001".into();a.drawing.sheet.title="独立A4工作图".into();a.drawing.sheet.author="Reviewer".into();a.drawing.save_change(old,&mut a.doc);a.export_dir=std::env::temp_dir().join(format!("engos-r18j-pdf-{}",Uuid::new_v4()));
    a.ui_lang=UiLang::EnUs;let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"Drawing PDF");full_click(&mut a,&ctx,"Export drawing book PDF");assert_eq!(a.manager.report.as_ref().unwrap().0,"工程图PDF工作导出");capture_context(&mut a,&ctx,"R18J_en_mixed_pdf");let path=std::fs::read_dir(&a.export_dir).unwrap().filter_map(Result::ok).find(|e|e.file_name().to_string_lossy().starts_with("drawing_pdf_book")).unwrap().path();let m:serde_json::Value=serde_json::from_slice(&std::fs::read(path.join("manifest.json")).unwrap()).unwrap();assert_eq!(m["pages"][0]["paper_mm"],serde_json::json!([297.,210.]));assert_eq!(m["pages"][1]["paper_mm"],serde_json::json!([594.,420.]));assert_eq!(a.drawing.sheet_archive[0].issue_book.records[0],frozen);
    if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let d=std::path::PathBuf::from(dir);std::fs::copy(path.join("drawing.pdf"),d.join("R18J_mixed.pdf")).unwrap();std::fs::copy(path.join("manifest.json"),d.join("R18J_mixed_manifest.json")).unwrap();std::fs::write(d.join("R18J_frozen_original_A3.pdf"),frozen.pdf.as_ref().unwrap().bytes().unwrap()).unwrap();std::fs::write(d.join("R18J_mixed.ecp"),pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();}
    std::fs::remove_dir_all(&a.export_dir).unwrap();println!("R18J actual mixed A4/A2 PDF with independent per-page source and original frozen A3 untouched.");
}
}
