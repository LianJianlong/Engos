//! Vector local paper-space print, with explicit font coverage and verified page sources.
use super::*;
use eng_bundle::sha256_bytes;
use krilla::{Document,geom::Size,page::PageSettings};
use krilla_svg::{SurfaceExt,SvgSettings};
use std::{fs,io::Write,path::{Path,PathBuf},sync::Arc};
use usvg::{fontdb::{Database,Family,Query},roxmltree};
const PT_PER_MM:f32=72./25.4;
const MAX_PDF:usize=8*1024*1024;
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
pub(super) struct FontBasis{family:String,sha256:String,index:u32}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
pub(super) struct PdfArchive{pub(super) font:FontBasis,pub(super) encoded:String}
impl PdfArchive{
    pub(super) fn from_bytes(bytes:&[u8],font:FontBasis)->Self{use base64::Engine;Self{font,encoded:base64::engine::general_purpose::STANDARD.encode(bytes)}}
    pub(super) fn bytes(&self)->Result<Vec<u8>,String>{use base64::Engine;if self.encoded.len()>MAX_PDF*2{return Err("PDF 冻结档案超界".into());}let b=base64::engine::general_purpose::STANDARD.decode(&self.encoded).map_err(|_|"PDF 冻结档案编码无效")?;check_pdf(&b)?;Ok(b)}
}
fn check_pdf(b:&[u8])->Result<(),String>{if b.is_empty()||b.len()>MAX_PDF||!b.starts_with(b"%PDF-")||!b.trim_ascii_end().ends_with(b"%%EOF"){return Err("PDF 字节无效或超出大小限制".into());}Ok(())}
/// Use a verified installed Noto family rather than silently substitute missing
/// CJK glyphs. The file remains on the host; only document font subset is emitted.
fn font_basis(svgs:&[String])->Result<(Database,FontBasis),String>{
    let mut chars=std::collections::BTreeSet::new();
    for svg in svgs{let tree=roxmltree::Document::parse(svg).map_err(|_|"SVG 纸面源无效")?;for text in tree.descendants().filter(|n|n.has_tag_name("text")){for c in text.text().unwrap_or_default().chars(){if !c.is_control(){chars.insert(c);}}}}
    let mut system=Database::new();system.load_system_fonts();
    if let Some(p)=std::env::var_os("ENGOS_PDF_FONT_PATH"){system.load_font_file(p).map_err(|_|"PDF 指定字体不可读取")?;}
    for name in ["Noto Sans CJK SC","Noto Sans SC"]{
        let Some(id)=system.query(&Query{families:&[Family::Name(name)],..Default::default()})else{continue;};
        let candidate=system.with_face_data(id,|data,index|{
            let f=ttf_parser::Face::parse(data,index).ok()?;
            if !matches!(f.permissions(),Some(ttf_parser::Permissions::Installable|ttf_parser::Permissions::Editable|ttf_parser::Permissions::PreviewAndPrint))||!f.is_outline_embedding_allowed()||!f.is_subsetting_allowed(){return None;}
            if chars.iter().any(|c|f.glyph_index(*c).is_none()){return None;}
            Some((data.to_vec(),FontBasis{family:name.into(),sha256:sha256_bytes(data),index}))
        }).flatten();
        if let Some((data,basis))=candidate{let mut db=Database::new();db.load_font_data(data);db.set_sans_serif_family(name);return Ok((db,basis));}
    }
    Err("PDF 需要覆盖全部标签的本机 Noto Sans CJK SC / Noto Sans SC 字体；未生成不完整图纸".into())
}
pub(super) fn render_pdf(svgs:&[String])->Result<(Vec<u8>,FontBasis),String>{
    if svgs.is_empty()||svgs.len()>MAX_BOOK_SHEETS{return Err("PDF 页数超出图纸册范围".into());}
    let (db,font)=font_basis(svgs)?;let opts=usvg::Options{fontdb:Arc::new(db),font_family:font.family.clone(),..Default::default()};
    let mut document=Document::new();
    for source in svgs{
        let xml=roxmltree::Document::parse(source).map_err(|_|"SVG 纸面源无效")?;let root=xml.root_element();
        let paper=PaperFormat::ALL.into_iter().find(|f|{let [w,h]=f.mm();root.attribute("width")==Some(format!("{w}mm").as_str())&&root.attribute("height")==Some(format!("{h}mm").as_str())}).ok_or("当前 PDF 支持已核 A 系列横向纸面；图幅异常")?;
        // Explicit known family for the renderer; original SVG bytes remain the source evidence.
        let input=source.replace("font-family=\"Microsoft YaHei, sans-serif\"",&format!("font-family=\"{}\"",font.family));
        let tree=usvg::Tree::from_str(&input,&opts).map_err(|_|"SVG 转 PDF 失败；未生成文件")?;
        let [w,h]=paper.mm();let size=Size::from_wh(w*PT_PER_MM,h*PT_PER_MM).ok_or("PDF 图幅无效")?;
        let mut page=document.start_page_with(PageSettings::new(size));let mut surface=page.surface();
        if surface.draw_svg(&tree,size,SvgSettings::default()).is_none(){return Err("PDF 矢量绘制失败".into());}
        surface.finish();page.finish();
    }
    let bytes=document.finish().map_err(|e|format!("PDF 生成失败：{e:?}"))?;check_pdf(&bytes)?;Ok((bytes,font))
}

fn write_bundle(base:&Path,name:&str,pdf:&[u8],manifest:&[u8])->Result<PathBuf,String>{
    fs::create_dir_all(base).map_err(|e|e.to_string())?;let dir=base.join(name);
    let expected=[("drawing.pdf",pdf),("manifest.json",manifest)];
    match fs::create_dir(&dir){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{
        for (f,data) in expected{if fs::read(dir.join(f)).map_err(|e|e.to_string())?!=data{return Err("PDF 输出已存在且字节不同；未覆盖".into());}}return Ok(dir);
    },Err(e)=>return Err(e.to_string())}
    let mut created=Vec::new();let result=(||{for (f,data) in expected{let p=dir.join(f);let mut file=fs::OpenOptions::new().create_new(true).write(true).open(&p).map_err(|e|e.to_string())?;created.push(p.clone());file.write_all(data).and_then(|_|file.sync_all()).map_err(|e|e.to_string())?;if fs::read(p).map_err(|e|e.to_string())?!=data{return Err("PDF 文件复核不一致".into());}}Ok(dir.clone())})();
    if result.is_err(){for p in created{let _=fs::remove_file(p);}let _=fs::remove_dir(&dir);}result
}
impl EngCraftDesktopApp{
    pub(super) fn export_drawing_pdf(&mut self,all:bool){
        let result=(||->Result<PathBuf,String>{
            if self.drawing.has_pending_edit()||self.proposal_has_pending(){return Err("存在待确认候选，未写入文件；先完成或取消".into());}
            if self.drawing.issue_error.is_some(){return Err("发图档案完整性异常，禁止覆盖原档案".into());}
            let mut entries=if all{self.drawing.book_entries()}else{vec![self.drawing.active_entry()]};
            if all&&(self.drawing.duplicate_numbers()||entries.iter().any(|e|e.sheet.number.trim().is_empty())){return Err("图纸册PDF需要每张唯一非空图号".into());}
            entries.sort_by(|a,b|a.sheet.number.to_ascii_lowercase().cmp(&b.sheet.number.to_ascii_lowercase()).then(a.id().cmp(&b.id())));
            let mut svgs=Vec::new();let mut pages=Vec::new();
            for e in entries{let d=e.as_drawing();let scene=d.scene(&self.doc,&self.hidden_ids,self.rollback_limit);let issues=self.check_sheet_scene_for(&d,&scene,&self.hidden_ids,self.rollback_limit);
                if !issues.is_empty(){return Err(format!("{}: {}",Drawing::book_label(&e.sheet,e.id()),issues.join("；")));}
                let svg=scene.svg();pages.push(serde_json::json!({"page":pages.len()+1,"sheet_id":e.id(),"number":e.sheet.number,"title":e.sheet.title,"drawing_revision":e.issue_book.revision,"model_revision":self.doc.revision,"source_sha256":d.issue_source(&self.doc,&self.hidden_ids,self.rollback_limit),"svg_sha256":sha256_bytes(svg.as_bytes()),"paper_mm":scene.paper.mm(),"print_scale":"1:1 paper; actual size, no fit","paper_evidence":scene.evidence}));svgs.push(svg);
            }
            let (pdf,font)=render_pdf(&svgs)?;let hash=sha256_bytes(&pdf);let m=serde_json::to_vec_pretty(&serde_json::json!({"kind":"working_drawing_pdf_not_frozen_issue","project_id":self.doc.project_id,"project_code":self.doc.project_code,"pdf_sha256":hash,"font":font,"pages":pages})).map_err(|e|e.to_string())?;
            let n=format!("drawing_pdf_{}_R{}_{}",if all{"book"}else{"sheet"},self.doc.revision,&hash[..12]);write_bundle(&self.export_dir,&n,&pdf,&m)
        })();
        match result{Ok(p)=>{self.drawing.message="PDF 已写入并核对字节；按实际大小100%打印，勿适合纸张".into();self.show_report("工程图PDF工作导出",format!("{}\n{}\n{}",self.drawing.message,p.display(),"工作输出，非冻结发图或专业签章"));},Err(e)=>{self.drawing.message=e.clone();self.show_report("工程图PDF导出阻断",e);}}
    }
}

#[cfg(test)]
mod tests{
use super::*;
use crate::compact_ui_tests::{full_click,capture_context};
fn fixture()->EngCraftDesktopApp{
    let mut a=EngCraftDesktopApp::blank();let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::from_u128(19);e.category=EntityCategory::BimSlab;e.name="R18I 4000×2500×1000".into();e.origin=FixedPoint3D::ORIGIN;e.dims=ExactDimension3D::from_mm(4000,2500,1000);e.cylinder=None;e.openings.clear();e.property_overrides.clear();e.param_bindings=Default::default();e.locked_by=None;a.doc.entities=vec![e];a.recompute_all();a.switch_module(ModuleId::Drawing2D);a
}
fn prepare(a:&mut EngCraftDesktopApp,num:&str,title:&str,scale:f32){let old=a.drawing.sheet.clone();a.drawing.sheet.number=num.into();a.drawing.sheet.title=title.into();a.drawing.sheet.author="审核工程师".into();a.drawing.sheet.scale=scale;a.drawing.save_change(old,&mut a.doc);}
fn pdf_dir(base:&Path,kind:&str)->PathBuf{fs::read_dir(base).unwrap().filter_map(Result::ok).find(|p|p.file_name().to_string_lossy().starts_with(kind)).unwrap().path()}
#[test]
fn r18i_pdf_atomic_rejects_bad_source_and_file_overwrite(){assert!(render_pdf(&[]).is_err());assert!(render_pdf(&["<invalid".into()]).is_err());assert!(check_pdf(b"not a pdf").is_err());let base=std::env::temp_dir().join(format!("engos-r18i-atomic-{}",Uuid::new_v4()));let d=write_bundle(&base,"checked",b"original bytes",b"manifest").unwrap();assert_eq!(write_bundle(&base,"checked",b"original bytes",b"manifest").unwrap(),d);assert!(write_bundle(&base,"checked",b"changed",b"manifest").is_err());assert_eq!(fs::read(d.join("drawing.pdf")).unwrap(),b"original bytes");fs::remove_dir_all(base).unwrap();}
#[test]
#[ignore="requires explicit installed Noto CJK font for real PDF test; run with --ignored"]
fn r18i_actual_pdf_current_book_and_optional_frozen_original(){
    let mut a=fixture();let ctx=egui::Context::default();install_solidworks_theme(&ctx);a.export_dir=std::env::temp_dir().join(format!("engos-r18i-{}",Uuid::new_v4()));
    full_click(&mut a,&ctx,"标准三视图");prepare(&mut a,"GA-002","图纸二 · 4000mm",50.);
    // Freeze original PDF opt-in through actual issue controls.
    a.drawing.group=4;a.drawing.issue_purpose="内部审阅 PDF字节".into();full_click(&mut a,&ctx,"冻结时同时保存原始PDF");full_click(&mut a,&ctx,"预览发图快照");assert!(a.drawing.issue_preview.is_some(),"{}",a.drawing.message);assert!(a.drawing.issue_preview.as_ref().unwrap().pdf.is_some());capture_context(&mut a,&ctx,"R18I_zh_frozen_preview");full_click(&mut a,&ctx,"确认冻结快照");let frozen=a.drawing.issue_book.records[0].clone();assert!(frozen.verify().is_ok());let original=frozen.pdf.as_ref().unwrap().bytes().unwrap();
    full_click(&mut a,&ctx,"导出冻结版");assert_eq!(fs::read(a.export_dir.join(frozen.dirname()).join("drawing.pdf")).unwrap(),original);full_click(&mut a,&ctx,"校验已导出快照");assert!(a.drawing.message.contains("字节校验通过"));
    // Current paper PDF comes from checked current scene, not frozen archive.
    full_click(&mut a,&ctx,"PDF图纸");full_click(&mut a,&ctx,"导出当前图纸PDF");assert_eq!(a.manager.report.as_ref().unwrap().0,"工程图PDF工作导出");capture_context(&mut a,&ctx,"R18I_zh_current_pdf");a.manager.report=None;let single=pdf_dir(&a.export_dir,"drawing_pdf_sheet_");let single_manifest:serde_json::Value=serde_json::from_slice(&fs::read(single.join("manifest.json")).unwrap()).unwrap();assert_eq!(single_manifest["pages"].as_array().unwrap().len(),1);assert_eq!(single_manifest["pdf_sha256"],sha256_bytes(&fs::read(single.join("drawing.pdf")).unwrap()));
    // New blank sheet blocks book publication; existing output remains untouched.
    full_click(&mut a,&ctx,"新建图纸");full_click(&mut a,&ctx,"确认新建空白图框");full_click(&mut a,&ctx,"PDF图纸");full_click(&mut a,&ctx,"导出图纸册PDF");assert_eq!(a.manager.report.as_ref().unwrap().0,"工程图PDF导出阻断");a.manager.report=None;assert!(!fs::read_dir(&a.export_dir).unwrap().filter_map(Result::ok).any(|p|p.file_name().to_string_lossy().starts_with("drawing_pdf_book_")));
    full_click(&mut a,&ctx,"标准三视图");prepare(&mut a,"GA-001","图纸一 · 4000mm",100.);a.ui_lang=UiLang::EnUs;let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"Drawing PDF");full_click(&mut a,&ctx,"Export drawing book PDF");assert_eq!(a.manager.report.as_ref().unwrap().0,"工程图PDF工作导出");capture_context(&mut a,&ctx,"R18I_en_book_pdf");a.manager.report=None;
    let book=pdf_dir(&a.export_dir,"drawing_pdf_book_");let manifest:serde_json::Value=serde_json::from_slice(&fs::read(book.join("manifest.json")).unwrap()).unwrap();assert_eq!(manifest["pages"][0]["number"],"GA-001");assert_eq!(manifest["pages"][1]["number"],"GA-002");assert_eq!(manifest["pages"][0]["paper_mm"],serde_json::json!([420.,297.]));assert_eq!(manifest["pdf_sha256"],sha256_bytes(&fs::read(book.join("drawing.pdf")).unwrap()));
    let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();let mut reopened=EngCraftDesktopApp::blank();reopened.replace_document(doc);assert_eq!(reopened.drawing.sheet_archive[0].issue_book.records[0],frozen);let mut corrupt=frozen.clone();corrupt.pdf.as_mut().unwrap().encoded.push_str("AAAA");assert!(corrupt.verify().is_err());
    if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let d=PathBuf::from(dir);for (source,name) in [(single.join("drawing.pdf"),"R18I_single.pdf"),(single.join("manifest.json"),"R18I_single_manifest.json"),(book.join("drawing.pdf"),"R18I_book.pdf"),(book.join("manifest.json"),"R18I_book_manifest.json"),(a.export_dir.join(frozen.dirname()).join("drawing.pdf"),"R18I_frozen.pdf"),(a.export_dir.join(frozen.dirname()).join("manifest.json"),"R18I_frozen_manifest.json"),(a.export_dir.join(frozen.dirname()).join("drawing.svg"),"R18I_frozen.svg")]{fs::copy(source,d.join(name)).unwrap();}fs::write(d.join("R18I_book.ecp"),pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();}
    fs::remove_dir_all(&a.export_dir).unwrap();println!("R18I genuine single A3 and two-page sorted book PDF, original frozen PDF SHA with ECP, blank page blocked all-book, independent export manifests.");
}
}
