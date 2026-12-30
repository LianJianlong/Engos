use super::*;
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
    owner: String,
    mine: bool,
    history: Vec<String>,
}

fn init(db: &Connection) -> Result<()> {
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute_batch("
    CREATE TABLE IF NOT EXISTS backups(project TEXT,author TEXT, data BLOB, stamp TEXT DEFAULT CURRENT_TIMESTAMP);
    CREATE TABLE IF NOT EXISTS accounts(name TEXT PRIMARY KEY, hash TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS leases(project TEXT PRIMARY KEY, token TEXT, author TEXT, expires INTEGER);
    CREATE TABLE IF NOT EXISTS snapshots(project TEXT, version INTEGER, data BLOB NOT NULL,
        PRIMARY KEY(project,version));
    CREATE TABLE IF NOT EXISTS activity(project TEXT, author TEXT, detail TEXT,
        stamp TEXT DEFAULT (datetime('now','localtime')));")?;
    Ok(())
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
            let path =
                PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("找不到本地应用数据目录")?)
                    .join("EngCraftOS");
            std::fs::create_dir_all(&path)?;
            let db = Connection::open(path.join("sync.sqlite3"))?;
            init(&db)?;
            self.db = Some(db);
        }
        Ok(())
    }

    fn authenticate(&mut self, register: bool) -> Result<()> {
        let password = std::mem::take(&mut self.password);
        let name = self.login.trim().to_owned();
        if name.is_empty()
            || name.chars().count() > 32
            || name.chars().any(char::is_control)
            || password.chars().count() < 8
        {
            return Err("账号需 1–32 个字符，密码至少 8 个字符".into());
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
        let db = self.db.as_ref().ok_or("请先登录")?;
        self.head = latest(db, key)?;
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
        if self.user.is_empty() {
            return Err("请先登录".into());
        }
        let tx = self
            .db
            .as_mut()
            .ok_or("未连接")?
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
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
                    let data = pack_ecp_bundle(doc)?;
                    tx.execute(
                        "INSERT INTO snapshots VALUES (?,?,?)",
                        params![key, head + 1, data],
                    )?;
                    format!("签入 V{}  {}", head + 1, self.note.trim())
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

    fn pull(&mut self, current: &ProjectDocument) -> Result<ProjectDocument> {
        let key = &current.project_id;
        let db = self.db.as_ref().ok_or("请先登录")?;
        let (version, data): (i64, Vec<u8>) = db
            .query_row(
                "SELECT version,data FROM snapshots WHERE project=? ORDER BY version DESC LIMIT 1",
                [key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or("目前没有共享版本")?;
        let (_, doc) = unpack_ecp_bundle(&data)?;
        if doc.project_id != *key {
            return Err("项目编号不匹配".into());
        }
        let backup = pack_ecp_bundle(current)?;

        db.execute(
            "INSERT INTO backups(project,author,data) VALUES (?,?,?)",
            params![key, self.user, backup],
        )?;
        self.base = Some((key.clone(), version));
        self.message = format!("已拉取 V{version}，原工程已备份");
        self.last_poll = None;
        Ok(doc)
    }

    fn export_backup(&self, key: &str, dir: &std::path::Path) -> Result<PathBuf> {
        let db = self.db.as_ref().ok_or("请先登录")?;
        let data: Vec<u8> = db
            .query_row(
                "SELECT data FROM backups WHERE project=? AND author=? ORDER BY rowid DESC LIMIT 1",
                params![key, self.user],
                |r| r.get(0),
            )
            .optional()?
            .ok_or("当前账号还没有备份")?;
        std::fs::create_dir_all(dir)?;
        let file = dir.join(format!("backup-{}.ecp", Uuid::new_v4()));
        std::fs::write(&file, data)?;
        Ok(file)
    }

    fn logout(&mut self) -> Result<()> {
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
    }

    fn run(&mut self, doc: &ProjectDocument, action: Action) {
        self.confirm = false;
        if let Err(e) = self.apply(doc, action) {
            self.message = e.to_string();
        }
    }

    fn tab(&mut self, page: Page) {
        self.confirm = false;
        self.page = if self.user.is_empty() {
            Page::Account
        } else {
            page
        };
        self.last_poll = None;
    }
}

impl EngCraftDesktopApp {
    pub(super) fn sync_ribbon(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.sync;
        for (page, icon, title) in [
            (Page::Account, SwIcon::AssemblyMates, "协同账号"),
            (Page::Project, SwIcon::OpenFolder, "共享工程"),
            (Page::History, SwIcon::SearchGlass, "协作记录"),
        ] {
            if sw_ribbon_btn(ui, icon, title, s.page == page).clicked() {
                s.tab(page);
            }
        }
        ui.separator();
        ui.add_enabled_ui(!s.user.is_empty(), |ui| {
            if sw_ribbon_btn(ui, SwIcon::RebuildTrafficLight, "拉取最新", false).clicked() {
                s.tab(Page::Project);
                s.confirm = true;
            }
            if sw_ribbon_btn(ui, SwIcon::SketchText, "签出编辑", s.mine).clicked() {
                s.tab(Page::Project);
                s.run(&self.doc, Action::Checkout);
            }
            if sw_ribbon_btn(ui, SwIcon::SaveDisk, "签入版本", false).clicked() {
                s.tab(Page::Project);
                s.run(&self.doc, Action::Publish);
            }
            if sw_ribbon_btn(ui, SwIcon::ExportArrow, "释放锁", false).clicked() {
                s.tab(Page::Project);
                s.run(&self.doc, Action::Release);
            }
        });
    }

    pub(super) fn sync_panel(&mut self, ctx: &egui::Context) {
        let cad_pending = self.sketch_has_draft() || self.pending_sketch_edit() || self.unconfirmed_feature();
        let s = &mut self.sync;
        let key = &self.doc.project_id;
        let mut loaded = None;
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
            let mut page=match s.page{Page::Account=>0,Page::Project=>1,Page::History=>2};let nodes=[crate::compact_ui::TreeEntry::new(0,"账号",SwIcon::TreePart),crate::compact_ui::TreeEntry::new(1,"共享工程",SwIcon::OpenFolder),crate::compact_ui::TreeEntry::new(2,"协作记录",SwIcon::SearchGlass)];
            ui.add_enabled_ui(!s.user.is_empty(),|ui|{if crate::compact_ui::tree(ui,"协同",&nodes,&mut page){s.tab([Page::Account,Page::Project,Page::History][page]);}});

            ui.small(crate::localize::tr(ui.ctx(),"本机协同（同一系统用户；非网络共享）"));
            ui.separator();
            ScrollArea::vertical().id_salt("sync_body").show(ui,|ui|{
                if s.user.is_empty(){
                    ui.strong(crate::localize::tr(ui.ctx(),"登录协同账号"));
                    ui.add(egui::TextEdit::singleline(&mut s.login).hint_text(crate::localize::tr(ui.ctx(),"账号")).char_limit(32));
                    ui.add(egui::TextEdit::singleline(&mut s.password).password(true).hint_text(crate::localize::tr(ui.ctx(),"密码，至少 8 个字符")).char_limit(128));
                    ui.horizontal(|ui|{
                        for (title,register) in [("登录",false),("注册并登录",true)]{
                            if ui.button(crate::localize::tr(ui.ctx(),title)).clicked(){
                                s.message=match s.authenticate(register){Ok(())=>"已登录".into(),Err(e)=>e.to_string()};
                            }
                        }
                    });

                }else{
                    ui.horizontal(|ui|{
                        ui.colored_label(SW_BLUE,&s.user);
                        if ui.button(crate::localize::tr(ui.ctx(),"退出账号")).clicked(){
                            if let Err(e)=s.logout(){s.message=e.to_string();}
                        }
                    });
                    if s.user.is_empty(){return}
                    ui.strong(&self.doc.project_name);
                    ui.small(crate::localize::tr_message(ui.ctx(),format!("{}  ·  本地 V{}  /  共享 V{}",key,s.version(key),s.head)));
                    if s.mine {ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"已签出 · 当前窗口可签入"));}
                    else if s.owner.is_empty(){ui.label(crate::localize::tr(ui.ctx(),"可签出"));}
                    else{ui.label(crate::localize::tr_message(ui.ctx(),format!("{} 已签出 · 本地副本可编辑",s.owner)));}
                    ui.separator();

                    if s.page==Page::Account {
                        ui.colored_label(SW_MUTED,crate::localize::tr(ui.ctx(),"退出前签入或另存"));
                    }
                    if s.page!=Page::History {
                        if s.head>s.version(key){ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"有新版本，请先拉取再签出。"));}
                        ui.horizontal_wrapped(|ui|{
                            if ui.add_enabled(s.head>0 && !cad_pending,egui::Button::new(crate::localize::tr(ui.ctx(),"拉取最新"))).on_disabled_hover_text(crate::localize::tr(ui.ctx(),"请先处理未提交草图或特征预览")).clicked(){s.confirm=true;}
                            if ui.button(crate::localize::tr(ui.ctx(),if s.mine{"续期 30 分钟"}else{"签出编辑"})).clicked(){s.run(&self.doc,Action::Checkout);}
                            if ui.add_enabled(s.mine,egui::Button::new(crate::localize::tr(ui.ctx(),"释放锁"))).clicked(){s.run(&self.doc,Action::Release);}
                        });
                        if s.confirm {
                            ui.group(|ui|{
                                ui.label(crate::localize::tr(ui.ctx(),"将备份当前工程并替换为最新共享版本。未确认的草图参数不包含在工程包中。"));
                                ui.horizontal(|ui|{
                                    if ui.add_enabled(!cad_pending,egui::Button::new(crate::localize::tr(ui.ctx(),"确认拉取"))).on_disabled_hover_text(crate::localize::tr(ui.ctx(),"请先处理未提交草图或特征预览")).clicked(){
                                        match s.pull(&self.doc){ Ok(d)=>loaded=Some(d),Err(e)=>s.message=e.to_string() }
                                        s.confirm=false;
                                    }
                                    if ui.button(crate::localize::tr(ui.ctx(),"取消")).clicked(){s.confirm=false;}
                                });
                            });
                        }
                        ui.small(crate::localize::tr(ui.ctx(),"编辑锁 · 30min"));
                    }
                    ui.add(egui::TextEdit::multiline(&mut s.note).desired_rows(3).char_limit(500).hint_text(crate::localize::tr(ui.ctx(),"填写修改说明或协作留言")));
                    ui.horizontal(|ui|{
                        if ui.add_enabled(s.mine && !cad_pending,egui::Button::new(crate::localize::tr(ui.ctx(),"签入并释放锁"))).on_disabled_hover_text(crate::localize::tr(ui.ctx(),"请先处理未提交草图或特征预览")).clicked(){s.run(&self.doc,Action::Publish);}
                        if ui.button(crate::localize::tr(ui.ctx(),"发送留言")).clicked(){s.run(&self.doc,Action::Comment);}
                    });
                }
                ui.colored_label(SW_BLUE,crate::localize::tr_message(ui.ctx(),&s.message));
                if s.page==Page::History{
                    if ui.button(crate::localize::tr(ui.ctx(),"导出本人最近一次拉取前的工程包")).clicked(){
                        s.message=match s.export_backup(key,&self.export_dir){
                            Ok(p)=>format!("备份已导出到 {}",p.display()),Err(e)=>e.to_string()
                        };
                    }
                    for entry in &s.history {ui.separator();if let Some((head,detail))=entry.split_once("\n"){ui.label(head);ui.label(crate::localize::tr_message(ui.ctx(),detail));}else{ui.label(entry);}}
                }
            });
        });
        if let Some(doc) = loaded {
            self.replace_document(doc);
        }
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
        assert!(b.apply(&doc, Action::Publish).is_err());
        doc.entities[0].name = "checked in by Alice".into();
        a.apply(&doc, Action::Publish)?;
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
        b.apply(&copy, Action::Publish)?;
        a.refresh(&key)?;
        assert_eq!(a.head, 2);
        assert!(a.history.iter().any(|entry| entry.contains("review")));
        assert_eq!(a.pull(&doc)?.entities[0].name, copy.entities[0].name);
        a.apply(&doc, Action::Checkout)?;
        a.db.as_ref()
            .unwrap()
            .execute("UPDATE leases SET expires=0", [])?;
        b.apply(&copy, Action::Checkout)?;
        assert!(a.apply(&doc, Action::Publish).is_err());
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
        for (label,page) in [("登录 / 切换本地账号",Page::Account),("进入协同工作区",Page::Project),("共享修订与留言",Page::History)]{
            if ui.button(crate::localize::tr(ui.ctx(),label)).clicked(){self.navigate(ModuleId::SyncOperation);self.sync.tab(page);ui.close_menu();}
        }
        ui.add_enabled_ui(signed,|ui|{
            let mine=self.sync.mine;
            for (name,enabled,action) in [(if mine{"续期编辑锁"}else{"签出工程"},true,Action::Checkout),("签入并释放锁",mine,Action::Publish),("释放锁",mine,Action::Release)]{
                if ui.add_enabled(enabled,egui::Button::new(crate::localize::tr(ui.ctx(),name))).on_disabled_hover_text(crate::localize::tr(ui.ctx(),"请先签出工程")).clicked(){
                    self.navigate(ModuleId::SyncOperation);
                    if self.active_module==ModuleId::SyncOperation{
                        self.sync.tab(Page::Project);self.sync.run(&self.doc,action);
                    }
                    ui.close_menu();
                }
            }
            if ui.button(crate::localize::tr(ui.ctx(),"拉取最新版本…")).clicked(){
                self.navigate(ModuleId::SyncOperation);
                self.sync.tab(Page::Project);self.sync.confirm=true;ui.close_menu();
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
