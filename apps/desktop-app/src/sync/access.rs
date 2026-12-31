use super::*;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Role{Open,Owner,Editor,Reviewer,None}
impl Role{
 fn code(self)->&'static str{match self{Self::Open=>"open",Self::Owner=>"owner",Self::Editor=>"editor",Self::Reviewer=>"reviewer",Self::None=>"none"}}
 fn parse(s:&str)->Result<Self>{match s{"editor"=>Ok(Self::Editor),"reviewer"=>Ok(Self::Reviewer),_=>Err("项目权限记录无效".into())}}
 pub(super) fn label(self)->&'static str{match self{Self::Open=>"开放项目（未设置成员权限）",Self::Owner=>"项目管理员",Self::Editor=>"编辑者",Self::Reviewer=>"审阅者",Self::None=>"非项目成员"}}
 pub(super) fn can_write(self)->bool{matches!(self,Self::Open|Self::Owner|Self::Editor)}
}
pub(super) fn role(db:&Connection,key:&str,user:&str)->Result<Role>{
 let owner:Option<String>=db.query_row("SELECT owner FROM collaboration_access WHERE project=?",[key],|r|r.get(0)).optional()?;
 match owner{None=>Ok(Role::Open),Some(o) if o==user=>Ok(Role::Owner),Some(_)=>match db.query_row("SELECT role FROM collaboration_members WHERE project=? AND account=?",params![key,user],|r|r.get::<_,String>(0)).optional()?{None=>Ok(Role::None),Some(s)=>Role::parse(&s)}}
}
pub(super) fn require(db:&Connection,key:&str,user:&str,write:bool)->Result<Role>{
 let r=role(db,key,user)?;if r==Role::None{return Err("非项目成员，无权读取或操作共享工程".into());}if write&&!r.can_write(){return Err("审阅者无权签出或签入项目".into());}Ok(r)
}
fn pristine(db:&Connection,key:&str)->Result<bool>{let n:i64=db.query_row("SELECT (SELECT count(*) FROM snapshots WHERE project=?1)+(SELECT count(*) FROM leases WHERE project=?1)+(SELECT count(*) FROM activity WHERE project=?1)+(SELECT count(*) FROM collaboration_task_events WHERE project=?1)+(SELECT count(*) FROM backups WHERE project=?1)",[key],|r|r.get(0))?;Ok(n==0)}
fn epoch(db:&Connection,key:&str)->Result<i64>{Ok(db.query_row("SELECT epoch FROM collaboration_access WHERE project=?",[key],|r|r.get(0)).optional()?.unwrap_or(0))}
#[derive(Clone,Debug,PartialEq,Eq)]
struct Candidate{project:String,actor:String,target:String,role:Role,before:Role,epoch:i64,enable:bool,note:String}
#[derive(Default)]
pub(super) struct AccessUi{target:String,choice:Option<Role>,note:String,preview:Option<Candidate>}
impl AccessUi{pub(super) fn pending(&self)->bool{self.preview.is_some()}}
fn candidate(db:&Connection,key:&str,user:&str,target:&str,choice:Role,note:&str,enable:bool)->Result<Candidate>{
 if key.trim().is_empty()||user.is_empty()||note.trim().is_empty()||note.chars().count()>500{return Err("填写1–500字项目授权依据".into());}
 if enable{if role(db,key,user)?!=Role::Open||!pristine(db,key)?{return Err("仅尚无协作记录的新项目可启用成员权限".into());}return Ok(Candidate{project:key.into(),actor:user.into(),target:user.into(),role:Role::Owner,before:Role::Open,epoch:0,enable:true,note:note.trim().into()})}
 if role(db,key,user)?!=Role::Owner{return Err("仅项目管理员可修改成员权限".into());}
 let exists:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM accounts WHERE name=?)",[target],|r|r.get(0))?;
 if user==target||!exists||!matches!(choice,Role::Editor|Role::Reviewer|Role::None){return Err("选择其他注册账号及有效成员角色".into());}
 let before=role(db,key,target)?;if before==choice{return Err("成员权限未变化".into());}
 Ok(Candidate{project:key.into(),actor:user.into(),target:target.into(),role:choice,before,epoch:epoch(db,key)?,enable:false,note:note.trim().into()})
}
impl Sync{
 fn access_preview(&mut self,key:&str,enable:bool)->Result<()>{
  if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}
  if self.access.pending(){return Err("先确认或取消项目授权候选".into());}
  self.access.preview=Some(candidate(self.db.as_ref().ok_or("未连接")?,key,&self.user,&self.access.target,self.access.choice.unwrap_or(Role::Reviewer),&self.access.note,enable)?);Ok(())
 }
 fn access_confirm(&mut self,key:&str)->Result<()>{
  if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}
  let p=self.access.preview.clone().ok_or("缺少项目授权预览")?;
  let tx=self.db.as_mut().ok_or("未连接")?.transaction_with_behavior(TransactionBehavior::Immediate)?;
  let current=candidate(&tx,key,&self.user,&self.access.target,self.access.choice.unwrap_or(Role::Reviewer),&self.access.note,p.enable)?;
  if p!=current{return Err("项目授权候选已过期；取消并重新预览".into());}
  let next=p.epoch.checked_add(1).ok_or("项目授权版本已达上限")?;
  if p.enable{tx.execute("INSERT INTO collaboration_access(project,owner,epoch) VALUES (?,?,?)",params![key,self.user,next])?;}
  else{
   if p.role==Role::None{tx.execute("DELETE FROM collaboration_members WHERE project=? AND account=?",params![key,p.target])?;}
   else{tx.execute("INSERT INTO collaboration_members(project,account,role) VALUES (?,?,?) ON CONFLICT(project,account) DO UPDATE SET role=excluded.role",params![key,p.target,p.role.code()])?;}
   tx.execute("UPDATE collaboration_access SET epoch=? WHERE project=?",params![next,key])?;
   if !p.role.can_write(){tx.execute("DELETE FROM leases WHERE project=? AND author=?",params![key,p.target])?;}
  }
  tx.execute("INSERT INTO collaboration_access_events(project,epoch,actor,target,previous_role,new_role,note,stamp) VALUES (?,?,?,?,?,?,?,?)",params![key,next,self.user,p.target,p.before.code(),p.role.code(),p.note,Utc::now().to_rfc3339()])?;
  tx.execute("INSERT INTO activity(project,author,detail) VALUES (?,?,?)",params![key,self.user,format!("ACL #{next}: {} {} → {} · {}",p.target,p.before.code(),p.role.code(),p.note)])?;
  tx.commit()?;self.access=Default::default();self.last_poll=None;self.message="项目成员权限已确认".into();Ok(())
 }
 pub(super) fn access_panel(&mut self,ui:&mut Ui,key:&str,r:Role){
  let ctx=ui.ctx().clone();let t=|s|crate::localize::tr(&ctx,s).to_string();
  ui.strong(t("项目成员权限"));ui.small(t("仅本机共享数据库；不控制已复制ECP或系统文件访问"));ui.label(t(r.label()));
  let mut preview=None;let mut confirm=false;let mut cancel=false;
  if r==Role::Open{
   ui.colored_label(SW_MUTED,t("既有开放项目不自动指定管理员"));
   let can=self.db.as_ref().is_some_and(|db|pristine(db,key).unwrap_or(false));if !can{ui.small(t("仅尚无协作记录的新项目可启用成员权限"));}
   ui.add(egui::TextEdit::multiline(&mut self.access.note).desired_rows(2).char_limit(500).hint_text(t("项目授权依据")));
   if crate::icons::action_button(ui,SwIcon::Lock,"预览启用成员权限",can&&!self.access.pending(),false).clicked(){preview=Some(true);}
  }else if r==Role::Owner{
   let db=self.db.as_ref().unwrap();
   let members=(||->Result<Vec<(String,String)>>{let mut stmt=db.prepare("SELECT account,role FROM collaboration_members WHERE project=? ORDER BY account")?;let v=stmt.query_map([key],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;Ok(v)})();
   if let Ok(m)=members{for (name,code) in m{if let Ok(role)=Role::parse(&code){ui.label(format!("{name} · {}",t(role.label())));}}}
   let names=(||->Result<Vec<String>>{let mut stmt=db.prepare("SELECT name FROM accounts WHERE name<>? ORDER BY name")?;let v=stmt.query_map([&self.user],|r|r.get(0))?.collect::<rusqlite::Result<_>>()?;Ok(v)})().unwrap_or_default();
   egui::ComboBox::from_id_salt("acl_account").selected_text(if self.access.target.is_empty(){t("选择成员账号")}else{self.access.target.clone()}).show_ui(ui,|ui|{for n in names{ui.selectable_value(&mut self.access.target,n.clone(),n);}});
   egui::ComboBox::from_id_salt("acl_role").selected_text(t(self.access.choice.unwrap_or(Role::Reviewer).label())).show_ui(ui,|ui|{for x in [Role::Editor,Role::Reviewer,Role::None]{ui.selectable_value(&mut self.access.choice,Some(x),t(x.label()));}});
   ui.add(egui::TextEdit::multiline(&mut self.access.note).desired_rows(2).char_limit(500).hint_text(t("项目授权依据")));
   if crate::icons::action_button(ui,SwIcon::Lock,"预览成员权限变更",!self.access.pending(),false).clicked(){preview=Some(false);}
  }
  if let Some(p)=&self.access.preview{ui.group(|ui|{ui.label(format!("{} · {} → {}",p.target,t(p.before.label()),t(p.role.label())));ui.label(&p.note);ui.horizontal(|ui|{
   if crate::icons::action_button(ui,SwIcon::CheckOk,"确认项目授权",true,false).clicked(){confirm=true;}
   if crate::icons::action_button(ui,SwIcon::ClearX,"取消项目授权候选",true,false).clicked(){cancel=true;}
  });});}
  if cancel{self.access.preview=None;}
  if let Some(enable)=preview{self.message=match self.access_preview(key,enable){Ok(())=>"项目授权候选待确认".into(),Err(e)=>e.to_string()};}
  if confirm{if let Err(e)=self.access_confirm(key){self.message=e.to_string();}}
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 use crate::compact_ui_tests::{capture,click,full_click};
 fn account(app:&mut EngCraftDesktopApp,path:&std::path::Path,name:&str){
  let db=Connection::open(path).unwrap();init(&db).unwrap();app.sync.db=Some(db);app.sync.login=name.into();app.sync.password="synthetic-local-test-password".into();app.switch_module(ModuleId::SyncOperation);app.ui_lang=UiLang::ZhCn;click(app,"注册并登录");assert_eq!(app.sync.user,name);
 }
 fn change(app:&mut EngCraftDesktopApp,target:&str,r:Role,note:&str){
  app.sync.tab(Page::Access);app.sync.access.target=target.into();app.sync.access.choice=Some(r);app.sync.access.note=note.into();click(app,"预览成员权限变更");assert!(app.sync.access.pending(),"{}",app.sync.message);
 }
 #[test]
 fn r17l_actual_local_membership_lease_revocation_and_ecp_reopen(){
  let dir=std::env::temp_dir().join(format!("engos-r17l-{}",Uuid::new_v4()));std::fs::create_dir_all(&dir).unwrap();let path=dir.join("sync.sqlite3");
  let mut a=EngCraftDesktopApp::initial();let mut b=EngCraftDesktopApp::initial();let mut c=EngCraftDesktopApp::initial();let mut d=EngCraftDesktopApp::initial();
  let base=a.doc.clone();for x in [&mut b,&mut c,&mut d]{x.replace_document(base.clone());}
  account(&mut a,&path,"Synthetic Admin");account(&mut b,&path,"Synthetic Editor");account(&mut c,&path,"Synthetic Reviewer");account(&mut d,&path,"Synthetic Outsider");
  let key=a.doc.project_id.clone();click(&mut a,"项目成员权限");a.sync.access.note="Synthetic project owner approval".into();
  click(&mut a,"预览启用成员权限");assert!(a.sync.access.pending());capture(&mut a,"R17L_zh_enable");
  click(&mut a,"取消项目授权候选");assert_eq!(role(a.sync.db.as_ref().unwrap(),&key,&a.sync.user).unwrap(),Role::Open);
  click(&mut a,"预览启用成员权限");click(&mut a,"确认项目授权");assert_eq!(role(a.sync.db.as_ref().unwrap(),&key,&a.sync.user).unwrap(),Role::Owner);
  change(&mut a,"Synthetic Editor",Role::Editor,"Model work");click(&mut a,"确认项目授权");
  change(&mut a,"Synthetic Reviewer",Role::Reviewer,"Review work");capture(&mut a,"R17L_zh_grant");click(&mut a,"确认项目授权");
  capture(&mut a,"R17L_zh_members");a.ui_lang=UiLang::EnUs;capture(&mut a,"R17L_en_members");a.ui_lang=UiLang::ZhCn;
  click(&mut a,"共享工程");click(&mut a,"签出编辑");a.sync.note="Synthetic V1".into();click(&mut a,"签入并释放锁");assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),1);
  d.sync.last_poll=None;capture(&mut d,"R17L_zh_denied");let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut d,&ctx,"拉取最新");assert!(!d.sync.confirm);assert!(d.sync.message.contains("非项目成员"));full_click(&mut d,&ctx,"签出编辑");assert!(d.sync.message.contains("非项目成员"));
  super::super::guarded_acceptance::click_menu(&mut d,"签出工程");assert!(d.sync.message.contains("非项目成员"));assert!(d.sync.export_backup(&key,&dir).is_err());assert!(d.sync.refresh(&key).is_err());assert!(d.sync.history.is_empty());
  c.sync.last_poll=None;click(&mut c,"拉取最新");assert!(c.sync.confirm);click(&mut c,"确认拉取");assert_eq!(c.sync.version(&key),1);capture(&mut c,"R17L_zh_reviewer");
  super::super::guarded_acceptance::click_ribbon(&mut c,"签出编辑");assert!(c.sync.message.contains("审阅者无权"),"{}",c.sync.message);super::super::guarded_acceptance::click_menu(&mut c,"签出工程");assert!(c.sync.message.contains("审阅者无权"));
  b.sync.last_poll=None;click(&mut b,"拉取最新");click(&mut b,"确认拉取");click(&mut b,"签出编辑");b.sync.refresh(&key).unwrap();assert!(b.sync.mine);
  b.doc.entities[0].name="Synthetic V2 model".into();b.recompute_all();b.sync.note="Synthetic V2".into();click(&mut b,"签入并释放锁");assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),2);
  b.sync.last_poll=None;click(&mut b,"签出编辑");b.sync.refresh(&key).unwrap();assert!(b.sync.mine);
  change(&mut a,"Synthetic Editor",Role::Reviewer,"Remove edit authority");click(&mut a,"确认项目授权");
  b.sync.note="Denied V3".into();let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut b,&ctx,"签入版本");assert!(b.sync.message.contains("审阅者无权"));assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),2);b.sync.refresh(&key).unwrap();assert!(!b.sync.mine);
  let mut twin=EngCraftDesktopApp::initial();twin.replace_document(a.doc.clone());twin.sync.db=Some(Connection::open(&path).unwrap());twin.sync.login="Synthetic Admin".into();twin.sync.password="synthetic-local-test-password".into();twin.sync.authenticate(false).unwrap();twin.switch_module(ModuleId::SyncOperation);
  change(&mut twin,"Synthetic Reviewer",Role::None,"Concurrent revoke");
  change(&mut a,"Synthetic Editor",Role::Editor,"Restore edit authority");click(&mut a,"确认项目授权");
  click(&mut twin,"确认项目授权");assert!(twin.sync.access.pending());assert!(twin.sync.message.contains("过期"));click(&mut twin,"取消项目授权候选");
  c.sync.last_poll=None;click(&mut c,"拉取最新");assert!(c.sync.confirm);let prior=serde_json::to_value(&c.doc).unwrap();
  change(&mut a,"Synthetic Reviewer",Role::None,"Remove review authority");click(&mut a,"确认项目授权");
  c.sync_confirm_pull();assert_eq!(serde_json::to_value(&c.doc).unwrap(),prior);assert_eq!(c.sync.version(&key),1);assert!(c.sync.export_backup(&key,&dir).is_err());c.sync.last_poll=None;capture(&mut c,"R17L_zh_revoked");
  let (bytes,digest):(Vec<u8>,String)=a.sync.db.as_ref().unwrap().query_row("SELECT data,sha256 FROM snapshots WHERE project=? AND version=2",[&key],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
  assert_eq!(eng_bundle::sha256_bytes(&bytes),digest);let(_,doc)=unpack_ecp_bundle(&bytes).unwrap();assert_eq!(doc.entities[0].name,"Synthetic V2 model");
  let new_db=Connection::open(&path).unwrap();assert_eq!(role(&new_db,&doc.project_id,"Synthetic Reviewer").unwrap(),Role::None);assert_eq!(role(&new_db,&doc.project_id,"Synthetic Editor").unwrap(),Role::Editor);assert_eq!(epoch(&new_db,&key).unwrap(),6);
  let audit_count:i64=new_db.query_row("SELECT count(*) FROM collaboration_access_events WHERE project=?",[&key],|r|r.get(0)).unwrap();assert_eq!(audit_count,6);
  let ee=Connection::open_in_memory().unwrap();init(&ee).unwrap();assert_eq!(role(&ee,&doc.project_id,"Synthetic Reviewer").unwrap(),Role::Open);
  if let Some(out)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let out=PathBuf::from(out);std::fs::write(out.join("R17L_shared_v2.ecp"),&bytes).unwrap();let audit:Vec<_>={let mut stmt=new_db.prepare("SELECT epoch,actor,target,previous_role,new_role,note,stamp FROM collaboration_access_events WHERE project=? ORDER BY epoch").unwrap();stmt.query_map([&key],|r|Ok(serde_json::json!({"epoch":r.get::<_,i64>(0)?,"actor":r.get::<_,String>(1)?,"target":r.get::<_,String>(2)?,"before":r.get::<_,String>(3)?,"after":r.get::<_,String>(4)?,"note":r.get::<_,String>(5)?,"stamp":r.get::<_,String>(6)?}))).unwrap().collect::<rusqlite::Result<_>>().unwrap()};std::fs::write(out.join("R17L_audit.json"),serde_json::to_vec_pretty(&serde_json::json!({"project":key,"events":audit,"snapshot_sha":digest})).unwrap()).unwrap();}
  drop(new_db);drop(twin);drop(a);drop(b);drop(c);drop(d);std::fs::remove_dir_all(dir).unwrap();
 }
}
