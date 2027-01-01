use super::*;
mod version_review;
mod task_register;
mod access;
mod handoff;
use argon2::{password_hash::SaltString, Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use rand_core::OsRng;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, PartialEq, Default)]
enum Page {
    #[default]
    Account,
    Project,
    History,
    Tasks,
    Access,
    Handoff,
    TaskReview,
}

#[derive(Default)]
pub(super) struct Sync {
    db: Option<Connection>,
    user: String,
    login: String,
    password: String,
    token: String,
    base: Option<(String, i64)>,
    note: String,
    message: String,
    page: Page,
    confirm: bool,
    last_poll: Option<Instant>,
    head: i64,
    head_digest:Option<String>,
    owner: String,
    mine: bool,
    history: Vec<String>,
    versions:version_review::VersionUi,
    pull_preview:Option<version_review::Comparison>,
    tasks:task_register::TaskUi,
    access:access::AccessUi,
    handoff:handoff::HandoffUi,
    task_review:task_register::TaskReviewUi,
}

/// Keep the original Windows data directory; use the standard per-user
/// application-data location on macOS and Linux. Never fall back to cwd.
fn storage_dir_for(platform:&str,home:Option<PathBuf>,local:Option<PathBuf>,xdg:Option<PathBuf>)->Result<PathBuf>{
    let absolute=|p:Option<PathBuf>|p.filter(|p|p.is_absolute());
    let base=match platform{
        "windows"=>absolute(local).ok_or("找不到本地应用数据目录")?,
        "macos"=>absolute(home).ok_or("找不到用户主目录")?.join("Library").join("Application Support"),
        "linux"=>match absolute(xdg){Some(p)=>p,None=>absolute(home).ok_or("找不到用户主目录")?.join(".local").join("share")},
        _=>return Err("当前平台没有受支持的本地协同目录".into())
    };
    Ok(base.join("EngCraftOS"))
}
fn local_sync_dir()->Result<PathBuf>{
    storage_dir_for(std::env::consts::OS,std::env::var_os("HOME").map(PathBuf::from),std::env::var_os("LOCALAPPDATA").map(PathBuf::from),std::env::var_os("XDG_DATA_HOME").map(PathBuf::from))
}
fn open_local_database(dir:&std::path::Path)->Result<Connection>{
    let mut builder=std::fs::DirBuilder::new();builder.recursive(true);
    #[cfg(unix)] {use std::os::unix::fs::DirBuilderExt;builder.mode(0o700);}
    builder.create(dir)?;
    let path=dir.join("sync.sqlite3");
    let mut options=std::fs::OpenOptions::new();options.create_new(true).write(true);
    #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    match options.open(&path){Ok(_)=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.into())}
    let db=Connection::open(path)?;init(&db)?;Ok(db)
}
fn init(db: &Connection) -> Result<()> {
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute_batch("BEGIN IMMEDIATE")?;
    let result=(||->Result<()>{
      db.execute_batch("
      CREATE TABLE IF NOT EXISTS backups(project TEXT,author TEXT, data BLOB, stamp TEXT DEFAULT CURRENT_TIMESTAMP, sha256 TEXT);
      CREATE TABLE IF NOT EXISTS accounts(name TEXT PRIMARY KEY, hash TEXT NOT NULL);
      CREATE TABLE IF NOT EXISTS collaboration_access(project TEXT PRIMARY KEY,owner TEXT NOT NULL,epoch INTEGER NOT NULL);
      CREATE TABLE IF NOT EXISTS collaboration_members(project TEXT NOT NULL,account TEXT NOT NULL,role TEXT NOT NULL CHECK(role IN ('editor','reviewer')),PRIMARY KEY(project,account));
      CREATE TABLE IF NOT EXISTS collaboration_access_events(project TEXT NOT NULL,epoch INTEGER NOT NULL,actor TEXT NOT NULL,target TEXT NOT NULL,previous_role TEXT NOT NULL,new_role TEXT NOT NULL,note TEXT NOT NULL,stamp TEXT NOT NULL,PRIMARY KEY(project,epoch));
      CREATE TABLE IF NOT EXISTS leases(project TEXT PRIMARY KEY, token TEXT, author TEXT, expires INTEGER);
      CREATE TABLE IF NOT EXISTS snapshots(project TEXT, version INTEGER, data BLOB NOT NULL, sha256 TEXT,
          PRIMARY KEY(project,version));
      CREATE TABLE IF NOT EXISTS collaboration_review_responses(project TEXT NOT NULL,task TEXT NOT NULL,request TEXT PRIMARY KEY,response_sha TEXT NOT NULL UNIQUE,data BLOB NOT NULL,local_actor TEXT NOT NULL,basis TEXT NOT NULL,stamp TEXT NOT NULL);
      CREATE TABLE IF NOT EXISTS collaboration_review_requests(project TEXT NOT NULL,task TEXT NOT NULL,request TEXT PRIMARY KEY,task_event_sha TEXT NOT NULL,recipient TEXT NOT NULL,manifest TEXT NOT NULL,package_sha TEXT NOT NULL,exporter TEXT NOT NULL,stamp TEXT NOT NULL,UNIQUE(project,task,task_event_sha,recipient));
      CREATE TABLE IF NOT EXISTS collaboration_task_events(project TEXT NOT NULL,task TEXT NOT NULL,seq INTEGER NOT NULL,body TEXT NOT NULL,sha256 TEXT NOT NULL,PRIMARY KEY(project,task,seq));
      CREATE TABLE IF NOT EXISTS snapshot_notes(project TEXT NOT NULL,version INTEGER NOT NULL,author TEXT NOT NULL,revision INTEGER NOT NULL,note TEXT NOT NULL,sha256 TEXT NOT NULL,stamp TEXT NOT NULL,note_sha256 TEXT NOT NULL,PRIMARY KEY(project,version));
      CREATE TABLE IF NOT EXISTS activity(project TEXT, author TEXT, detail TEXT,
          stamp TEXT DEFAULT (datetime('now','localtime')));")?;
      // Legacy local databases retain their original bytes; null digest means
      // earlier archives were not protected by a stored byte digest.
      for (table,alter) in [("snapshots","ALTER TABLE snapshots ADD COLUMN sha256 TEXT"),("backups","ALTER TABLE backups ADD COLUMN sha256 TEXT")]{
        let mut stmt=db.prepare(&format!("PRAGMA table_info({table})"))?;
        let names=stmt.query_map([],|r|r.get::<_,String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;drop(stmt);
        if !names.iter().any(|n|n=="sha256"){db.execute(alter,[])?;}
      }
      Ok(())
    })();
    match result{Ok(())=>{db.execute_batch("COMMIT")?;Ok(())},Err(e)=>{let _=db.execute_batch("ROLLBACK");Err(e)}}
}
fn checked_bundle(data:&[u8],digest:Option<&str>,key:&str)->Result<ProjectDocument>{
    if digest.is_some_and(|s|s!=eng_bundle::sha256_bytes(data)){return Err("共享档案字节摘要不匹配，未替换工程".into());}
    let (_,doc)=unpack_ecp_bundle(data)?;
    if doc.project_id!=key{return Err("项目编号不匹配".into());}
    if !doc.recovery_cad_draft.is_null(){return Err("共享档案包含恢复草稿，拒绝替换".into());}
    Ok(doc)
}

fn latest(db: &Connection, key: &str) -> rusqlite::Result<i64> {
    db.query_row(
        "SELECT COALESCE(MAX(version),0) FROM snapshots WHERE project=?",
        [key],
        |r| r.get(0),
    )
}

impl Sync {
    fn connect(&mut self) -> Result<()> {
        if self.db.is_none() {
            self.db=Some(open_local_database(&local_sync_dir()?)?);
        }
        Ok(())
    }

    fn authenticate(&mut self, register: bool) -> Result<()> {
        if !self.user.is_empty(){return Err("请先退出当前账号".into());}
        let password = std::mem::take(&mut self.password);
        let name = self.login.trim().to_owned();
        if name.is_empty()
            || name.chars().count() > 32
            || name.chars().any(char::is_control)
            || !(8..=128).contains(&password.chars().count())
        {
            return Err("账号需 1–32 个字符，密码需8–128个字符".into());
        }
        self.connect()?;
        let db = self.db.as_ref().unwrap();
        let engine = Argon2::default();
        if register {
            let hash = engine
                .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
                .map_err(|_| "无法创建密码摘要")?
                .to_string();
            if db.execute(
                "INSERT OR IGNORE INTO accounts VALUES (?,?)",
                params![name, hash],
            )? == 0
            {
                return Err("该账号已注册".into());
            }
        } else {
            let hash: String = db
                .query_row("SELECT hash FROM accounts WHERE name=?", [&name], |r| {
                    r.get(0)
                })
                .optional()?
                .ok_or("账号或密码错误")?;
            engine
                .verify_password(
                    password.as_bytes(),
                    &PasswordHash::new(&hash).map_err(|_| "账号数据损坏")?,
                )
                .map_err(|_| "账号或密码错误")?;
        }
        self.user = name;
        self.token = Uuid::new_v4().to_string();
        self.page = Page::Project;
        self.last_poll = None;
        Ok(())
    }

    fn refresh(&mut self, key: &str) -> Result<()> {
        if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}
        let db = self.db.as_ref().ok_or("请先登录")?;
        if let Err(e)=access::require(db,key,&self.user,false){self.head=0;self.head_digest=None;self.owner.clear();self.mine=false;self.history.clear();self.versions=Default::default();self.pull_preview=None;self.confirm=false;return Err(e);}
        self.head = latest(db, key)?;
        self.head_digest=db.query_row("SELECT sha256 FROM snapshots WHERE project=? AND version=?",params![key,self.head],|r|r.get::<_,Option<String>>(0)).optional()?.flatten();
        (self.owner, self.mine) = db
            .query_row(
                "SELECT author,token=? FROM leases WHERE project=? AND expires>unixepoch()",
                params![self.token, key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .unwrap_or_default();
        let mut stmt = db.prepare(
            "SELECT stamp,author,detail FROM activity WHERE project=? ORDER BY rowid DESC LIMIT 50",
        )?;
        self.history = stmt
            .query_map([key], |r| {
                Ok(format!(
                    "{}  {}\n{}",
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(())
    }

    fn version(&self, key: &str) -> i64 {
        self.base
            .as_ref()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| *v)
            .unwrap_or(0)
    }

    // One writer per project. Check the lease and version inside the same write transaction.
    fn apply(&mut self, doc: &ProjectDocument, action: Action) -> Result<()> {
        let key = &doc.project_id;
        let base = self.version(key);
        if self.user.is_empty()||self.token.is_empty() {
            return Err("请先登录".into());
        }
        if key.trim().is_empty(){return Err("项目编号不匹配".into());}
        if matches!(action,Action::Publish|Action::Comment)&&(self.note.trim().is_empty()||self.note.chars().count()>500){return Err("请填写1–500字修改说明或留言".into());}
        if matches!(action,Action::Publish)&&!doc.recovery_cad_draft.is_null(){return Err("共享档案包含恢复草稿，拒绝签入".into());}
        let tx = self
            .db
            .as_mut()
            .ok_or("未连接")?
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        access::require(&tx,key,&self.user,matches!(action,Action::Checkout|Action::Publish|Action::Release))?;
        let head = latest(&tx, key)?;
        let detail = match action {
            Action::Checkout => {
                if head != base {
                    return Err("共享版本有更新，请先拉取".into());
                }
                if tx.execute("INSERT INTO leases VALUES (?,?,?,unixepoch()+1800)
                    ON CONFLICT(project) DO UPDATE SET token=excluded.token, author=excluded.author,
                    expires=excluded.expires WHERE leases.expires<=unixepoch() OR leases.token=excluded.token",
                    params![key,self.token,self.user])?==0 {return Err("其他会话正在编辑".into())}
                format!("签出或续期 V{head} · 30 分钟")
            }
            Action::Release | Action::Publish => {
                if tx.execute(
                    "DELETE FROM leases WHERE project=? AND token=? AND expires>unixepoch()",
                    params![key, self.token],
                )? == 0
                {
                    return Err("请先签出，或重新获取已过期的编辑锁".into());
                }
                if matches!(action, Action::Publish) {
                    if head != base {
                        return Err("版本冲突，已阻止覆盖".into());
                    }
                    let version=head.checked_add(1).ok_or("共享版本编号已达上限")?;
                    let data = pack_ecp_bundle(doc)?;
                    let digest=eng_bundle::sha256_bytes(&data);
                    checked_bundle(&data,Some(&digest),key)?;
                    tx.execute(
                        "INSERT INTO snapshots(project,version,data,sha256) VALUES (?,?,?,?)",
                        params![key,version,data,digest],
                    )?;
                    let stamp=Utc::now().to_rfc3339();
                    let note_sha=version_review::note_digest(key,version,&self.user,doc.revision,self.note.trim(),&stamp,&digest);
                    tx.execute("INSERT INTO snapshot_notes(project,version,author,revision,note,sha256,stamp,note_sha256) VALUES (?,?,?,?,?,?,?,?)",params![key,version,self.user,doc.revision,self.note.trim(),digest,stamp,note_sha])?;
                    format!("签入 V{}  {}", version, self.note.trim())
                } else {
                    "释放编辑锁".into()
                }
            }
            Action::Comment => {
                if self.note.trim().is_empty() {
                    return Err("请填写留言".into());
                }
                format!("V{base} 留言 · {}", self.note.trim())
            }
        };
        tx.execute(
            "INSERT INTO activity(project,author,detail) VALUES (?,?,?)",
            params![key, self.user, detail],
        )?;
        tx.commit()?;
        if matches!(action, Action::Publish) {
            self.base = Some((key.clone(), head + 1));
        }
        if matches!(action, Action::Publish | Action::Comment) {
            self.note.clear();
        }
        self.last_poll = None;
        self.message = detail;
        Ok(())
    }

    #[cfg(test)]
    fn pull(&mut self,current:&ProjectDocument)->Result<ProjectDocument>{self.pull_verified(current,None)}
    fn pull_verified(&mut self, current: &ProjectDocument,expected:Option<&version_review::Comparison>) -> Result<ProjectDocument> {
        if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}
        if !current.recovery_cad_draft.is_null(){return Err("当前工程有恢复草稿，拒绝拉取".into());}
        let key=&current.project_id;
        let tx=self.db.as_mut().ok_or("请先登录")?.transaction_with_behavior(TransactionBehavior::Immediate)?;
        access::require(&tx,key,&self.user,false)?;
        let (version,data,digest):(i64,Vec<u8>,Option<String>)=tx.query_row(
            "SELECT version,data,sha256 FROM snapshots WHERE project=? ORDER BY version DESC LIMIT 1",[key],
            |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))
        ).optional()?.ok_or("目前没有共享版本")?;
        let doc=checked_bundle(&data,digest.as_deref(),key)?;
        if let Some(p)=expected{
            if !p.matches_pull(current,version,&data){return Err("拉取预览已过期：本地工程或共享版本已变化；重新对比".into());}
            let (_,side)=version_review::checked_version(&tx,key,version)?;
            if p.target!=side{return Err("拉取预览已过期：版本来源记录已变化；重新对比".into());}
        }
        let backup=pack_ecp_bundle(current)?;let backup_digest=eng_bundle::sha256_bytes(&backup);checked_bundle(&backup,Some(&backup_digest),key)?;
        tx.execute("INSERT INTO backups(project,author,data,sha256) VALUES (?,?,?,?)",params![key,self.user,backup,backup_digest])?;
        // Pulling replaces the local committed copy. Never retain a lease on
        // the replaced base, and never touch another session's lease.
        tx.execute("DELETE FROM leases WHERE project=? AND token=?",params![key,self.token])?;
        let detail=if digest.is_some(){format!("已拉取 V{version}，字节摘要已核验，原工程已备份")}else{format!("已拉取旧版 V{version}；仅核验ECP状态摘要，原工程已备份")};
        tx.execute("INSERT INTO activity(project,author,detail) VALUES (?,?,?)",params![key,self.user,detail])?;
        tx.commit()?;self.base=Some((key.clone(),version));self.message=detail;self.last_poll=None;Ok(doc)
    }

    fn export_backup(&self,key:&str,dir:&std::path::Path)->Result<PathBuf>{
        if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}
        let db=self.db.as_ref().ok_or("请先登录")?;
        access::require(db,key,&self.user,false)?;
        let (data,digest):(Vec<u8>,Option<String>)=db.query_row(
            "SELECT data,sha256 FROM backups WHERE project=? AND author=? ORDER BY rowid DESC LIMIT 1",params![key,self.user],|r|Ok((r.get(0)?,r.get(1)?))
        ).optional()?.ok_or("当前账号还没有备份")?;
        checked_bundle(&data,digest.as_deref(),key)?;
        std::fs::create_dir_all(dir)?;let file=dir.join(format!("backup-{}.ecp",Uuid::new_v4()));
        recovery::write_complete(&file,&data)?;Ok(file)
    }

    fn logout(&mut self) -> Result<()> {
        if self.tasks.pending(){return Err("先确认或取消协同任务候选，再退出账号".into());}
        if self.access.pending(){return Err("先确认或取消项目授权候选".into());}
        if self.handoff.pending(){return Err("先确认或取消离线交接候选".into());}
        if self.task_review.pending(){return Err("先确认或取消离线任务审阅候选".into());}
        if let Some(db) = &self.db {
            db.execute("DELETE FROM leases WHERE token=?", [&self.token])?;
        }
        *self = Self::default();
        Ok(())
    }
}

impl Drop for Sync {
    fn drop(&mut self) {
        if let Some(db) = &self.db {
            let _ = db.execute("DELETE FROM leases WHERE token=?", [&self.token]);
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Checkout,
    Publish,
    Release,
    Comment,
}

impl Sync {
    pub(super) fn detach(&mut self) {
        if let Some(db) = &self.db {
            let _ = db.execute("DELETE FROM leases WHERE token=?", [&self.token]);
        }
        self.base = None;
        self.last_poll = None;
        self.confirm = false;
        self.pull_preview=None;self.versions=Default::default();self.tasks=Default::default();self.access=Default::default();self.handoff=Default::default();self.task_review=Default::default();
    }

    fn run(&mut self, doc: &ProjectDocument, action: Action) {
        self.confirm = false;self.pull_preview=None;
        if let Err(e) = self.apply(doc, action) {
            self.message = e.to_string();
        }
    }

    fn tab(&mut self, page: Page) {
        self.confirm = false;self.pull_preview=None;
        self.page = if self.user.is_empty() {
            Page::Account
        } else {
            page
        };
        self.last_poll = None;
    }
}

impl EngCraftDesktopApp {
    /// Authoritative guard shared by all entry points. Treat incomplete working
    /// transactions and edited existing parameters/materials as local work,
    /// never silently omit them from a published or replacement snapshot.
    pub(super) fn collaboration_pending(&self)->Vec<&'static str>{
        let mut out=Vec::new();
        if self.active_command==ActiveCommand::ExtrudeBoss{out.push("当前编辑命令");}
        if self.cad_job.is_some(){out.push("CAD交换后台任务");}
        if self.sketch_has_draft()||self.pending_sketch_edit()||self.unconfirmed_feature(){out.push("草图或特征候选");}
        if self.doc.params.defs.iter().any(|(k,v)|self.param_drafts.get(k).is_some_and(|s|s!=&v.expression)){out.push("未应用方程式");}
        if self.drawing.has_pending_edit(){out.push("工程图候选");}
        if self.material_has_pending(){out.push("材料草稿");}
        if self.manager.has_pending_edit(){out.push("构件或赋码事务");}
        if self.assembly_state.has_pending_edit()||self.instance_has_pending_preview(){out.push("装配事务");}
        if self.fem_pending(){out.push("FEM算例候选");}
        if self.external_pending()||self.activity_has_pending(){out.push("施工场景或活动候选");}
        if self.qto_rule_pending(){out.push("计量规则候选");}
        if self.fee_pending(){out.push("费用规则草稿");}
        if self.price_basis_pending(){out.push("计价依据草稿");}
        if self.audit_rule_pending(){out.push("审计规则草稿");}
        if self.audit_snapshot_pending(){out.push("审计证据候选");}
        if self.nrm_delivery_pending(){out.push("NRM2交付审阅候选");}
        if self.steel_delivery_pending(){out.push("WS15加工审阅候选");}
        if self.audit_issue_pending(){out.push("整改记录候选");}
        if self.vo_has_pending(){out.push("VO基准候选");}
        if self.nrm_vo_pending(){out.push("NRM2变更候选");}
        if self.steel_vo_pending(){out.push("WS15加工变更候选");}
        if self.steel_change_pending(){out.push("WS15变更审核候选");}
        if self.ve_has_pending(){out.push("材料比选候选");}
        if self.vertical_tank_pending(){out.push("立罐参数草稿");}
        if self.box_girder_pending(){out.push("箱梁参数草稿");}
        if self.proposal_has_pending(){out.push("建模提案候选");}
        if self.sync.tasks.pending(){out.push("协同任务候选");}
        if self.sync.access.pending(){out.push("项目授权候选");}
        if self.sync.handoff.pending(){out.push("离线交接候选");}
        if self.sync.task_review.pending(){out.push("离线任务审阅候选");}
        out
    }
    fn sync_guard(&mut self)->bool{
        if self.collaboration_pending().is_empty(){return true;}
        self.sync.message="存在未确认工作候选，先确认或取消；共享版本未改变".into();self.sync.confirm=false;self.sync.pull_preview=None;false
    }
    fn sync_execute(&mut self,action:Action){
        if matches!(action,Action::Publish)&&!self.sync_guard(){return;}
        let doc=self.export_snapshot();self.sync.run(&doc,action);
    }
    fn sync_request_pull(&mut self){
        if !self.sync_guard(){return;}
        self.sync.tab(Page::Project);
        let current=self.export_snapshot();
        match self.sync.prepare_pull(&current){
            Ok(p)=>{self.sync.pull_preview=Some(p);self.sync.confirm=true;self.sync.message="已生成拉取对比；确认指定共享版本".into();}
            Err(e)=>self.sync.message=e.to_string(),
        }
    }
    fn sync_confirm_pull(&mut self){
        if !self.sync.confirm{return;}
        if !self.sync_guard(){return;}
        self.sync.confirm=false;
        let Some(expected)=self.sync.pull_preview.take()else{self.sync.message="缺少有效拉取预览".into();return;};
        let current=self.export_snapshot();
        match self.sync.pull_verified(&current,Some(&expected)){
            Ok(doc)=>{self.replace_document(doc);self.switch_module(ModuleId::SyncOperation);},
            Err(e)=>self.sync.message=e.to_string()
        }
    }

    pub(super) fn sync_ribbon(&mut self, ui: &mut egui::Ui) {
        let mut action=None;let mut pull=false;
        let s = &mut self.sync;
        for (page, icon, title) in [
            (Page::Account, SwIcon::AssemblyMates, "协同账号"),
            (Page::Project, SwIcon::OpenFolder, "共享工程"),
            (Page::History, SwIcon::SearchGlass, "协作记录"),
            (Page::Tasks, SwIcon::RuleBolt, "任务与留言"),
            (Page::Access, SwIcon::Lock, "项目成员权限"),
            (Page::Handoff, SwIcon::Copy, "离线版本交接"),
            (Page::TaskReview, SwIcon::ProbeSensor, "离线任务审阅"),
        ] {
            if sw_ribbon_btn(ui, icon, title, s.page == page).clicked() {
                s.tab(page);
            }
        }
        ui.separator();
        ui.add_enabled_ui(!s.user.is_empty(), |ui| {
            if sw_ribbon_btn(ui, SwIcon::RebuildTrafficLight, "拉取最新", false).clicked() {
                pull=true;
            }
            if sw_ribbon_btn(ui, SwIcon::SketchText, "签出编辑", s.mine).clicked() {
                s.tab(Page::Project);
                action=Some(Action::Checkout);
            }
            if sw_ribbon_btn(ui, SwIcon::SaveDisk, "签入版本", false).clicked() {
                s.tab(Page::Project);
                action=Some(Action::Publish);
            }
            if sw_ribbon_btn(ui, SwIcon::ExportArrow, "释放锁", false).clicked() {
                s.tab(Page::Project);
                action=Some(Action::Release);
            }
        });
        if pull{self.sync_request_pull();}
        if let Some(action)=action{self.sync_execute(action);}
    }

    pub(super) fn sync_panel(&mut self, ctx: &egui::Context) {
        let pending=self.collaboration_pending();let blocked=!pending.is_empty();
        let s = &mut self.sync;
        let key = &self.doc.project_id;
        let mut action=None;let mut request_pull=false;let mut confirm_pull=false;let mut locate=None;
        if !s.user.is_empty() {
            ctx.request_repaint_after(Duration::from_secs(2));
            if s.last_poll
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
            {
                if let Err(e) = s.refresh(key) {
                    s.message = e.to_string();
                }
                s.last_poll = Some(Instant::now());
            }
        }
        egui::SidePanel::left("sync_operations").default_width(276.).width_range(235.0..=400.0).show(ctx,|ui|{
            ui.add_space(8.);
            let mut page=match s.page{Page::Account=>0,Page::Project=>1,Page::History=>2,Page::Tasks=>3,Page::Access=>4,Page::Handoff=>5,Page::TaskReview=>6};let nodes=[crate::compact_ui::TreeEntry::new(0,"账号",SwIcon::TreePart),crate::compact_ui::TreeEntry::new(1,"共享工程",SwIcon::OpenFolder),crate::compact_ui::TreeEntry::new(2,"协作记录",SwIcon::SearchGlass),crate::compact_ui::TreeEntry::new(3,"任务与留言",SwIcon::RuleBolt),crate::compact_ui::TreeEntry::new(4,"项目成员权限",SwIcon::Lock),crate::compact_ui::TreeEntry::new(5,"离线版本交接",SwIcon::Copy),crate::compact_ui::TreeEntry::new(6,"离线任务审阅",SwIcon::ProbeSensor)];
            ui.add_enabled_ui(!s.user.is_empty(),|ui|{if crate::compact_ui::tree(ui,"协同",if matches!(s.page,Page::Tasks|Page::History){&nodes[..4]}else if matches!(s.page,Page::Handoff|Page::TaskReview){&nodes[..]}else{&nodes[..5]},&mut page){s.tab([Page::Account,Page::Project,Page::History,Page::Tasks,Page::Access,Page::Handoff,Page::TaskReview][page]);}});

            ui.small(crate::localize::tr(ui.ctx(),"本机协同（同一系统用户；非网络共享）"));
            if let Ok(dir)=local_sync_dir(){ui.small(crate::localize::tr(ui.ctx(),"本机数据目录")).on_hover_text(dir.display().to_string());}
            if blocked{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"未确认工作候选"));for reason in &pending{ui.small(crate::localize::tr(ui.ctx(),reason));}}
            ui.separator();
            ScrollArea::vertical().id_salt("sync_body").show(ui,|ui|{
                if s.user.is_empty(){
                    ui.strong(crate::localize::tr(ui.ctx(),"登录协同账号"));
                    ui.add(egui::TextEdit::singleline(&mut s.login).hint_text(crate::localize::tr(ui.ctx(),"账号")).char_limit(32));
                    ui.add(egui::TextEdit::singleline(&mut s.password).password(true).hint_text(crate::localize::tr(ui.ctx(),"密码，至少 8 个字符")).char_limit(128));
                    ui.horizontal(|ui|{
                        for (title,register) in [("登录",false),("注册并登录",true)]{
                            if crate::icons::action_button(ui,if register{SwIcon::NewDoc}else{SwIcon::Lock},title,true,false).clicked(){
                                s.message=match s.authenticate(register){Ok(())=>"已登录".into(),Err(e)=>e.to_string()};
                            }
                        }
                    });

                }else{
                    ui.horizontal(|ui|{
                        ui.colored_label(SW_BLUE,&s.user);
                        if crate::icons::action_button(ui,SwIcon::ExportArrow,"退出账号",true,false).clicked(){
                            if let Err(e)=s.logout(){s.message=e.to_string();}
                        }
                    });
                    if s.user.is_empty(){return}
                    ui.strong(&self.doc.project_name);
                    let role=s.db.as_ref().and_then(|db|access::role(db,key,&s.user).ok()).unwrap_or(access::Role::None);
                    if s.page==Page::TaskReview{s.task_review_panel(ui,key,&self.export_dir,pending.iter().any(|r|*r!="离线任务审阅候选"));ui.colored_label(SW_BLUE,crate::localize::tr_message(ui.ctx(),&s.message));return;}
                    if s.page==Page::Handoff{s.handoff_panel(ui,key,&self.export_dir,role);ui.colored_label(SW_BLUE,crate::localize::tr_message(ui.ctx(),&s.message));return;}
                    if role!=access::Role::Open&&matches!(s.page,Page::Account|Page::Project){ui.label(crate::localize::tr(ui.ctx(),role.label()));}
                    if role==access::Role::None{
                        ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"非项目成员，无权读取或操作共享工程"));
                        if s.access.pending() {s.access_panel(ui,key,role);}
                        if s.tasks.pending(){s.task_panel(ui,&self.doc,&self.export_dir);}
                        return;
                    }
                    if s.page==Page::Access{s.access_panel(ui,key,role);ui.colored_label(SW_BLUE,crate::localize::tr_message(ui.ctx(),&s.message));return;}
                    ui.small(crate::localize::tr_message(ui.ctx(),format!("{}  ·  本地 V{}  /  共享 V{}",key,s.version(key),s.head)));
                    if s.head>0{ui.small(crate::localize::tr(ui.ctx(),if s.head_digest.is_some(){"共享档案摘要已记录"}else{"旧版档案无字节摘要"}));}
                    if role==access::Role::Reviewer{ui.small(crate::localize::tr(ui.ctx(),"审阅者无权签出或签入项目"));}else if s.mine {ui.colored_label(if blocked{SW_ERR}else{SW_BLUE},crate::localize::tr(ui.ctx(),if blocked{"已签出 · 暂不可签入"}else{"已签出 · 当前窗口可签入"}));}
                    else if s.owner.is_empty(){ui.label(crate::localize::tr(ui.ctx(),"可签出"));}
                    else{ui.label(crate::localize::tr_message(ui.ctx(),format!("{} 已签出 · 本地副本可编辑",s.owner)));}
                    ui.separator();

                    if s.page==Page::Account {
                        ui.colored_label(SW_MUTED,crate::localize::tr(ui.ctx(),"退出前签入或另存"));
                    }
                    if matches!(s.page,Page::Project|Page::Account) {
                        if s.head>s.version(key){ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"有新版本，请先拉取再签出。"));}
                        ui.horizontal_wrapped(|ui|{
                            if crate::icons::action_button(ui,SwIcon::RebuildTrafficLight,"拉取最新",s.head>0 && !blocked,false).clicked(){request_pull=true;}
                            if crate::icons::action_button(ui,if s.mine{SwIcon::Reopen}else{SwIcon::SketchText},if s.mine{"续期 30 分钟"}else{"签出编辑"},role.can_write(),s.mine).clicked(){action=Some(Action::Checkout);}
                            if crate::icons::action_button(ui,SwIcon::ExportArrow,"释放锁",s.mine,false).clicked(){action=Some(Action::Release);}
                        });
                        if s.confirm {
                            ui.group(|ui|{
                                ui.label(crate::localize::tr(ui.ctx(),"将先完整备份已提交工程，再替换为已预览指定版本。"));
                                if let Some(p)=&s.pull_preview{version_review::summary_ui(ui,p);if s.head!=p.target.version{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"共享版本已变化，请取消并重新对比"));}}
                                ui.horizontal(|ui|{
                                    if crate::icons::action_button(ui,SwIcon::CheckOk,"确认拉取",!blocked,false).clicked(){
                                        confirm_pull=true;
                                    }
                                    if crate::icons::action_button(ui,SwIcon::ClearX,"取消拉取预览",true,false).clicked(){s.confirm=false;s.pull_preview=None;}
                                });
                            });
                        }
                        ui.small(crate::localize::tr(ui.ctx(),"编辑锁 · 30min"));
                    }
                    if s.page==Page::Tasks{locate=s.task_panel(ui,&self.doc,&self.export_dir);}else{
                    ui.add(egui::TextEdit::multiline(&mut s.note).desired_rows(3).char_limit(500).hint_text(crate::localize::tr(ui.ctx(),"填写修改说明或协作留言")));
                    ui.horizontal(|ui|{
                        if crate::icons::action_button(ui,SwIcon::SaveDisk,"签入并释放锁",role.can_write() && s.mine && !blocked,false).clicked(){action=Some(Action::Publish);}
                        if crate::icons::action_button(ui,SwIcon::NoteAnnotation,"发送留言",true,false).clicked(){action=Some(Action::Comment);}
                    });}
                }
                ui.colored_label(SW_BLUE,crate::localize::tr_message(ui.ctx(),&s.message));
                if s.page==Page::History{
                    s.version_review_ui(ui,&self.doc,&self.export_dir);
                    if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出本人最近一次拉取前的工程包",true,false).clicked(){
                        s.message=match s.export_backup(key,&self.export_dir){
                            Ok(p)=>format!("备份已导出到 {}",p.display()),Err(e)=>e.to_string()
                        };
                    }
                    for entry in &s.history {ui.separator();if let Some((head,detail))=entry.split_once("\n"){ui.label(head);ui.label(crate::localize::tr_message(ui.ctx(),detail));}else{ui.label(entry);}}
                }
            });
        });
        if request_pull{self.sync_request_pull();}
        if confirm_pull{self.sync_confirm_pull();}
        if let Some(action)=action{self.sync_execute(action);}
        if let Some(scope)=locate{self.locate_task_scope(scope);}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_accounts_exchange_real_ecp_and_block_conflicts() -> Result<()> {
        let path = std::env::temp_dir().join(format!("engcraft-test-{}.db", Uuid::new_v4()));
        let account = |name: &str| -> Result<Sync> {
            let mut session = Sync::default();
            let db = Connection::open(&path)?;
            init(&db)?;
            session.db = Some(db);
            session.login = name.into();
            session.password = "temporary-test-pass".into();
            session.authenticate(true)?;
            Ok(session)
        };
        let mut a = account("Alice")?;
        let mut b = account("Bob")?;
        let mut doc = seed::build_seed_project();
        let key = doc.project_id.clone();
        a.apply(&doc, Action::Checkout)?;
        b.refresh(&key)?;
        assert_eq!(b.owner, "Alice");
        assert!(!b.mine);
        assert!(b.apply(&doc, Action::Checkout).is_err());
        b.note="synthetic denied publish".into();assert!(b.apply(&doc, Action::Publish).is_err());
        doc.entities[0].name = "checked in by Alice".into();
        a.note="synthetic first publish".into();a.apply(&doc, Action::Publish)?;
        assert!(b.apply(&doc, Action::Checkout).is_err());
        let mut copy = b.pull(&seed::build_seed_project())?;
        assert_eq!(copy.entities[0].name, doc.entities[0].name);
        let backup = b.export_backup(&key, &std::env::temp_dir())?;
        let (_, previous) = unpack_ecp_bundle(&std::fs::read(&backup)?)?;
        assert_ne!(previous.entities[0].name, doc.entities[0].name);
        std::fs::remove_file(backup)?;
        b.apply(&copy, Action::Checkout)?;
        copy.entities[0].name = "updated by Bob".into();
        b.note = "review".into();
        b.apply(&copy, Action::Comment)?;
        b.note="synthetic second publish".into();b.apply(&copy, Action::Publish)?;
        a.refresh(&key)?;
        assert_eq!(a.head, 2);
        assert!(a.history.iter().any(|entry| entry.contains("review")));
        assert_eq!(a.pull(&doc)?.entities[0].name, copy.entities[0].name);
        a.apply(&doc, Action::Checkout)?;
        a.db.as_ref()
            .unwrap()
            .execute("UPDATE leases SET expires=0", [])?;
        b.apply(&copy, Action::Checkout)?;
        a.note="synthetic expired lease".into();assert!(a.apply(&doc, Action::Publish).is_err());
        b.apply(&copy, Action::Release)?;
        a.logout()?;
        a.db = Some(Connection::open(&path)?);
        a.login = "Alice".into();
        a.password = "wrong-password".into();
        assert!(a.authenticate(false).is_err());
        a.password = "temporary-test-pass".into();
        a.authenticate(false)?;
        drop(a);
        drop(b);
        std::fs::remove_file(path)?;
        Ok(())
    }
}

impl EngCraftDesktopApp{
    pub(super) fn sync_menu(&mut self,ui:&mut Ui){
        let signed=!self.sync.user.is_empty();
        for (label,page) in [("登录 / 切换本地账号",Page::Account),("进入协同工作区",Page::Project),("共享修订与留言",Page::History),("任务与留言",Page::Tasks),("项目成员权限",Page::Access),("离线版本交接",Page::Handoff),("离线任务审阅",Page::TaskReview)]{
            if ui.button(crate::localize::tr(ui.ctx(),label)).clicked(){self.navigate(ModuleId::SyncOperation);self.sync.tab(page);ui.close_menu();}
        }
        ui.add_enabled_ui(signed,|ui|{
            let mine=self.sync.mine;
            for (name,enabled,action) in [(if mine{"续期编辑锁"}else{"签出工程"},true,Action::Checkout),("签入并释放锁",mine,Action::Publish),("释放锁",mine,Action::Release)]{
                if ui.add_enabled(enabled,egui::Button::new(crate::localize::tr(ui.ctx(),name))).on_disabled_hover_text(crate::localize::tr(ui.ctx(),"请先签出工程")).clicked(){
                    self.navigate(ModuleId::SyncOperation);
                    if self.active_module==ModuleId::SyncOperation{
                        self.sync.tab(Page::Project);self.sync_execute(action);
                    }
                    ui.close_menu();
                }
            }
            if ui.button(crate::localize::tr(ui.ctx(),"拉取最新版本…")).clicked(){
                self.navigate(ModuleId::SyncOperation);
                self.sync_request_pull();ui.close_menu();
            }
            if ui.button(crate::localize::tr(ui.ctx(),"导出最近拉取前的工程副本")).clicked(){
                match self.sync.export_backup(&self.doc.project_id,&self.export_dir){
                    Ok(path)=>self.notify(path.display().to_string(),false),Err(e)=>self.notify(e.to_string(),true)
                }
                ui.close_menu();
            }
            if ui.button(crate::localize::tr(ui.ctx(),"退出账号并释放锁")).clicked(){
                match self.sync.logout(){Ok(())=>self.notify("已退出本地账号",false),Err(e)=>self.notify(e.to_string(),true)}
                ui.close_menu();
            }
        });
        if !signed{ui.small(crate::localize::tr(ui.ctx(),"登录后可操作共享工程"));}
        if ui.button(crate::localize::tr(ui.ctx(),"离线协同说明")).clicked(){self.show_report(crate::localize::tr(ui.ctx(),"本地协同"),crate::localize::tr(ui.ctx(),"同一系统用户的多个窗口通过 SQLite 共享修订。先登录、拉取并签出，编辑后填写说明再签入。拉取会替换当前工程，不会自动合并。").into());ui.close_menu();}
    }
}

impl Sync {
    pub(super) fn review_version(&mut self,key:&str)->Option<String>{
        if self.user.is_empty(){return Some("未登录本地协同账号".into())}
        if let Err(e)=self.refresh(key){return Some(format!("无法读取共享版本 {e}"))}
        if self.head==0{return Some("项目尚未发布共享版本".into())}
        if self.version(key)!=self.head{return Some(format!("本地基于 V{}，共享 V{}，请核对后拉取",self.version(key),self.head))}
        if !self.mine && !self.owner.is_empty(){return Some(format!("{} 正在签出",self.owner))}
        None
    }
}

#[cfg(test)]
#[test]
fn bilingual_sync_local_accounts_actual_controls_and_conflict(){
 use crate::compact_ui_tests::{capture,click};
 let path=std::env::temp_dir().join(format!("engos-ui-sync-{}.db",Uuid::new_v4()));
 let mut a=EngCraftDesktopApp::blank();let mut b=EngCraftDesktopApp::blank();b.replace_document(a.doc.clone());
 for (app,name) in [(&mut a,"验收甲"),(&mut b,"验收乙")]{
  let db=Connection::open(&path).unwrap();init(&db).unwrap();app.sync.db=Some(db);app.sync.login=name.into();app.sync.password="temporary-fixture-password".into();app.switch_module(ModuleId::SyncOperation);app.ui_lang=UiLang::EnUs;
  click(app,"Register & sign in");assert_eq!(app.sync.user,name);
 }
 click(&mut a,"Check out");a.sync.refresh(&a.doc.project_id).unwrap();assert!(a.sync.mine);
 b.sync.last_poll=None;click(&mut b,"Check out");assert_eq!(b.sync.message,"其他会话正在编辑");
 capture(&mut b,"UI02E_12_en_conflict");let before=serde_json::to_value(&b.doc).unwrap();b.ui_lang=UiLang::ZhCn;capture(&mut b,"UI02E_12_zh_conflict");assert_eq!(serde_json::to_value(&b.doc).unwrap(),before);
 a.sync.note="用户输入 原文备注".into();click(&mut a,"Check in & release lease");assert_eq!(a.sync.base.as_ref().unwrap().1,1);
 b.ui_lang=UiLang::EnUs;b.sync.last_poll=None;click(&mut b,"Pull latest");assert!(b.sync.confirm);capture(&mut b,"UI02E_12_en_pull");click(&mut b,"Confirm pull");assert_eq!(b.sync.base.as_ref().unwrap().1,1);
 b.sync.last_poll=None;b.sync.refresh(&b.doc.project_id).unwrap();assert!(b.sync.history.iter().any(|s|s.contains("用户输入 原文备注")));
 let ctx=egui::Context::default();crate::localize::set_context(&ctx,UiLang::EnUs);assert_eq!(crate::localize::tr_message(&ctx,"签入 V1  用户输入 原文备注"),"Checked in V1  用户输入 原文备注");
 drop(a);drop(b);std::fs::remove_file(path).unwrap();
}

#[cfg(test)]
mod guarded_acceptance{
 use super::*;
 use crate::compact_ui_tests::{capture,click,full_click};
 fn session(app:&mut EngCraftDesktopApp,path:&std::path::Path,name:&str){
  let db=Connection::open(path).unwrap();init(&db).unwrap();app.sync.db=Some(db);app.sync.login=name.into();app.sync.password="synthetic-local-test-password".into();app.switch_module(ModuleId::SyncOperation);app.ui_lang=UiLang::ZhCn;click(app,"注册并登录");assert_eq!(app.sync.user,name);
 }
 pub(super) fn click_ribbon(app:&mut EngCraftDesktopApp,label:&str){
  // The disabled sidebar and enabled Ribbon use the same semantic label.
  // Render the actual Ribbon handler alone to test its independent guard.
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,app.ui_lang);
  let frame=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1024.,680.))),events,..Default::default()},|ctx|{a.top_bar(ctx);});
  for _ in 0..3{let _=frame(app,vec![]);}
  let p=crate::action_help::test_position(&ctx,label).unwrap_or_else(||panic!("missing Ribbon control {label}"));
  for pressed in [true,false]{let _=frame(app,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
 }
 pub(super) fn click_menu(app:&mut EngCraftDesktopApp,label:&str){
  // Actual menu handler rendered in an isolated egui context, so identically
  // named sidebar buttons can't intercept the simulated menu click.
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,app.ui_lang);
  let frame=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(480.,800.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.sync_menu(ui));});
  for _ in 0..3{let _=frame(app,vec![]);}let o=frame(app,vec![]);let p=o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label=>Some(t.pos+t.galley.rect.center().to_vec2()),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing menu control {label}"));
  for pressed in [true,false]{let _=frame(app,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
 }
 #[test]
 fn standard_platform_paths_and_private_local_database(){
  let root=std::env::temp_dir().join("engos-path-fixture");let home=Some(root.join("home"));let local=Some(root.join("local"));
  assert_eq!(storage_dir_for("windows",home.clone(),local.clone(),None).unwrap(),root.join("local").join("EngCraftOS"));
  assert_eq!(storage_dir_for("macos",home.clone(),None,None).unwrap(),root.join("home").join("Library").join("Application Support").join("EngCraftOS"));
  assert_eq!(storage_dir_for("linux",home.clone(),None,Some(root.join("xdg"))).unwrap(),root.join("xdg").join("EngCraftOS"));
  assert_eq!(storage_dir_for("linux",home,None,Some(PathBuf::from("relative"))).unwrap(),root.join("home").join(".local").join("share").join("EngCraftOS"));
  assert!(storage_dir_for("linux",None,None,None).is_err());
  let dir=std::env::temp_dir().join(format!("engos-platform-{}",Uuid::new_v4())).join("EngCraftOS");
  let db=open_local_database(&dir).unwrap();assert!(dir.join("sync.sqlite3").is_file());assert_eq!(db.query_row("SELECT COUNT(*) FROM accounts",[],|r|r.get::<_,i64>(0)).unwrap(),0);
  #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;assert_eq!(std::fs::metadata(dir.join("sync.sqlite3")).unwrap().permissions().mode()&0o777,0o600);assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode()&0o777,0o700);}
  drop(db);std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
 }
 #[test]
 fn all_entry_points_refuse_drafts_and_pull_preserves_committed_copy(){
  let path=std::env::temp_dir().join(format!("engos-12a-ui-{}.db",Uuid::new_v4()));
  let mut a=EngCraftDesktopApp::initial();let mut b=EngCraftDesktopApp::initial();b.replace_document(a.doc.clone());session(&mut a,&path,"Synthetic A");session(&mut b,&path,"Synthetic B");
  let key=a.doc.project_id.clone();click(&mut a,"签出编辑");a.sync.refresh(&key).unwrap();assert!(a.sync.mine);a.sync.note="Synthetic first committed copy".into();
  // Actual fee editor creates a real pending transaction. All presentation
  // routes keep the lease and head even though ribbon/menu were formerly unsafe.
  a.switch_module(ModuleId::Costing);click(&mut a,"费用规则");click(&mut a,"编辑费用规则");assert!(a.fee_pending());a.switch_module(ModuleId::SyncOperation);
  capture(&mut a,"12A_zh_fee_draft_blocked");
  click(&mut a,"签入并释放锁");assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),0);
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);a.sync.message.clear();full_click(&mut a,&ctx,"签入版本");assert!(a.sync.message.contains("未确认工作候选"),"{}",a.sync.message);assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),0);
  a.sync.message.clear();click_menu(&mut a,"签入并释放锁");assert!(a.sync.message.contains("未确认工作候选"),"{}",a.sync.message);assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),0);assert!(a.fee_pending());
  a.sync.refresh(&key).unwrap();assert!(a.sync.mine);assert_eq!(a.sync.note,"Synthetic first committed copy");capture(&mut a,"12A_zh_checkin_refused");
  a.switch_module(ModuleId::Costing);click(&mut a,"取消费用草稿");assert!(!a.fee_pending());
  // Raw invalid material edit (not yet a preview) is also guarded.
  a.props_sync_selected_profile();assert!(a.props_state.loaded_profile_id.is_some());a.props_state.density="invalid".into();assert!(a.collaboration_pending().contains(&"材料草稿"));a.sync_execute(Action::Publish);assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),0);a.props_cancel_material_edits();
  a.preview_rules();assert!(a.collaboration_pending().contains(&"构件或赋码事务"));a.sync_execute(Action::Publish);assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),0);a.manager.rules=None;
  let mut entity=a.doc.entities[0].clone();entity.id=Uuid::new_v4();a.stage("Synthetic AI candidate".into(),vec![entity]);assert!(a.collaboration_pending().contains(&"建模提案候选"));a.sync_execute(Action::Publish);a.cancel_preview();assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),0);
  a.switch_module(ModuleId::Audit);click(&mut a,"项目阈值");click(&mut a,"编辑项目规则");assert!(a.collaboration_pending().contains(&"审计规则草稿"));a.sync_execute(Action::Publish);click(&mut a,"取消规则编辑");assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),0);
  a.switch_module(ModuleId::Phase4Vo);click(&mut a,"锁定当前为基准");assert!(a.collaboration_pending().contains(&"VO基准候选"));a.sync_execute(Action::Publish);click(&mut a,"取消基准候选");assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),0);
  assert!(a.collaboration_pending().is_empty(),"{:?}",a.collaboration_pending());a.switch_module(ModuleId::SyncOperation);click(&mut a,"签入并释放锁");assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),1);assert_eq!(a.sync.base,Some((key.clone(),1)));a.sync.refresh(&key).unwrap();assert!(!a.sync.mine);assert!(a.sync.head_digest.is_some());capture(&mut a,"12A_zh_committed_v1");
  b.sync.last_poll=None;click(&mut b,"拉取最新");click(&mut b,"确认拉取");assert_eq!(b.sync.base,Some((key.clone(),1)));
  click(&mut a,"签出编辑");a.sync.refresh(&key).unwrap();assert!(a.sync.mine);
  let duplicate=a.doc.entities[0].clone();a.doc.entities.push(duplicate);a.sync.note="Synthetic invalid duplicate".into();a.sync_execute(Action::Publish);assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),1);a.sync.refresh(&key).unwrap();assert!(a.sync.mine);a.doc.entities.pop();
  a.doc.entities[0].name="Shared V2 source".into();a.recompute_all();a.sync.note="Synthetic V2".into();click(&mut a,"签入并释放锁");assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),2);
  b.doc.entities[0].name="Local committed copy before pull".into();b.recompute_all();let expected=serde_json::to_value(&b.export_snapshot()).unwrap();
  b.switch_module(ModuleId::Costing);click(&mut b,"计价依据");click(&mut b,"编辑计价依据");assert!(b.price_basis_pending());b.switch_module(ModuleId::SyncOperation);
  b.sync.last_poll=None;b.sync.message.clear();click(&mut b,"拉取最新");assert!(b.sync.message.is_empty());assert!(!b.sync.confirm);click_ribbon(&mut b,"拉取最新");assert!(b.sync.message.contains("未确认工作候选"));assert!(!b.sync.confirm);
  b.sync.confirm=true;b.sync_confirm_pull();assert!(b.price_basis_pending());assert_eq!(serde_json::to_value(&b.export_snapshot()).unwrap(),expected);assert_eq!(b.sync.base,Some((key.clone(),1)));
  capture(&mut b,"12A_zh_pull_blocked");b.ui_lang=UiLang::EnUs;capture(&mut b,"12A_en_pull_blocked");b.ui_lang=UiLang::ZhCn;
  b.switch_module(ModuleId::Costing);click(&mut b,"取消计价草稿");b.switch_module(ModuleId::SyncOperation);b.sync.last_poll=None;click(&mut b,"拉取最新");assert!(b.sync.confirm);capture(&mut b,"12A_zh_pull_confirm");click(&mut b,"确认拉取");
  assert_eq!(b.doc.entities[0].name,"Shared V2 source");assert_eq!(b.sync.base,Some((key.clone(),2)));assert!(b.sync.message.contains("字节摘要已核验"));capture(&mut b,"12A_zh_v2");
  let dir=std::env::temp_dir().join(format!("engos-12a-backup-{}",Uuid::new_v4()));let file=b.sync.export_backup(&key,&dir).unwrap();
  let exported=std::fs::read(&file).unwrap();let (dbdata,hash):(Vec<u8>,String)=b.sync.db.as_ref().unwrap().query_row("SELECT data,sha256 FROM backups WHERE project=? AND author=? ORDER BY rowid DESC LIMIT 1",params![key,b.sync.user],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
  assert_eq!(exported,dbdata);assert_eq!(eng_bundle::sha256_bytes(&exported),hash);assert_eq!(serde_json::to_value(unpack_ecp_bundle(&exported).unwrap().1).unwrap(),expected);
  std::fs::remove_dir_all(dir).unwrap();drop(a);drop(b);std::fs::remove_file(path).unwrap();
 }
 #[test]
 fn legacy_migration_byte_corruption_and_authentication_fail_closed(){
  let path=std::env::temp_dir().join(format!("engos-12a-legacy-{}.db",Uuid::new_v4()));let db=Connection::open(&path).unwrap();
  db.execute_batch("CREATE TABLE snapshots(project TEXT,version INTEGER,data BLOB NOT NULL,PRIMARY KEY(project,version));CREATE TABLE backups(project TEXT,author TEXT,data BLOB,stamp TEXT DEFAULT CURRENT_TIMESTAMP);").unwrap();
  let doc=seed::build_seed_project();let key=doc.project_id.clone();let raw=pack_ecp_bundle(&doc).unwrap();db.execute("INSERT INTO snapshots VALUES (?,?,?)",params![key,1,raw]).unwrap();init(&db).unwrap();
  let (bytes,sha):(Vec<u8>,Option<String>)=db.query_row("SELECT data,sha256 FROM snapshots WHERE project=? AND version=1",[&key],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();assert_eq!(bytes,raw);assert!(sha.is_none());
  let mut s=Sync::default();s.db=Some(db);assert!(s.pull(&doc).is_err());assert!(s.apply(&doc,Action::Checkout).is_err());s.login="Synthetic legacy".into();s.password="synthetic-password".into();s.authenticate(true).unwrap();let mut current=s.pull(&doc).unwrap();assert!(s.message.contains("旧版"));s.apply(&current,Action::Checkout).unwrap();
  s.note="Synthetic second version".into();current.entities[0].name="Version 2".into();s.apply(&current,Action::Publish).unwrap();assert_eq!(latest(s.db.as_ref().unwrap(),&key).unwrap(),2);let db=s.db.as_ref().unwrap();
  let (mut original,digest):(Vec<u8>,String)=db.query_row("SELECT data,sha256 FROM snapshots WHERE project=? AND version=2",[&key],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();assert_eq!(eng_bundle::sha256_bytes(&original),digest);original.push(0);db.execute("UPDATE snapshots SET data=? WHERE project=? AND version=2",params![original,key]).unwrap();let count=db.query_row("SELECT COUNT(*) FROM backups",[],|r|r.get::<_,i64>(0)).unwrap();
  assert!(s.pull(&current).unwrap_err().to_string().contains("字节摘要"));assert_eq!(s.db.as_ref().unwrap().query_row("SELECT COUNT(*) FROM backups",[],|r|r.get::<_,i64>(0)).unwrap(),count);assert_eq!(s.base,Some((key.clone(),2)));
  let db=s.db.as_ref().unwrap();let mut backup:Vec<u8>=db.query_row("SELECT data FROM backups WHERE project=? ORDER BY rowid DESC LIMIT 1",[&key],|r|r.get(0)).unwrap();backup.push(0);db.execute("UPDATE backups SET data=? WHERE project=?",params![backup,key]).unwrap();assert!(s.export_backup(&key,&std::env::temp_dir()).unwrap_err().to_string().contains("字节摘要"));
  s.logout().unwrap();s.db=Some(Connection::open(&path).unwrap());s.login="Synthetic legacy".into();s.password="wrong-password".into();assert!(s.authenticate(false).is_err());assert!(s.pull(&doc).is_err());assert!(s.export_backup(&key,&std::env::temp_dir()).is_err());assert!(s.apply(&doc,Action::Checkout).is_err());drop(s);std::fs::remove_file(path).unwrap();
 }
}
