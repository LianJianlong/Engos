//! Offline transfer of a selected checked shared snapshot, not remote authentication.
use super::*;
use serde::{Deserialize,Serialize};
use std::collections::BTreeSet;
use std::io::{Cursor,Read,Write};
use zip::{ZipArchive,ZipWriter,write::SimpleFileOptions};
const MAX_ECP:u64=128*1024*1024;
const MAX_MANIFEST:u64=64*1024;
const MAX_PACKAGE:u64=MAX_ECP+MAX_MANIFEST+1024*1024;
const SCHEMA:&str="engos.offline-handoff/1";
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest{schema:String,project:String,version:i64,head:i64,revision:u32,author:String,note:String,stamp:String,note_sha256:String,ecp_sha256:String,ecp_bytes:u64,exporter:String,recipient:String,basis:String}
#[derive(Clone,Debug,PartialEq,Eq)]
struct SendCandidate{manifest:Manifest}
#[derive(Clone,Debug,PartialEq,Eq)]
struct ReceiveCandidate{manifest:Manifest,path:String,expected:String,actor:String,note:String}
#[derive(Default)]
pub(super) struct HandoffUi{version:i64,recipient:String,basis:String,send:Option<SendCandidate>,path:String,expected:String,receipt_note:String,receive:Option<ReceiveCandidate>,result:String,receive_mode:bool}
impl HandoffUi{pub(super) fn pending(&self)->bool{self.send.is_some()||self.receive.is_some()}}
fn text_ok(s:&str,n:usize)->bool{!s.trim().is_empty()&&s.chars().count()<=n&&!s.chars().any(|c|c.is_control()&&c!='\n'&&c!='\t')}
fn digest_ok(s:&str)->bool{s.len()==64&&s.bytes().all(|c|c.is_ascii_digit()||matches!(c,b'a'..=b'f'))}
fn read_bounded(path:&std::path::Path,max:u64)->Result<Vec<u8>>{
 let f=std::fs::File::open(path)?;let md=f.metadata()?;if !md.is_file()||md.len()>max{return Err("交接文件过大或无效".into());}
 let mut bytes=Vec::new();f.take(max+1).read_to_end(&mut bytes)?;if bytes.len() as u64>max{return Err("交接文件过大或无效".into());}Ok(bytes)
}
fn validate_ecp(data:&[u8],m:&Manifest)->Result<ProjectDocument>{
 if data.len() as u64!=m.ecp_bytes||data.len() as u64>MAX_ECP||eng_bundle::sha256_bytes(data)!=m.ecp_sha256{return Err("交接工程字节摘要或大小不匹配".into());}
 // Check nested ZIP metadata before normal ECP parsing; no file extraction or execution.
 let mut z=ZipArchive::new(Cursor::new(data))?;if z.len()>32{return Err("交接工程档案结构无效".into());}
 let mut seen=BTreeSet::new();let mut total=0u64;
 for i in 0..z.len(){let f=z.by_index(i)?;if !seen.insert(f.name().to_owned())||f.enclosed_name().is_none(){return Err("交接工程档案结构无效".into());}total=total.checked_add(f.size()).ok_or("交接工程档案结构无效")?;if total>MAX_ECP{return Err("交接文件过大或无效".into());}}
 // Read the required state/manifest bounded before using the canonical ECP verifier.
 for name in ["manifest.json","domain/project_state.json"]{let mut f=z.by_name(name)?;let limit=if name=="manifest.json"{MAX_MANIFEST}else{MAX_ECP};let mut buf=Vec::new();f.by_ref().take(limit+1).read_to_end(&mut buf)?;if buf.len() as u64>limit{return Err("交接文件过大或无效".into());}}
 let doc=checked_bundle(data,Some(&m.ecp_sha256),&m.project)?;if doc.revision!=m.revision{return Err("交接工程修订不匹配".into());}Ok(doc)
}
fn manifest_ok(m:&Manifest)->Result<()>{
 if m.schema!=SCHEMA||m.version<=0||m.head<m.version||!text_ok(&m.project,500)||!text_ok(&m.author,32)||!text_ok(&m.note,500)||!text_ok(&m.exporter,32)||!text_ok(&m.recipient,120)||!text_ok(&m.basis,500)||chrono::DateTime::parse_from_rfc3339(&m.stamp).is_err()||!digest_ok(&m.note_sha256)||!digest_ok(&m.ecp_sha256){return Err("交接清单信息无效".into());}
 if version_review::note_digest(&m.project,m.version,&m.author,m.revision,&m.note,&m.stamp,&m.ecp_sha256)!=m.note_sha256{return Err("交接版本来源摘要不匹配".into());}Ok(())
}
fn source(db:&Connection,key:&str,user:&str,v:i64,recipient:&str,basis:&str)->Result<(Manifest,Vec<u8>)>{
 access::require(db,key,user,false)?;
 if !text_ok(recipient,120)||!text_ok(basis,500){return Err("填写接收方及1–500字交接依据".into());}
 let (_,side)=version_review::checked_version(db,key,v)?;
 let (data,recorded):(Vec<u8>,Option<String>)=db.query_row("SELECT data,sha256 FROM snapshots WHERE project=? AND version=?",params![key,v],|r|Ok((r.get(0)?,r.get(1)?)))?;
 let (author,revision,note,stamp,note_sha256):(String,u32,String,String,String)=db.query_row("SELECT author,revision,note,stamp,note_sha256 FROM snapshot_notes WHERE project=? AND version=?",params![key,v],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?.ok_or("旧版缺少已核交接来源记录")?;
 if recorded.as_deref()!=Some(&side.sha){return Err("旧版缺少已核交接来源记录".into());}
 let m=Manifest{schema:SCHEMA.into(),project:key.into(),version:v,head:latest(db,key)?,revision,author,note,stamp,note_sha256,ecp_sha256:side.sha,ecp_bytes:data.len() as u64,exporter:user.into(),recipient:recipient.trim().into(),basis:basis.trim().into()};manifest_ok(&m)?;validate_ecp(&data,&m)?;Ok((m,data))
}
fn package(m:&Manifest,data:&[u8])->Result<Vec<u8>>{
 let mut z=ZipWriter::new(Cursor::new(Vec::new()));let o=SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
 z.start_file("handoff.json",o)?;z.write_all(&serde_json::to_vec_pretty(m)?)?;z.start_file("project.ecp",o)?;z.write_all(data)?;Ok(z.finish()?.into_inner())
}
fn inspect(path:&str,expected:&str)->Result<(Manifest,Vec<u8>)>{
 if !digest_ok(expected){return Err("输入独立取得的64位SHA256".into());}
 let data=read_bounded(std::path::Path::new(path),MAX_PACKAGE)?;if eng_bundle::sha256_bytes(&data)!=expected{return Err("交接包SHA256与独立提供值不一致".into());}
 let mut z=ZipArchive::new(Cursor::new(data))?;if z.len()!=2{return Err("交接包应仅含清单和ECP".into());}
 let mut names=BTreeSet::new();for i in 0..z.len(){names.insert(z.by_index(i)?.name().to_owned());}
 if names!=BTreeSet::from(["handoff.json".to_owned(),"project.ecp".to_owned()]){return Err("交接包应仅含清单和ECP".into());}
 let mut buf=Vec::new();{let mut f=z.by_name("handoff.json")?;if f.size()>MAX_MANIFEST{return Err("交接文件过大或无效".into());}f.by_ref().take(MAX_MANIFEST+1).read_to_end(&mut buf)?;}if buf.len() as u64>MAX_MANIFEST{return Err("交接文件过大或无效".into());}
 let m:Manifest=serde_json::from_slice(&buf)?;manifest_ok(&m)?;
 let mut ecp=Vec::new();{let mut f=z.by_name("project.ecp")?;if f.size()!=m.ecp_bytes||f.size()>MAX_ECP{return Err("交接工程字节摘要或大小不匹配".into());}f.by_ref().take(MAX_ECP+1).read_to_end(&mut ecp)?;}validate_ecp(&ecp,&m)?;Ok((m,ecp))
}
impl Sync{
 fn handoff_send_preview(&mut self,key:&str)->Result<()>{
  if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}if self.handoff.pending(){return Err("先确认或取消离线交接候选".into());}
  let (m,_)=source(self.db.as_ref().ok_or("未连接")?,key,&self.user,self.handoff.version,&self.handoff.recipient,&self.handoff.basis)?;
  self.handoff.send=Some(SendCandidate{manifest:m});Ok(())
 }
 fn handoff_send_confirm(&mut self,key:&str,dir:&std::path::Path)->Result<()>{
  if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}
  let p=self.handoff.send.as_ref().ok_or("缺少离线交接预览")?;
  let db=self.db.as_mut().ok_or("未连接")?;let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
  let (m,ecp)=source(&tx,key,&self.user,self.handoff.version,&self.handoff.recipient,&self.handoff.basis)?;
  if m!=p.manifest{return Err("交接候选已过期；取消并重新预览".into());}
  let bytes=package(&m,&ecp)?;let sha=eng_bundle::sha256_bytes(&bytes);
  std::fs::create_dir_all(dir)?;let file=dir.join(format!("handoff-v{}-{}.zip",m.version,&sha[..16]));recovery::write_new(&file,&bytes)?;
  // No shared DB content or project version altered; file itself records the handoff.
  tx.commit()?;self.handoff.send=None;self.handoff.result=format!("{}\nSHA256: {}",file.display(),sha);self.message="离线交接包已保存；另行提供完整SHA256".into();Ok(())
 }
 fn handoff_receive_preview(&mut self)->Result<()>{
  if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}if self.handoff.pending(){return Err("先确认或取消离线交接候选".into());}
  if !text_ok(&self.handoff.receipt_note,500){return Err("填写1–500字接收核验依据".into());}
  let expected=self.handoff.expected.trim().to_ascii_lowercase();let path=self.handoff.path.trim().to_owned();let (m,_)=inspect(&path,&expected)?;
  self.handoff.receive=Some(ReceiveCandidate{manifest:m,path,expected,actor:self.user.clone(),note:self.handoff.receipt_note.trim().into()});Ok(())
 }
 fn handoff_receive_confirm(&mut self,dir:&std::path::Path)->Result<()>{
  if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}
  let p=self.handoff.receive.as_ref().ok_or("缺少离线交接预览")?;
  if p.actor!=self.user||p.path!=self.handoff.path.trim()||p.expected!=self.handoff.expected.trim().to_ascii_lowercase()||p.note!=self.handoff.receipt_note.trim(){return Err("交接候选已过期；取消并重新预览".into());}
  let (m,ecp)=inspect(&p.path,&p.expected)?;if m!=p.manifest{return Err("交接候选已过期；取消并重新预览".into());}
  let receipt=serde_json::json!({"schema":"engos.offline-receipt/1","handoff_sha256":p.expected,"source":m,"receiver_local_account":p.actor,"receiver_note":p.note,"received_utc":Utc::now().to_rfc3339(),"scope":"File integrity checked against separately supplied SHA256; sender identity, legal acceptance and professional approval not verified. Local project and shared database unchanged."});
  std::fs::create_dir_all(dir)?;let tmp=dir.join(format!(".receiving-{}",Uuid::new_v4()));std::fs::create_dir(&tmp)?;
  let result=(||->Result<PathBuf>{recovery::write_new(&tmp.join("project.ecp"),&ecp)?;recovery::write_new(&tmp.join("receipt.json"),&serde_json::to_vec_pretty(&receipt)?)?;let final_dir=dir.join(format!("received-v{}-{}",m.version,Uuid::new_v4()));std::fs::rename(&tmp,&final_dir)?;Ok(final_dir)})();
  let final_dir=match result{Ok(p)=>p,Err(e)=>{let _=std::fs::remove_dir_all(&tmp);return Err(e);}};
  self.handoff.receive=None;self.handoff.result=final_dir.display().to_string();self.message="交接核验完成；已另存ECP与核验回执".into();Ok(())
 }
 pub(super) fn handoff_panel(&mut self,ui:&mut Ui,key:&str,dir:&std::path::Path,role:access::Role){
  let ctx=ui.ctx().clone();let t=|s|crate::localize::tr(&ctx,s).to_string();
  ui.strong(t("离线版本交接"));ui.small(t("只核验文件完整性；不验证远端身份，不覆盖当前工程"));
  ui.horizontal(|ui|{ui.add_enabled_ui(!self.handoff.pending(),|ui|{ui.selectable_value(&mut self.handoff.receive_mode,false,t("发送已签入版本"));ui.selectable_value(&mut self.handoff.receive_mode,true,t("接收核验"));});});
  let mut preview=false;let mut confirm=false;let mut cancel=false;
  if !self.handoff.receive_mode{
   if role==access::Role::None{ui.colored_label(SW_ERR,t("非项目成员，无权读取或操作共享工程"));}
   else{
    if self.handoff.version<=0{self.handoff.version=self.head.max(1);}
    ui.horizontal(|ui|{ui.label(t("选择共享版本"));ui.add(egui::DragValue::new(&mut self.handoff.version).range(1..=self.head.max(1)));});
    ui.label(t("接收方"));ui.add(egui::TextEdit::singleline(&mut self.handoff.recipient).char_limit(120));
    ui.add(egui::TextEdit::multiline(&mut self.handoff.basis).desired_rows(2).char_limit(500).hint_text(t("交接依据")));
    if crate::icons::action_button(ui,SwIcon::ExportArrow,"预览离线交接包",!self.handoff.pending()&&self.head>0,false).clicked(){preview=true;}
   }
  }else{
   ui.label(t("本机交接包路径"));ui.add(egui::TextEdit::singleline(&mut self.handoff.path).hint_text("…/handoff-v1.zip"));
   ui.label(t("独立取得的完整SHA256"));ui.add(egui::TextEdit::multiline(&mut self.handoff.expected).desired_rows(2).char_limit(64));
   ui.add(egui::TextEdit::multiline(&mut self.handoff.receipt_note).desired_rows(2).char_limit(500).hint_text(t("接收核验依据")));
   if crate::icons::action_button(ui,SwIcon::SearchGlass,"预览接收核验",!self.handoff.pending(),false).clicked(){preview=true;}
  }
  let m=self.handoff.send.as_ref().map(|p|&p.manifest).or_else(||self.handoff.receive.as_ref().map(|p|&p.manifest));
  if let Some(m)=m{ui.group(|ui|{ui.label(format!("{} · V{} / V{} · Rev {}",m.project,m.version,m.head,m.revision));ui.label(format!("{}: {}",t("签入账号"),m.author));ui.label(&m.note);ui.label(&m.stamp);ui.small(format!("SHA256: {}",m.ecp_sha256));ui.label(format!("{}: {}",t("接收方"),m.recipient));ui.label(&m.basis);ui.horizontal(|ui|{if crate::icons::action_button(ui,SwIcon::CheckOk,"确认离线交接",true,false).clicked(){confirm=true;}if crate::icons::action_button(ui,SwIcon::ClearX,"取消离线交接候选",true,false).clicked(){cancel=true;}});});}
  if cancel{self.handoff.send=None;self.handoff.receive=None;}
  if preview{let r=if self.handoff.receive_mode{self.handoff_receive_preview()}else{self.handoff_send_preview(key)};self.message=match r{Ok(())=>"离线交接候选待确认".into(),Err(e)=>e.to_string()};}
  if confirm{let r=if self.handoff.receive_mode{self.handoff_receive_confirm(dir)}else{self.handoff_send_confirm(key,dir)};if let Err(e)=r{self.message=e.to_string();}}
  if !self.handoff.result.is_empty(){let mut result=self.handoff.result.as_str();ui.add(egui::TextEdit::multiline(&mut result).desired_rows(3));}
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 use crate::compact_ui_tests::{capture,click,full_click};
 fn account(app:&mut EngCraftDesktopApp,path:&std::path::Path,name:&str){
  let db=Connection::open(path).unwrap();init(&db).unwrap();app.sync.db=Some(db);app.sync.login=name.into();app.sync.password="synthetic-handoff-test-password".into();app.switch_module(ModuleId::SyncOperation);app.ui_lang=UiLang::ZhCn;click(app,"注册并登录");assert_eq!(app.sync.user,name);
 }
 fn publish(app:&mut EngCraftDesktopApp,note:&str){
  app.sync.tab(Page::Project);app.sync.last_poll=None;click(app,"签出编辑");app.sync.note=note.into();click(app,"签入并释放锁");
 }
 #[test]
 fn r17m_actual_offline_handoff_historical_version_and_independent_receipt(){
  let root=std::env::temp_dir().join(format!("engos-r17m-{}",Uuid::new_v4()));let send=root.join("send");let recv=root.join("receive");std::fs::create_dir_all(&send).unwrap();std::fs::create_dir_all(&recv).unwrap();
  let mut a=EngCraftDesktopApp::initial();let mut b=EngCraftDesktopApp::blank();let key=a.doc.project_id.clone();a.export_dir=send.clone();b.export_dir=recv.clone();
  account(&mut a,&root.join("sender.sqlite"),"Synthetic Sender");account(&mut b,&root.join("receiver.sqlite"),"Synthetic Receiver");
  a.doc.entities[0].name="Synthetic V1 handoff source".into();a.recompute_all();publish(&mut a,"Synthetic V1 source basis");assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),1);
  a.doc.entities[0].name="Synthetic V2 later source".into();a.recompute_all();publish(&mut a,"Synthetic V2 later version");assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),2);
  let (original,source_sha):(Vec<u8>,String)=a.sync.db.as_ref().unwrap().query_row("SELECT data,sha256 FROM snapshots WHERE project=? AND version=1",[&key],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"离线版本交接");assert!(a.sync.page==Page::Handoff);
  a.sync.handoff.version=1;a.sync.handoff.recipient="Synthetic Receiver".into();a.sync.handoff.basis="Synthetic issue for technical review".into();click(&mut a,"预览离线交接包");assert!(a.sync.handoff.send.is_some(),"{}",a.sync.message);capture(&mut a,"R17M_zh_send_preview");assert_eq!(a.sync.handoff.send.as_ref().unwrap().manifest.version,1);assert_eq!(a.sync.handoff.send.as_ref().unwrap().manifest.head,2);
  click(&mut a,"取消离线交接候选");assert!(!a.sync.handoff.pending());assert!(std::fs::read_dir(&send).unwrap().next().is_none());
  click(&mut a,"预览离线交接包");a.sync.handoff.basis="Changed basis".into();click(&mut a,"确认离线交接");assert!(a.sync.handoff.pending());assert!(a.sync.message.contains("过期"));click(&mut a,"取消离线交接候选");
  a.sync.handoff.basis="Synthetic issue for technical review".into();click(&mut a,"预览离线交接包");click(&mut a,"确认离线交接");assert!(!a.sync.handoff.pending(),"{}",a.sync.message);let file=std::fs::read_dir(&send).unwrap().next().unwrap().unwrap().path();let bytes=std::fs::read(&file).unwrap();let sha=eng_bundle::sha256_bytes(&bytes);assert!(a.sync.handoff.result.contains(&sha));capture(&mut a,"R17M_zh_send_saved");
  // The same version, basis and recipient generate identical bytes; never overwrite existing delivery.
  click(&mut a,"预览离线交接包");click(&mut a,"确认离线交接");assert!(a.sync.handoff.pending());assert_eq!(std::fs::read(&file).unwrap(),bytes);assert_eq!(std::fs::read_dir(&send).unwrap().count(),1);click(&mut a,"取消离线交接候选");

  let (m,d)=inspect(file.to_str().unwrap(),&sha).unwrap();assert_eq!(m.ecp_sha256,source_sha);assert_eq!(d,original);assert_eq!(m.version,1);assert_eq!(m.head,2);assert_eq!(m.author,"Synthetic Sender");assert_eq!(unpack_ecp_bundle(&d).unwrap().1.entities[0].name,"Synthetic V1 handoff source");
  // Receiving database is independent and has no shared version/project membership.
  let prior=serde_json::to_value(b.export_snapshot()).unwrap();let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut b,&ctx,"离线版本交接");click(&mut b,"接收核验");assert!(b.sync.handoff.receive_mode);
  b.sync.handoff.path=file.display().to_string();b.sync.handoff.expected="0".repeat(64);b.sync.handoff.receipt_note="Synthetic independently communicated checksum".into();click(&mut b,"预览接收核验");assert!(!b.sync.handoff.pending());assert!(b.sync.message.contains("不一致"));capture(&mut b,"R17M_zh_wrong_sha");
  b.sync.handoff.expected=sha.clone();click(&mut b,"预览接收核验");assert!(b.sync.handoff.receive.is_some(),"{}",b.sync.message);capture(&mut b,"R17M_zh_receive_preview");
  let mut damaged=bytes.clone();damaged[10]^=1;std::fs::write(&file,&damaged).unwrap();click(&mut b,"确认离线交接");assert!(b.sync.handoff.pending());assert!(b.sync.message.contains("不一致"));assert!(std::fs::read_dir(&recv).unwrap().next().is_none());click(&mut b,"取消离线交接候选");std::fs::write(&file,&bytes).unwrap();
  // Even a recalculated outer digest cannot excuse an invalid embedded ECP.
  let bad=root.join("mismatch.zip");let mut bad_ecp=original.clone();bad_ecp[0]^=1;let bad_zip=package(&m,&bad_ecp).unwrap();std::fs::write(&bad,&bad_zip).unwrap();assert!(inspect(bad.to_str().unwrap(),&eng_bundle::sha256_bytes(&bad_zip)).is_err());
  click(&mut b,"预览接收核验");assert!(b.sync.handoff.pending());b.ui_lang=UiLang::EnUs;capture(&mut b,"R17M_en_receive_preview");click(&mut b,"Confirm offline handoff");assert!(!b.sync.handoff.pending(),"{}",b.sync.message);capture(&mut b,"R17M_en_received");
  let received=std::fs::read_dir(&recv).unwrap().next().unwrap().unwrap().path();let received_ecp=std::fs::read(received.join("project.ecp")).unwrap();let receipt:serde_json::Value=serde_json::from_slice(&std::fs::read(received.join("receipt.json")).unwrap()).unwrap();assert_eq!(received_ecp,original);assert_eq!(receipt["handoff_sha256"],sha);assert_eq!(receipt["source"]["version"],1);assert_eq!(receipt["receiver_local_account"],"Synthetic Receiver");assert_eq!(serde_json::to_value(b.export_snapshot()).unwrap(),prior);assert_eq!(latest(b.sync.db.as_ref().unwrap(),&key).unwrap(),0);assert_eq!(latest(a.sync.db.as_ref().unwrap(),&key).unwrap(),2);
  let count:i64=b.sync.db.as_ref().unwrap().query_row("SELECT count(*) FROM collaboration_access",[],|r|r.get(0)).unwrap();assert_eq!(count,0);
  // Controlled-project outsider is denied before reading source.
  let db=a.sync.db.as_ref().unwrap();db.execute("INSERT INTO collaboration_access VALUES (?, 'Synthetic Sender', 1)",[&key]).unwrap();assert!(source(db,&key,"Synthetic Outsider",1,"Recipient","basis").is_err());
  // Legacy snapshot without metadata or byte digest cannot be repackaged as verified.
  db.execute("INSERT INTO snapshots(project,version,data,sha256) VALUES (?,3,?,NULL)",params![key,original]).unwrap();assert!(source(db,&key,"Synthetic Sender",3,"Recipient","basis").is_err());
  if let Some(out)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let out=PathBuf::from(out);std::fs::write(out.join("R17M_handoff.zip"),&bytes).unwrap();std::fs::write(out.join("R17M_received.ecp"),&received_ecp).unwrap();std::fs::write(out.join("R17M_receipt.json"),serde_json::to_vec_pretty(&receipt).unwrap()).unwrap();std::fs::write(out.join("R17M_expected_sha.txt"),sha).unwrap();}
  drop(a);drop(b);std::fs::remove_dir_all(root).unwrap();
 }
}
