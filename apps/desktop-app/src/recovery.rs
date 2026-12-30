use super::*;
use std::io::Write;
use std::path::Path;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Write and sync before publishing; never truncate an existing target.
pub(super) fn write_new(path:&Path,bytes:&[u8])->std::io::Result<()> {
    let tmp=path.with_extension(format!("{}.tmp",Uuid::new_v4()));
    let mut f=std::fs::File::create_new(&tmp)?;
    let result=f.write_all(bytes).and_then(|_|f.sync_all());drop(f);
    // Atomically create a new destination without overwriting an existing file.
    let result=result.and_then(|_|std::fs::hard_link(&tmp,path));
    let _=std::fs::remove_file(tmp);
    result
}
pub(super) fn write_complete(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let mut f = std::fs::File::create_new(&tmp)?;
    let result = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    let result = result.and_then(|_| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "ecp"))
        .collect();
    paths.sort_unstable_by(|a, b| b.cmp(a));
    paths
}

pub(super) fn backup(dir: &Path, doc: ProjectDocument) -> Result<(), String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    doc.project_id.hash(&mut h);
    let key = format!("{:016x}", h.finish());
    let prefix = format!(
        "{}-{}-r{}",
        Utc::now().format("%Y%m%d-%H%M%S-%f"),
        key,
        doc.revision
    );
    let bytes = pack_ecp_bundle(&doc).map_err(|e| e.to_string())?;
    unpack_ecp_bundle(&bytes).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path=dir.join(format!("{prefix}-{}.ecp",Uuid::new_v4()));
    write_new(&path, &bytes).map_err(|e| e.to_string())?;
    // Verify actual persisted bytes before any old recovery file is rotated.
    let actual=std::fs::read(&path).map_err(|e|e.to_string())?;
    if actual!=bytes{return Err("恢复副本写入后字节不一致".into());}
    unpack_ecp_bundle(&actual).map_err(|e|e.to_string())?;
    let marker = format!("-{key}-r");
    for old in files(dir)
        .into_iter()
        .filter(|p| p.file_name().unwrap().to_string_lossy().contains(&marker))
        .skip(5)
    {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

#[derive(Clone)]
struct WorkspaceGuard {action:&'static str,reasons:Vec<&'static str>,error:Option<String>}
pub(super) struct Recovery {
    next: Instant,
    worker: Option<JoinHandle<Result<(), String>>>,
    enabled: bool,
    last: Option<u64>,
    in_progress: u64,
    guard:Option<WorkspaceGuard>,
    save_warning:Option<Vec<&'static str>>,
    close_allowed:bool,
    pristine:Option<String>,
}
impl Default for Recovery {
    fn default() -> Self {
        Self {
            next: Instant::now() + Duration::from_secs(120),
            worker: None,
            enabled: true,
            last: None,
            in_progress: 0,
            guard:None,save_warning:None,close_allowed:false,pristine:None,
        }
    }
}
impl EngCraftDesktopApp {
    pub(super) fn remember_pristine_blank(&mut self){
        self.recovery.pristine=serde_json::to_vec(&self.export_snapshot()).ok().map(|b|eng_bundle::sha256_bytes(&b));
    }
    pub(super) fn clear_workspace_blank_marker(&mut self){self.recovery.pristine=None;}
    pub(super) fn prepare_workspace_transition(&mut self,action:&'static str)->Result<(),String>{
        let reasons=self.collaboration_pending();
        self.recovery.save_warning=None;
        if !reasons.is_empty(){
            self.recovery.guard=Some(WorkspaceGuard{action,reasons,error:None});
            return Err("存在未确认工作候选，操作已阻止".into());
        }
        // Finish a running recovery copy first, avoiding simultaneous rotation.
        if let Some(worker)=self.recovery.worker.take(){
            let result=worker.join().map_err(|_|"自动备份线程异常".to_string()).and_then(|v|v);
            if let Err(e)=result{self.recovery.guard=Some(WorkspaceGuard{action,reasons:vec![],error:Some(e.clone())});return Err("当前工程保护失败，操作已阻止".into());}
            self.recovery.last=Some(self.recovery.in_progress);
        }
        let doc=self.export_snapshot();
        let fingerprint=serde_json::to_vec(&doc).ok().map(|b|eng_bundle::sha256_bytes(&b));
        if self.recovery.pristine.is_some() && self.recovery.pristine==fingerprint{self.recovery.guard=None;self.recovery.save_warning=None;return Ok(());}
        if let Err(e)=backup(&self.export_dir.join(".engos-recovery"),doc){
            self.recovery.guard=Some(WorkspaceGuard{action,reasons:vec![],error:Some(e)});
            return Err("当前工程保护失败，操作已阻止".into());
        }
        self.recovery.guard=None;self.recovery.save_warning=None;
        Ok(())
    }
    pub(super) fn request_workspace_close(&mut self,ctx:&egui::Context){
        if self.recovery.close_allowed{return;}
        match self.prepare_workspace_transition("关闭软件"){
            Ok(())=>{self.recovery.close_allowed=true;ctx.send_viewport_cmd(egui::ViewportCommand::Close);}
            Err(e)=>self.notify(e,true),
        }
    }
    /// Root native close event must use the same guard as both menu actions.
    pub(super) fn handle_workspace_close_event(&mut self,ctx:&egui::Context)->bool{
        if !ctx.input(|i|i.viewport().close_requested()){return false;}
        if self.recovery.close_allowed{return true;}
        match self.prepare_workspace_transition("关闭软件"){
            Ok(())=>{self.recovery.close_allowed=true;true}
            Err(e)=>{ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);ctx.request_repaint();self.notify(e,true);false}
        }
    }
    pub(super) fn show_save_omissions(&mut self)->bool{
        let reasons=self.collaboration_pending();
        self.recovery.save_warning=None;
        if reasons.is_empty(){false}else{self.recovery.save_warning=Some(reasons);self.notify("已保存已确认工程；仍有候选未保存",true);true}
    }
    pub(super) fn workspace_close_approved(&self)->bool{self.recovery.close_allowed}
    pub(super) fn workspace_guard_window(&mut self,ctx:&egui::Context){
        if let Some(reasons)=self.recovery.save_warning.clone(){
            let mut open=true;let mut dismiss=false;
            egui::Window::new(crate::localize::tr(ctx,"保存范围")).id(egui::Id::new("workspace-save-scope")).collapsible(false).resizable(false).open(&mut open).anchor(egui::Align2::CENTER_CENTER,egui::vec2(0.,0.)).show(ctx,|ui|{
              ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"已保存已确认工程；仍有候选未保存"));
              for reason in reasons{ui.label(format!("• {}",crate::localize::tr(ui.ctx(),reason)));}
              ui.label(crate::localize::tr(ui.ctx(),"请确认或取消工作候选，再保存。"));
              dismiss=crate::icons::action_button(ui,crate::icons::SwIcon::Previous,"返回工作区",true,false).clicked();
            });
            if !open||dismiss{self.recovery.save_warning=None;}
        }
        let Some(g)=self.recovery.guard.clone()else{return};
        let mut open=true;let mut dismiss=false;
        egui::Window::new(crate::localize::tr(ctx,"工作区保护")).id(egui::Id::new("workspace-transition-guard")).collapsible(false).resizable(false).open(&mut open).anchor(egui::Align2::CENTER_CENTER,egui::vec2(0.,0.)).show(ctx,|ui|{
            ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"操作已阻止，当前工程未替换"));
            ui.label(crate::localize::tr(ui.ctx(),g.action));
            for reason in g.reasons{ui.label(format!("• {}",crate::localize::tr(ui.ctx(),reason)));}
            if let Some(e)=&g.error{ui.label(crate::localize::tr(ui.ctx(),"无法创建已验证恢复副本"));ui.label(crate::localize::tr_message(ui.ctx(),e));}
            else{ui.label(crate::localize::tr(ui.ctx(),"请返回相应模块确认或取消工作候选，再重试。"));}
            ui.small(crate::localize::tr(ui.ctx(),"普通保存仅保存已确认工程；表单候选可能不在恢复副本内。"));
            dismiss=crate::icons::action_button(ui,crate::icons::SwIcon::Previous,"返回工作区",true,false).clicked();
        });
        if !open||dismiss{self.recovery.guard=None;}
    }
    fn start_backup(&mut self, force: bool) {
        use std::hash::{Hash, Hasher};
        if self.recovery.worker.is_some() {
            return;
        }
        let doc = self.recovery_snapshot();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let Ok(payload) = serde_json::to_vec(&doc) else {
            self.notify("恢复副本序列化失败", true);
            return;
        };
        payload.hash(&mut h);
        let stamp = h.finish();
        if !force && self.recovery.last == Some(stamp) {
            return;
        }
        let dir = self.export_dir.join(".engos-recovery");
        self.recovery.in_progress = stamp;
        self.recovery.worker = Some(std::thread::spawn(move || backup(&dir, doc)));
    }
    pub(super) fn recovery_tick(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if let Some(task) = self.recovery.worker.as_ref() {
            if !task.is_finished() {
                ctx.request_repaint_after(Duration::from_millis(250));
                return;
            }
            match self.recovery.worker.take().unwrap().join() {
                Ok(Ok(())) => {
                    self.recovery.last = Some(self.recovery.in_progress);
                }
                Ok(Err(e)) => self.notify(format!("自动备份失败 {e}"), true),
                Err(_) => self.notify("自动备份线程异常", true),
            }
        }
        if self.recovery.enabled {
            if now >= self.recovery.next {
                self.recovery.next = now + Duration::from_secs(120);
                self.start_backup(false);
            }
            ctx.request_repaint_after(if self.recovery.worker.is_some() {
                Duration::from_millis(250)
            } else {
                self.recovery.next.saturating_duration_since(now)
            });
        }
    }

    pub(super) fn recover(&mut self, path: &Path) -> Result<bool, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let (_, mut doc) = unpack_ecp_bundle(&bytes).map_err(|e| e.to_string())?;
        let draft = std::mem::take(&mut doc.recovery_cad_draft);
        // Validate the working draft before replacing the current workspace.
        let recovered = if draft.is_null() { None } else {
            Some(crate::cad::Cad::from_recovery(&doc, draft)?)
        };
        let had_draft = recovered.is_some();
        self.prepare_workspace_transition("打开恢复副本")?;
        let id = Uuid::new_v4();
        doc.project_id = id.to_string();
        self.sync.detach();
        self.replace_document(doc);
        if let Some(cad) = recovered {
            if self.active_module != ModuleId::Sketch { self.switch_module(ModuleId::Sketch); }
            self.cad = cad;
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
        }
        self.project_file = format!("recovered-{id}.ecp");
        self.welcome_open = false;
        Ok(had_draft)
    }

    pub(super) fn recovery_menu(&mut self, ui: &mut Ui) {
        ui.checkbox(
            &mut self.recovery.enabled,
            crate::localize::tr(ui.ctx(),"每两分钟备份变更 · 每工程保留五份"),
        );
        if self.recovery.worker.is_some() {
            ui.spinner();
        } else if crate::icons::action_button(ui,crate::icons::SwIcon::SaveDisk,"立即创建恢复副本",true,false).clicked() {
            let omitted=self.collaboration_pending();
            self.start_backup(true);
            if !omitted.is_empty(){self.notify("恢复副本仅包含已确认工程及可恢复工作草图；其他未确认候选不包含",true);}
        }
        ui.label(crate::localize::tr(ui.ctx(),"恢复将建立独立工程；先确认候选并创建当前工程恢复副本。"));
        let paths = files(&self.export_dir.join(".engos-recovery"));
        if paths.is_empty() {
            ui.label(crate::localize::tr(ui.ctx(),"暂无恢复副本"));
        }
        egui::ScrollArea::vertical()
            .max_height(280.)
            .show(ui, |ui| {
                for path in paths {
                    let name = path.file_stem().unwrap().to_string_lossy();
                    ui.menu_button(name.to_string(), |ui| {
                        if crate::icons::action_button(ui,crate::icons::SwIcon::Copy,"确认恢复为独立副本",true,false).clicked() {
                            match self.recover(&path) {
                                Ok(true) => self.notify("已恢复未提交工作草图；工程修订未变，请先应用草图再保存新文件", false),
                                Ok(false) => self.notify("已恢复，请保存新文件", false),
                                Err(e) => self.notify(e, true),
                            }
                            ui.close_menu();
                        }
                    });
                }
            });
    }
}
#[test]
fn recovery_rolls_and_never_replaces_source() {
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let mut a = EngCraftDesktopApp::initial();
    let source = a.doc.project_id.clone();
    for rev in 1..=6 {
        a.doc.revision = rev;
        backup(&dir, a.export_snapshot()).unwrap();
    }
    let paths = files(&dir);
    assert_eq!(paths.len(), 5);
    a.export_dir=dir.join("project");
    a.start_project();
    a.recover(&paths[0]).unwrap();
    assert_ne!(a.doc.project_id, source);
    assert_eq!(a.doc.revision, 6);
    assert!(a.project_file.starts_with("recovered-"));
    write_complete(&paths[0], b"bad").unwrap();
    let old = a.project_file.clone();
    assert!(a.recover(&paths[0]).is_err());
    assert_eq!(a.project_file, old);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
mod workspace_safety_tests {
 use super::*;
 use crate::compact_ui_tests::{capture,click,full_click};
 fn isolated()->(EngCraftDesktopApp,PathBuf){
  let mut a=EngCraftDesktopApp::initial();let dir=std::env::temp_dir().join(format!("engos-safety-{}",Uuid::new_v4()));
  std::fs::create_dir_all(&dir).unwrap();a.export_dir=dir.clone();a.project_file="current.ecp".into();(a,dir)
 }
 fn fresh_ctx()->egui::Context{let ctx=egui::Context::default();install_solidworks_theme(&ctx);ctx}
 fn native_close(a:&mut EngCraftDesktopApp)->(bool,Vec<egui::ViewportCommand>){
  let ctx=fresh_ctx();let mut input=egui::RawInput::default();
  input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close);
  let mut allow=false;let out=ctx.run(input,|ctx|{allow=a.handle_workspace_close_event(ctx);});
  (allow,out.viewport_output.get(&egui::ViewportId::ROOT).unwrap().commands.clone())
 }
 #[test]
 fn actual_file_menus_guard_pending_save_backup_open_new_and_native_close(){
  let (mut a,dir)=isolated();
  a.doc.entities[0].name="Synthetic source 客户原名".into();a.recompute_all();
  let target=project::blank_document();let tid=target.project_id.clone();let raw=pack_ecp_bundle(&target).unwrap();
  write_new(&dir.join("target.ecp"),&raw).unwrap();
  assert!(write_new(&dir.join("target.ecp"),b"overwrite").is_err());assert_eq!(std::fs::read(dir.join("target.ecp")).unwrap(),raw);
  a.switch_module(ModuleId::Costing);
  click(&mut a,"费用规则");click(&mut a,"编辑费用规则");
  assert!(a.fee_pending());
  a.props_sync_selected_profile();assert!(a.props_state.loaded_profile_id.is_some());a.props_state.density="invalid".into();assert!(a.material_has_pending());
  let before=serde_json::to_value(a.export_snapshot()).unwrap();
  let ctx=fresh_ctx();
  full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"新建");full_click(&mut a,&ctx,"新建空白工程");full_click(&mut a,&ctx,"确认新建");
  assert!(a.recovery.guard.as_ref().unwrap().reasons.contains(&"费用规则草稿"));assert!(a.recovery.guard.as_ref().unwrap().reasons.contains(&"材料草稿"));
  assert_eq!(serde_json::to_value(a.export_snapshot()).unwrap(),before);capture(&mut a,"Safety_zh_new_blocked");
  a.ui_lang=UiLang::EnUs;capture(&mut a,"Safety_en_new_blocked");a.ui_lang=UiLang::ZhCn;a.recovery.guard=None;
  // Normal save writes the committed snapshot only and lists *both* omitted drafts.
  a.export_format("ecp");let actual=unpack_ecp_bundle(&std::fs::read(dir.join("current.ecp")).unwrap()).unwrap().1;
  assert_eq!(serde_json::to_value(actual).unwrap(),before);assert_eq!(a.recovery.save_warning.as_ref().unwrap().len(),2);capture(&mut a,"Safety_zh_partial_save");a.recovery.save_warning=None;
  let ctx=fresh_ctx();full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"打开工程包 / 最近文件");full_click(&mut a,&ctx,"target.ecp");full_click(&mut a,&ctx,"确认打开");
  assert!(a.recovery.guard.is_some());assert_ne!(a.doc.project_id,tid);a.recovery.guard=None;
  let external_dir=dir.join(".engos-recovery");std::fs::create_dir_all(&external_dir).unwrap();let recovery_file=external_dir.join("explicit-recovery.ecp");write_new(&recovery_file,&raw).unwrap();
  let ctx=fresh_ctx();full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"自动备份与恢复");full_click(&mut a,&ctx,"explicit-recovery");full_click(&mut a,&ctx,"确认恢复为独立副本");assert!(a.recovery.guard.is_some());assert!(a.fee_pending()&&a.material_has_pending());a.recovery.guard=None;
  let (allow,commands)=native_close(&mut a);assert!(!allow);assert!(commands.contains(&egui::ViewportCommand::CancelClose));assert!(a.recovery.guard.is_some());
  capture(&mut a,"Safety_zh_native_close_blocked");a.recovery.guard=None;
  let ctx=fresh_ctx();full_click(&mut a,&ctx,"窗口");full_click(&mut a,&ctx,"关闭当前窗口");full_click(&mut a,&ctx,"确认保护并关闭");assert!(!a.recovery.close_allowed);assert!(a.recovery.guard.is_some());a.recovery.guard=None;
  let ctx=fresh_ctx();full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"退出");full_click(&mut a,&ctx,"确认退出");assert!(!a.recovery.close_allowed);assert!(a.recovery.guard.is_some());a.recovery.guard=None;
  a.props_cancel_material_edits();a.switch_module(ModuleId::Costing);click(&mut a,"费用规则");click(&mut a,"取消费用草稿");assert!(a.collaboration_pending().is_empty());
  // Intentional open preserves current committed file in verified rotating recovery.
  let ctx=fresh_ctx();full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"打开工程包 / 最近文件");full_click(&mut a,&ctx,"target.ecp");full_click(&mut a,&ctx,"确认打开");
  assert_eq!(a.doc.project_id,tid);assert_eq!(std::fs::read(dir.join("target.ecp")).unwrap(),raw);
  let backups=files(&dir.join(".engos-recovery"));assert_eq!(backups.len(),2);let source_backup=backups.iter().find(|p|**p!=recovery_file).unwrap().clone();
  let recovered=unpack_ecp_bundle(&std::fs::read(&source_backup).unwrap()).unwrap().1;assert_eq!(serde_json::to_value(recovered).unwrap(),before);
  // Recovery creates a new project ID and restores source unchanged apart from identity.
  a.recover(&source_backup).unwrap();assert_ne!(a.doc.project_id,tid);assert_eq!(a.doc.entities[0].name,"Synthetic source 客户原名");
  assert!(a.project_file.starts_with("recovered-"));capture(&mut a,"Safety_zh_recovered");
  let (allow,commands)=native_close(&mut a);assert!(allow);assert!(!commands.contains(&egui::ViewportCommand::CancelClose));
  std::fs::remove_dir_all(dir).unwrap();
 }
 #[test]
 fn failed_protection_refuses_replacement_and_pristine_blank_needs_no_backup(){
  let (mut a,dir)=isolated();let before=a.doc.clone();let bad=dir.join("blocked");std::fs::write(&bad,b"not a directory").unwrap();a.export_dir=bad;
  a.start_project();assert_eq!(serde_json::to_value(&a.doc).unwrap(),serde_json::to_value(before).unwrap());assert!(a.recovery.guard.as_ref().unwrap().error.is_some());capture(&mut a,"Safety_zh_backup_failed");
  let (allow,commands)=native_close(&mut a);assert!(!allow);assert!(commands.contains(&egui::ViewportCommand::CancelClose));
  let mut pristine=EngCraftDesktopApp::blank();pristine.export_dir=dir.join("blocked");let id=pristine.doc.project_id.clone();pristine.start_project();assert_ne!(pristine.doc.project_id,id);assert!(pristine.recovery.guard.is_none());
  std::fs::remove_dir_all(dir).unwrap();
 }
}
