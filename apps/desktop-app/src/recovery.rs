use super::*;
use std::io::Write;
use std::path::Path;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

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
    write_complete(&dir.join(format!("{prefix}.ecp")), &bytes).map_err(|e| e.to_string())?;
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

pub(super) struct Recovery {
    next: Instant,
    worker: Option<JoinHandle<Result<(), String>>>,
    enabled: bool,
    last: Option<u64>,
    in_progress: u64,
}
impl Default for Recovery {
    fn default() -> Self {
        Self {
            next: Instant::now() + Duration::from_secs(120),
            worker: None,
            enabled: true,
            last: None,
            in_progress: 0,
        }
    }
}
impl EngCraftDesktopApp {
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
        } else if ui.button(crate::localize::tr(ui.ctx(),"立即创建恢复副本")).clicked() {
            self.start_backup(true);
        }
        ui.label(crate::localize::tr(ui.ctx(),"恢复将替换当前工作区，并建立独立工程。请先保存当前工作。"));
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
                        if ui.button(crate::localize::tr(ui.ctx(),"确认恢复为独立副本")).clicked() {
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
