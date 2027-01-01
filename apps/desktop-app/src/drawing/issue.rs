//! Append-only local drawing issue snapshots. Not an external signature/approval.
use super::*;
use eng_bundle::sha256_bytes;
use std::{fs,io::Write,path::{Path,PathBuf}};

const MAX_ISSUES:usize=32;
const MAX_ARCHIVE_BYTES:usize=16*1024*1024;
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
pub(in crate::drawing) struct IssueManifest{
    id:Uuid,sequence:u32,sheet_id:Uuid,drawing_revision:u64,model_revision:u32,project_id:String,project_code:String,
    number:String,title:String,author:String,purpose:String,created_at:String,source_sha256:String,
    source_entities:Vec<(Uuid,String,String)>,manual_dimensions:usize,svg_sha256:String,dxf_sha256:String,
    #[serde(default,skip_serializing_if="Option::is_none")]pdf_sha256:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]pdf_font:Option<pdf::FontBasis>,
}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
pub(super) struct IssueRecord{pub(super) manifest:IssueManifest,pub(super) manifest_sha256:String,pub(super) svg:String,pub(super) dxf:String,#[serde(default,skip_serializing_if="Option::is_none")]pub(super) pdf:Option<pdf::PdfArchive>}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub(super) struct IssueBook{sheet_id:Uuid,pub(super) revision:u64,pub(super) records:Vec<IssueRecord>}
impl Default for IssueBook{
    fn default()->Self{Self{sheet_id:Uuid::new_v4(),revision:0,records:vec![]}}
}
fn digest<T:Serialize>(v:&T)->String{
    // Serialize via Value's sorted map representation, including HashMap-based entity fields.
    sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).expect("serializable issue state")).expect("serializable issue state"))
}
impl IssueBook{
    pub(super) fn load(value:&serde_json::Value)->(Self,Option<String>){
        let Some(raw)=value.get("issue_book") else{return (Self::default(),None)};
        let checked=serde_json::from_value::<Self>(raw.clone()).map_err(|e|e.to_string()).and_then(|b|{b.validate()?;Ok(b)});
        match checked{Ok(b)=>(b,None),Err(e)=>(Self::default(),Some(e))}
    }
    pub(super) fn id(&self)->Uuid{self.sheet_id}
    pub(super) fn issue_bytes(&self)->usize{self.records.iter().map(|r|r.archive_bytes()).sum()}
    pub(super) fn validate(&self)->Result<(),String>{
        if self.records.len()>MAX_ISSUES || self.records.iter().map(|r|r.archive_bytes()).sum::<usize>()>MAX_ARCHIVE_BYTES{return Err("档案超过容量限制".into());}
        let mut previous=0;
        let mut ids=HashSet::new();
        for (i,r) in self.records.iter().enumerate(){
            if r.manifest.sheet_id!=self.sheet_id||r.manifest.sequence!=i as u32+1||r.manifest.drawing_revision<previous||r.manifest.drawing_revision>self.revision||!ids.insert(r.manifest.id){return Err("档案身份、顺序或修订号异常".into());}
            r.verify()?;previous=r.manifest.drawing_revision;
        }Ok(())
    }
    pub(super) fn advance(&mut self){self.revision=self.revision.saturating_add(1);}
}
impl IssueRecord{
    fn archive_bytes(&self)->usize{self.svg.len()+self.dxf.len()+self.pdf.as_ref().map_or(0,|p|p.encoded.len())}
    pub(super) fn verify(&self)->Result<(),String>{
        if self.manifest_sha256!=digest(&self.manifest) || self.manifest.svg_sha256!=sha256_bytes(self.svg.as_bytes()) ||self.manifest.dxf_sha256!=sha256_bytes(self.dxf.as_bytes()){return Err("快照摘要与原始字节不符".into());}
        match (&self.pdf,&self.manifest.pdf_sha256,&self.manifest.pdf_font){
            (None,None,None)=>{},(Some(p),Some(h),Some(f)) if &p.font==f&&sha256_bytes(&p.bytes()?)==*h=>{},_=>return Err("PDF 快照摘要或字体依据不一致".into())
        }
        Ok(())
    }
    pub(super) fn dirname(&self)->String{format!("drawing_issue_I{:03}_{}",self.manifest.sequence,self.manifest.id)}
    fn manifest_bytes(&self)->Vec<u8>{serde_json::to_vec_pretty(&serde_json::json!({"manifest":self.manifest,"manifest_sha256":self.manifest_sha256})).expect("serializable issue manifest")}
    fn files(&self)->Result<Vec<(&'static str,Vec<u8>)>,String>{let mut a=vec![("manifest.json",self.manifest_bytes()),("drawing.svg",self.svg.as_bytes().to_vec()),("drawing.dxf",self.dxf.as_bytes().to_vec())];if let Some(p)=&self.pdf{a.push(("drawing.pdf",p.bytes()?));}Ok(a)}
    fn verify_files(&self,base:&Path)->Result<PathBuf,String>{
        self.verify()?;let dir=base.join(self.dirname());
        for (name,expected) in self.files()?{
            let path=dir.join(name);if fs::read(&path).map_err(|e|format!("{name}: {e}"))?!=expected{return Err(format!("{name} 字节与冻结版不符"));}
        }Ok(dir)
    }
    fn export(&self,base:&Path)->Result<PathBuf,String>{
        self.verify()?;fs::create_dir_all(base).map_err(|e|e.to_string())?;
        let dir=base.join(self.dirname());
        match fs::create_dir(&dir){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>return self.verify_files(base),Err(e)=>return Err(e.to_string())}
        // Exclusive creation avoids replacing any prior export. Roll back only our own files.
        let mut created=Vec::new();
        let write_result=(||{
            for (name,data) in self.files()?{
                let path=dir.join(name);
                let mut file=fs::OpenOptions::new().create_new(true).write(true).open(&path).map_err(|e|e.to_string())?;
                created.push(path);file.write_all(&data).and_then(|_|file.sync_all()).map_err(|e|e.to_string())?;
            }self.verify_files(base)
        })();
        if write_result.is_err(){for path in created{let _=fs::remove_file(path);}let _=fs::remove_dir(&dir);}
        write_result
    }
}
/// Historic snapshots are evidence, not live model dependencies.
pub(crate) fn has_live_entity_reference(doc:&ProjectDocument,id:Uuid)->bool{
    if doc.drawing.is_null(){return false;}
    let has=|s:&Sheet|s.scope==Some(id)||s.marks.iter().any(|m|m.anchors.iter().any(|a|a.entity==Some(id)));
    let Ok(s)=serde_json::from_value::<Sheet>(doc.drawing.clone())else{return true};
    if has(&s){return true;}
    if doc.drawing.get("sheet_archive").is_some(){
        let (active,error)=IssueBook::load(&doc.drawing);if error.is_some(){return true;}
        match Drawing::load_archive(&doc.drawing,&active){Ok(a)=>a.iter().any(|s|has(&s.sheet)),Err(_)=>true}
    }else{false}
}
#[derive(Clone,Copy)]
pub(super) enum Action{Preview,Confirm,Cancel,Export,Verify}
impl Drawing{
    pub(super) fn issue_source(&self,doc:&ProjectDocument,hidden:&HashSet<Uuid>,limit:usize)->String{digest(&(&doc.project_id,&doc.project_code,doc.revision,&self.sheet,&self.list(doc,hidden,limit)))}
    pub(super) fn issue_palette(&mut self,ui:&mut Ui,current_source:&str)->Option<Action>{
        ui.strong(crate::localize::tr(ui.ctx(),"发图修订 · 冻结档案"));
        ui.label(crate::localize::tr_message(ui.ctx(),format!("工作图纸 D{} · 历史快照 {}",self.issue_book.revision,self.issue_book.records.len())));
        if let Some(e)=&self.issue_error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("档案损坏，禁止覆盖：{e}")));return None;}
        ui.small(crate::localize::tr(ui.ctx(),"冻结为本地审计快照，不代表外部签发或专业签章。"));
        if let Some(last)=self.issue_book.records.last(){
            ui.small(crate::localize::tr(ui.ctx(),if last.manifest.source_sha256==current_source&&last.manifest.drawing_revision==self.issue_book.revision{"当前工作图与最后冻结快照来源一致"}else{"工作图或模型已变化；原冻结快照保持不变"}));
        }
        ui.label(crate::localize::tr(ui.ctx(),"发图目的 / 变更说明"));
        ui.add(egui::TextEdit::singleline(&mut self.issue_purpose).char_limit(120));
        ui.checkbox(&mut self.manual_ack,crate::localize::tr(ui.ctx(),"已人工核对所有手工尺寸"));
        ui.checkbox(&mut self.issue_include_pdf,crate::localize::tr(ui.ctx(),"冻结时同时保存原始PDF"));
        if crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"预览发图快照",true,false).clicked(){return Some(Action::Preview);}
        if let Some(p)=&self.issue_preview{
            let m=&p.manifest;
            let current=m.source_sha256==current_source&&m.drawing_revision==self.issue_book.revision&&m.purpose==self.issue_purpose.trim()&&(m.manual_dimensions==0||self.manual_ack)&&self.issue_include_pdf==p.pdf.is_some();
            ui.colored_label(if current{SW_BLUE}else{SW_ERR},format!("{} I{:03} · D{} / R{}",crate::localize::tr(ui.ctx(),if current{"待确认"}else{"预览已过期"}),m.sequence,m.drawing_revision,m.model_revision));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("图号 {} · {} · {} 个来源",m.number,m.title,m.source_entities.len())));
            ui.small(format!("SVG SHA-256 {}…", &m.svg_sha256[..16]));
            ui.small(format!("DXF SHA-256 {}…", &m.dxf_sha256[..16]));
            if let Some(h)=&m.pdf_sha256{ui.small(format!("PDF SHA-256 {}…",&h[..16]));}
            if crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"确认冻结快照",true,false).clicked(){return Some(Action::Confirm);}
            if crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消发图预览",true,false).clicked(){return Some(Action::Cancel);}
        }
        ui.separator();ui.strong(crate::localize::tr(ui.ctx(),"不可由撤销、新建或模型修改覆盖的历史"));
        for (i,r) in self.issue_book.records.iter().enumerate().rev(){
            let m=&r.manifest;
            if ui.selectable_label(self.selected_issue==Some(i),format!("I{:03} · D{} / R{} · {}",m.sequence,m.drawing_revision,m.model_revision,m.number)).clicked(){self.selected_issue=Some(i);}
        }
        if let Some(r)=self.selected_issue.and_then(|i|self.issue_book.records.get(i)){
            ui.label(format!("{} · {}",r.manifest.purpose,r.manifest.created_at));
            ui.small(format!("SVG {}… / DXF {}…", &r.manifest.svg_sha256[..12],&r.manifest.dxf_sha256[..12]));
            ui.small(if r.manifest.pdf_sha256.is_some(){crate::localize::tr(ui.ctx(),"含冻结原始PDF") }else{crate::localize::tr(ui.ctx(),"此历史快照没有原始PDF，不补造历史")});
            if crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"导出冻结版",true,false).clicked(){return Some(Action::Export);}
            if crate::icons::action_button(ui,crate::icons::SwIcon::RuleBolt,"校验已导出快照",true,false).clicked(){return Some(Action::Verify);}
        }
        if !self.message.is_empty(){ui.label(crate::localize::tr_message(ui.ctx(),&self.message));}
        None
    }
}
impl EngCraftDesktopApp{
    fn issue_candidate(&self,id:Uuid,created_at:String,reuse_pdf:Option<pdf::PdfArchive>)->Result<IssueRecord,String>{
        let d=&self.drawing;
        if let Some(e)=&d.issue_error{return Err(e.clone());}
        if d.issue_book.records.len()>=MAX_ISSUES{return Err("冻结档案已达32份上限；不覆盖历史".into());}
        let scene=d.scene(&self.doc,&self.hidden_ids,self.rollback_limit);
        let mut issues=self.check_sheet_scene(&scene);
        if [&d.sheet.number,&d.sheet.title,&d.sheet.author].iter().any(|s|s.trim().is_empty()){issues.push("请填写图号、图名、制图人".into());}
        if d.issue_purpose.trim().is_empty(){issues.push("请填写发图目的".into());}
        let mut manual=0;
        for m in d.sheet.marks.iter().filter(|m|m.kind==Tool::Dim){
            if m.anchors.iter().all(|a|a.binding.is_some()){}else if m.anchors.iter().all(|a|a.entity.is_none()){manual+=1;}else{issues.push("旧式近似尺寸须重新取点复核".into());}
        }
        if manual>0&&!d.manual_ack{issues.push("手工尺寸需人工核对确认".into());}
        if !issues.is_empty(){return Err(issues.join("；"));}
        let list=d.list(&self.doc,&self.hidden_ids,self.rollback_limit);
        if list.iter().any(|e|e.is_reference_geometry()){return Err("图纸包含参照几何，实体发布范围待核 / Reference geometry requires review before issue".into());}
        let source_sha256=d.issue_source(&self.doc,&self.hidden_ids,self.rollback_limit);
        let sequence=d.issue_book.records.len() as u32+1;
        let mut frozen=scene;
        // Outside title cells, but inside printable border; same bytes in both formats.
        frozen.text(TEXT,if d.sheet.frame_style==FrameStyle::ProfessionalA3{frozen.footer_stamp()}else{pos2(210.,12.)},2.5,format!("I{sequence:03} · D{} / R{} · 冻结快照",d.issue_book.revision,self.doc.revision));
        let svg=frozen.svg();let dxf=frozen.dxf();
        let pdf=if d.issue_include_pdf{if let Some(p)=reuse_pdf{Some(p)}else{let (b,font)=pdf::render_pdf(&[svg.clone()])?;Some(pdf::PdfArchive::from_bytes(&b,font))}}else{None};
        let pdf_sha256=pdf.as_ref().map(|p|p.bytes().map(|b|sha256_bytes(&b))).transpose()?;
        let pdf_font=pdf.as_ref().map(|p|p.font.clone());let bytes=svg.len()+dxf.len()+pdf.as_ref().map_or(0,|p|p.encoded.len());
        if d.issue_book.issue_bytes()+bytes>MAX_ARCHIVE_BYTES{return Err("冻结档案超过16 MiB上限；不覆盖历史".into());}
        if d.book_issue_bytes()+bytes>MAX_BOOK_ISSUE_BYTES{return Err("图纸册冻结档案超过32 MiB；不覆盖历史".into());}
        let manifest=IssueManifest{id,sequence,sheet_id:d.issue_book.sheet_id,drawing_revision:d.issue_book.revision,model_revision:self.doc.revision,
            project_id:self.doc.project_id.clone(),project_code:self.doc.project_code.clone(),number:d.sheet.number.clone(),title:d.sheet.title.clone(),
            author:d.sheet.author.clone(),purpose:d.issue_purpose.trim().into(),created_at,source_sha256,
            source_entities:list.iter().map(|e|(e.id,eng_bundle::model_geometry_sha256(e),eng_qto::measure_entity_exact(e).net_volume_m3.to_string())).collect(),manual_dimensions:manual,
            svg_sha256:sha256_bytes(svg.as_bytes()),dxf_sha256:sha256_bytes(dxf.as_bytes()),pdf_sha256,pdf_font};
        Ok(IssueRecord{manifest_sha256:digest(&manifest),manifest,svg,dxf,pdf})
    }
    pub(super) fn run_issue_action(&mut self,action:Action){
        let result=match action{
            Action::Preview=>{if self.drawing.has_pending_edit()||self.proposal_has_pending(){Err("请先完成或取消图纸候选；原候选保留".into())}else{self.issue_candidate(Uuid::new_v4(),Utc::now().to_rfc3339(),None).map(|r|{self.drawing.issue_preview=Some(r);"预览已生成，尚未冻结".into()})}},
            Action::Confirm=>(||{
                if self.drawing.mark_pending()||self.proposal_has_pending(){return Err("请先完成或取消图纸候选；原候选保留".into());}
                let preview=self.drawing.issue_preview.clone().ok_or("请先预览")?;
                preview.verify()?;
                if self.drawing.issue_include_pdf!=preview.pdf.is_some(){return Err("PDF 冻结选择已变化，须重新预览".into());}
                let now=self.issue_candidate(preview.manifest.id,preview.manifest.created_at.clone(),preview.pdf.clone())?;
                if preview!=now{return Err("预览已过期：图纸或模型输入已变化，请重新预览".into());}
                self.drawing.issue_book.records.push(preview);self.drawing.selected_issue=Some(self.drawing.issue_book.records.len()-1);
                self.drawing.issue_preview=None;self.drawing.sync(&mut self.doc);Ok("已冻结本地快照；请保存工程包".into())
            })(),
            Action::Cancel=>{self.drawing.issue_preview=None;Ok("预览已取消；历史未变化".into())},
            Action::Export|Action::Verify=>{
                if self.drawing.issue_error.is_some(){Err("档案已损坏，禁止导出".into())}
                else{self.drawing.selected_issue.and_then(|i|self.drawing.issue_book.records.get(i)).ok_or_else(||"请选择历史快照".into()).and_then(|r|if matches!(action,Action::Export){r.export(&self.export_dir)}else{r.verify_files(&self.export_dir)}).map(|p|format!("字节校验通过：{}",p.file_name().unwrap_or_default().to_string_lossy()))}
            }
        };
        match result{Ok(msg)=>{self.drawing.message=msg.clone();self.notify(msg,false);},Err(e)=>{self.drawing.message=e.clone();self.notify(e,true);}}
    }
}
