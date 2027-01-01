//! Local collaboration task event store. Actor is the authenticated in-process
//! Argon2 session, never a free-text "user" field. Same-OS-user trust boundary.
use super::*;
mod offline_review;
pub(super) use offline_review::TaskReviewUi;
use chrono::NaiveDate;
use serde::{Deserialize,Serialize};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub(super) enum Scope{Project,Component(Uuid),Floor(String)}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
enum State{Open,Submitted,Closed}
impl State{fn label(self)->&'static str{match self{Self::Open=>"待处理",Self::Submitted=>"待任务复核",Self::Closed=>"任务已关闭（版本记录）"}}}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
enum Action{Create,Comment,Reply,Submit,Return,Close}
impl Action{fn label(self)->&'static str{match self{Self::Create=>"创建协同任务",Self::Comment=>"添加任务留言",Self::Reply=>"回复任务留言",Self::Submit=>"提交任务完成",Self::Return=>"退回协同任务",Self::Close=>"确认关闭任务"}}}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
struct Header{id:Uuid,project:String,anchor_version:i64,anchor_sha:String,scope:Scope,creator:String,owner:String,due:String,title:String}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
struct Body{header:Header,seq:u32,previous:Option<String>,actor:String,action:Action,state:State,note:String,reply_to:Option<u32>,evidence_version:Option<i64>,evidence_sha:Option<String>,stamp:chrono::DateTime<Utc>}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
struct Event{body:Body,sha256:String}
#[derive(Debug,Clone,Serialize)]
struct Draft{key:String,actor:String,task:Uuid,action:Action,anchor_version:i64,scope:Scope,owner:String,due:String,title:String,note:String,reply_to:Option<u32>}
#[derive(Debug,Clone)]
struct Preview{draft_sha:String,event:Event}
#[derive(Default)]
pub(super) struct TaskUi{selected:Option<Uuid>,draft:Option<Draft>,preview:Option<Preview>,err:Option<String>}
impl TaskUi{pub(super) fn pending(&self)->bool{self.draft.is_some()}}
fn sha<T:Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).unwrap()).unwrap())}
fn date(s:&str)->Option<NaiveDate>{let d=NaiveDate::parse_from_str(s,"%Y-%m-%d").ok()?;(d.format("%Y-%m-%d").to_string()==s).then_some(d)}
fn text_ok(s:&str,n:usize)->bool{!s.trim().is_empty()&&s.chars().count()<=n}
fn scope_ok(doc:&ProjectDocument,s:&Scope)->bool{match s{Scope::Project=>true,Scope::Component(id)=>doc.entities.iter().filter(|e|e.id==*id).count()==1,Scope::Floor(f)=>!f.trim().is_empty()&&doc.entities.iter().any(|e|e.storey==*f)}}
fn scope_name(doc:&ProjectDocument,s:&Scope)->String{match s{Scope::Project=>"".into(),Scope::Component(id)=>doc.entities.iter().find(|e|e.id==*id).map(|e|format!("{} · {}",e.name,id)).unwrap_or_else(||id.to_string()),Scope::Floor(f)=>f.clone()}}
fn label(ui:&Ui,s:&str)->String{crate::localize::tr(ui.ctx(),s).into()}
fn accounts(db:&Connection)->Result<BTreeSet<String>>{let mut stmt=db.prepare("SELECT name FROM accounts ORDER BY name")?;let names=stmt.query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<BTreeSet<_>>>()?;Ok(names)}
fn checked_anchor(db:&Connection,key:&str,v:i64,digest:&str)->Result<ProjectDocument>{
 let(doc,side)=version_review::checked_version(db,key,v)?;
 if side.sha!=digest{return Err("协同任务关联档案摘要已变化".into());}Ok(doc)
}
fn history(db:&Connection,key:&str)->Result<BTreeMap<Uuid,Vec<Event>>>{
 let mut stmt=db.prepare("SELECT task,seq,body,sha256 FROM collaboration_task_events WHERE project=? ORDER BY task,seq")?;
 let raw=stmt.query_map([key],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u32>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 if raw.len()>4096{return Err("协同任务记录超过容量上限".into());}
 let names=accounts(db)?;let mut map=BTreeMap::<Uuid,Vec<Event>>::new();
 let mut checked=BTreeMap::<(i64,String),ProjectDocument>::new();
 for (task,seq,body,digest) in raw{
  let b:Body=serde_json::from_str(&body).map_err(|_|"协同任务记录无法读取")?;
  let h=&b.header;
  if digest!=sha(&b)||h.id.to_string()!=task||b.seq!=seq||h.project!=key||h.owner==h.creator||!names.contains(&h.owner)||!names.contains(&h.creator)||!names.contains(&b.actor)||date(&h.due).is_none()||!text_ok(&h.title,120)||!text_ok(&b.note,2000){return Err("协同任务记录摘要或字段异常".into());}
  let anchor=(h.anchor_version,h.anchor_sha.clone());
  if !checked.contains_key(&anchor){checked.insert(anchor.clone(),checked_anchor(db,key,anchor.0,&anchor.1)?);}
  if !scope_ok(&checked[&anchor],&h.scope){return Err("任务定位在关联版本不存在".into());}
  if let (Some(v),Some(hash))=(b.evidence_version,b.evidence_sha.as_ref()){
   let refkey=(v,hash.clone());if v<h.anchor_version{return Err("任务完成版本早于关联版本".into());}
   if !checked.contains_key(&refkey){checked.insert(refkey.clone(),checked_anchor(db,key,v,hash)?);}
  }else if b.evidence_version.is_some()||b.evidence_sha.is_some(){return Err("任务完成证据不完整".into());}
  let list=map.entry(h.id).or_default();
  if let Some(prev)=list.last(){
   if &prev.body.header!=h||b.seq!=prev.body.seq.checked_add(1).ok_or("协同任务版本已达上限")?||b.previous.as_deref()!=Some(&prev.sha256)||b.stamp<prev.body.stamp{return Err("协同任务历史链异常".into());}
   let mut expected=prev.body.state;
   match b.action{
    Action::Comment if b.reply_to.is_none()=>{},
    Action::Reply if b.reply_to.is_some_and(|s|list.iter().any(|e|e.body.seq==s&&matches!(e.body.action,Action::Comment|Action::Reply)))=>{},
    Action::Submit if expected==State::Open&&b.actor==h.owner&&b.evidence_version.is_some()&&b.reply_to.is_none()=>expected=State::Submitted,
    Action::Return if expected==State::Submitted&&b.actor==h.creator&&b.evidence_version.is_none()&&b.reply_to.is_none()=>expected=State::Open,
    Action::Close if expected==State::Submitted&&b.actor==h.creator&&b.reply_to.is_none()=>{
      let submitted=list.iter().rev().find(|r|r.body.action==Action::Submit).ok_or("任务缺少提交记录")?;
      if (b.evidence_version,b.evidence_sha.as_ref())!=(submitted.body.evidence_version,submitted.body.evidence_sha.as_ref()){return Err("关闭任务与提交版本不一致".into());}
      expected=State::Closed;
    }
    _=>return Err("协同任务权限或状态转换无效".into()),
   }
   if b.state!=expected||(!matches!(b.action,Action::Submit|Action::Close)&&b.evidence_version.is_some()){return Err("协同任务状态记录异常".into());}
  }else if b.seq!=1||b.previous.is_some()||b.actor!=h.creator||b.action!=Action::Create||b.state!=State::Open||b.evidence_version.is_some()||b.reply_to.is_some(){return Err("协同任务首条记录异常".into());}
  list.push(Event{body:b,sha256:digest});
 }Ok(map)
}
fn permitted(actor:&str,header:&Header,state:State,action:Action)->bool{match action{Action::Comment|Action::Reply=>true,Action::Submit=>state==State::Open&&actor==header.owner,Action::Return|Action::Close=>state==State::Submitted&&actor==header.creator,Action::Create=>false}}
fn build(db:&Connection,d:&Draft,user:&str,base:i64,stamp:chrono::DateTime<Utc>)->Result<Event>{
 if user.is_empty()||user!=d.actor||!accounts(db)?.contains(user){return Err("任务候选与当前本机账号不一致".into());}
 access::require(db,&d.key,user,false)?;
 if !text_ok(&d.note,2000){return Err("填写1–2000字任务内容或证据".into());}
 let all=history(db,&d.key)?;
 let (header,seq,previous,state,evidence_version,evidence_sha)=if d.action==Action::Create{
  if all.contains_key(&d.task){return Err("协同任务ID重复".into());}
  if !text_ok(&d.title,120)||d.owner==user||!accounts(db)?.contains(&d.owner)||date(&d.due).is_none_or(|x|x<Utc::now().date_naive()){return Err("填写任务名称、不同的有效责任账号及有效截止日".into());}
  access::require(db,&d.key,&d.owner,false)?;
  let(doc,side)=version_review::checked_version(db,&d.key,d.anchor_version)?;
  if !scope_ok(&doc,&d.scope){return Err("任务定位在关联版本不存在".into());}
  (Header{id:d.task,project:d.key.clone(),anchor_version:d.anchor_version,anchor_sha:side.sha,scope:d.scope.clone(),creator:user.into(),owner:d.owner.clone(),due:d.due.clone(),title:d.title.trim().into()},1,None,State::Open,None,None)
 }else{
  let list=all.get(&d.task).ok_or("协同任务不存在")?;let prev=list.last().unwrap();let h=&prev.body.header;
  if !permitted(user,h,prev.body.state,d.action){return Err("当前账号无权执行此任务状态转换".into());}
  let (state,v,hash)=match d.action{
   Action::Submit=>{
    let head=latest(db,&d.key)?;if base!=head||head<h.anchor_version{return Err("先拉取或签入当前共享版本，再提交任务".into());}
    let(_,side)=version_review::checked_version(db,&d.key,head)?;(State::Submitted,Some(head),Some(side.sha))
   }
   Action::Close=>{
    let p=list.iter().rev().find(|r|r.body.action==Action::Submit).ok_or("任务缺少提交记录")?;
    let v=p.body.evidence_version.ok_or("任务完成证据不完整")?;let sha=p.body.evidence_sha.clone().ok_or("任务完成证据不完整")?;
    if latest(db,&d.key)?!=v||base!=v{return Err("提交版本与当前共享/本地版本不同；请退回重提或先拉取".into());}
    checked_anchor(db,&d.key,v,&sha)?;(State::Closed,Some(v),Some(sha))
   }
   Action::Return=>(State::Open,None,None),
   Action::Comment=>(prev.body.state,None,None),
   Action::Reply=>{if !d.reply_to.is_some_and(|s|list.iter().any(|e|e.body.seq==s&&matches!(e.body.action,Action::Comment|Action::Reply))){return Err("请选择有效留言作为回复对象".into());}(prev.body.state,None,None)},
   Action::Create=>unreachable!(),
  };
  (h.clone(),prev.body.seq.checked_add(1).ok_or("协同任务版本已达上限")?,Some(prev.sha256.clone()),state,v,hash)
 };
 let body=Body{header,seq,previous,actor:user.into(),action:d.action,state,note:d.note.trim().into(),reply_to:if d.action==Action::Reply{d.reply_to}else{None},evidence_version,evidence_sha,stamp};Ok(Event{sha256:sha(&body),body})
}
impl Sync{
 fn task_begin(&mut self,key:&str,action:Action)->Result<()>{
  if self.tasks.pending(){return Err("先确认或取消协同任务候选".into());}
  if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}
  let db=self.db.as_ref().ok_or("未连接")?;
  access::require(db,key,&self.user,false)?;
  let d=if action==Action::Create{let head=latest(db,key)?;if head<=0{return Err("先发布共享版本，再创建协同任务".into());}
   Draft{key:key.into(),actor:self.user.clone(),task:Uuid::new_v4(),action,anchor_version:head,scope:Scope::Project,owner:String::new(),due:String::new(),title:String::new(),note:String::new(),reply_to:None}
  }else{
   let all=history(db,key)?;let task=self.tasks.selected.ok_or("请选择协同任务")?;let list=all.get(&task).ok_or("协同任务不存在")?;let p=&list.last().unwrap().body;
   if !permitted(&self.user,&p.header,p.state,action){return Err("当前账号无权执行此任务状态转换".into());}
   Draft{key:key.into(),actor:self.user.clone(),task,action,anchor_version:p.header.anchor_version,scope:p.header.scope.clone(),owner:p.header.owner.clone(),due:p.header.due.clone(),title:p.header.title.clone(),note:String::new(),reply_to:None}
  };self.tasks.draft=Some(d);self.tasks.preview=None;Ok(())
 }
 fn task_preview(&mut self,key:&str)->Result<()>{
  if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}
  let d=self.tasks.draft.as_ref().ok_or("没有协同任务候选")?;
  if d.key!=key{return Err("任务候选与当前工程不一致".into());}
  let e=build(self.db.as_ref().ok_or("未连接")?,d,&self.user,self.version(key),Utc::now())?;
  self.tasks.preview=Some(Preview{draft_sha:sha(d),event:e});Ok(())
 }
 fn task_commit(&mut self,key:&str)->Result<()>{
  if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}
  let d=self.tasks.draft.as_ref().ok_or("没有协同任务候选")?;
  let p=self.tasks.preview.as_ref().ok_or("请先预览协同任务")?;
  if d.key!=key||p.draft_sha!=sha(d){return Err("协同任务候选已过期；重新预览".into());}
  let base=self.version(key);let tx=self.db.as_mut().ok_or("未连接")?.transaction_with_behavior(TransactionBehavior::Immediate)?;
  let current=build(&tx,d,&self.user,base,p.event.body.stamp)?;
  if current!=p.event{return Err("协同任务候选已过期；重新预览".into());}
  let count:i64=tx.query_row("SELECT COUNT(*) FROM collaboration_task_events WHERE project=?",[key],|r|r.get(0))?;
  if count>=4096{return Err("协同任务记录已达4096条；未覆盖历史".into());}
  tx.execute("INSERT INTO collaboration_task_events(project,task,seq,body,sha256) VALUES (?,?,?,?,?)",params![key,current.body.header.id.to_string(),current.body.seq,serde_json::to_string(&current.body)?,current.sha256])?;
  history(&tx,key)?;
  tx.execute("INSERT INTO activity(project,author,detail) VALUES (?,?,?)",params![key,self.user,format!("Task {} · {:?}",current.body.header.id,current.body.action)])?;
  tx.commit()?;self.tasks.selected=Some(current.body.header.id);self.tasks.draft=None;self.tasks.preview=None;self.last_poll=None;self.message="协同任务记录已确认".into();Ok(())
 }
 fn task_export(&self,key:&str,dir:&std::path::Path)->Result<PathBuf>{
  if self.user.is_empty()||self.token.is_empty(){return Err("请先登录".into());}
  if self.tasks.pending(){return Err("先确认或取消协同任务候选".into());}
  let db=self.db.as_ref().ok_or("未连接")?;access::require(db,key,&self.user,false)?;let events=history(db,key)?;
  if events.is_empty(){return Err("暂无协同任务记录".into());}
  let payload=serde_json::json!({"project":key,"events":events,"scope":"Local authenticated account task history; not network identity or professional approval"});
  let digest=sha(&payload);let bytes=serde_json::to_vec_pretty(&serde_json::json!({"sha256":digest,"body":payload}))?;
  std::fs::create_dir_all(dir)?;let path=dir.join(format!("collaboration-tasks-{}.json",&digest[..16]));recovery::write_complete(&path,&bytes)?;Ok(path)
 }
 pub(super) fn task_panel(&mut self,ui:&mut Ui,doc:&ProjectDocument,dir:&std::path::Path)->Option<Scope>{
  let key=doc.project_id.as_str();
  let Some(db)=self.db.as_ref()else{return None};
  if access::require(db,key,&self.user,false).is_err(){if self.tasks.pending(){if crate::icons::action_button(ui,SwIcon::ClearX,"取消协同任务候选",true,false).clicked(){self.tasks.draft=None;self.tasks.preview=None;}}return None;}
  let all=match history(db,key){Ok(v)=>v,Err(e)=>{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e.to_string()));return None;}};
  let names=accounts(db).unwrap_or_default().into_iter().filter(|n|access::require(db,key,n,false).is_ok()).collect::<BTreeSet<_>>();
  let scope_doc=self.tasks.draft.as_ref().filter(|d|d.action==Action::Create).and_then(|d|version_review::checked_version(db,key,d.anchor_version).ok().map(|(doc,_)|doc));
  let selected_anchor=self.tasks.selected.and_then(|id|all.get(&id)).and_then(|list|list.last()).and_then(|e|checked_anchor(db,key,e.body.header.anchor_version,&e.body.header.anchor_sha).ok());
  let mut locate=None;
  ui.small(label(ui,"本机认证账号；任务关闭非专业签章"));
  ui.label(format!("{} {}",label(ui,"协同任务"),all.len()));
  if crate::icons::action_button(ui,SwIcon::NewDoc,"创建协同任务",!self.tasks.pending()&&self.head>0,false).clicked(){self.tasks.err=self.task_begin(key,Action::Create).err().map(|e|e.to_string());}
  if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出协同任务 JSON",!all.is_empty()&&!self.tasks.pending(),false).clicked(){self.message=match self.task_export(key,dir){Ok(p)=>format!("备份已导出到 {}",p.display()),Err(e)=>e.to_string()};}
  for (id,list) in &all{let p=&list.last().unwrap().body;if ui.selectable_label(self.tasks.selected==Some(*id),format!("{} · {}",p.header.title,label(ui,p.state.label()))).clicked(){self.tasks.selected=Some(*id);}}
  if let Some(list)=self.tasks.selected.and_then(|id|all.get(&id)){let p=&list.last().unwrap().body;let h=&p.header;
   ui.separator();ui.strong(&h.title);ui.label(format!("{} V{} · {}…",label(ui,"关联共享版本"),h.anchor_version,&h.anchor_sha[..16]));
   ui.label(format!("{}: {}",label(ui,"责任账号"),h.owner));ui.label(format!("{}: {}",label(ui,"创建账号"),h.creator));ui.label(format!("{}: {}",label(ui,"截止日期"),h.due));
   if p.state!=State::Closed&&date(&h.due).is_some_and(|d|d<Utc::now().date_naive()){ui.colored_label(SW_ERR,label(ui,"已逾期（UTC）"));}
   if !matches!(h.scope,Scope::Project){
    ui.label(selected_anchor.as_ref().map(|anchor|scope_name(anchor,&h.scope)).unwrap_or_else(||scope_name(doc,&h.scope)));
    if crate::icons::action_button(ui,SwIcon::ZoomFit,"定位当前本地构件/楼层",scope_ok(doc,&h.scope),false).clicked(){locate=Some(h.scope.clone());}
    if !scope_ok(doc,&h.scope){ui.small(label(ui,"当前本地不存在关联对象；原版本定位保留"));}
   }
   if let Some(e)=list.iter().rev().find(|e|e.body.action==Action::Submit){ui.small(format!("{} V{}",label(ui,"提交完成版本"),e.body.evidence_version.unwrap_or(0)));}
   offline_review::show_attached(self.db.as_ref().unwrap(),key,&self.user,h.id,&list.last().unwrap().sha256,ui);
   if !self.tasks.pending(){
    for action in [Action::Comment,Action::Reply,Action::Submit,Action::Return,Action::Close]{if permitted(&self.user,h,p.state,action)&&crate::icons::action_button(ui,match action{Action::Comment=>SwIcon::NoteAnnotation,Action::Reply=>SwIcon::Undo,Action::Submit=>SwIcon::Complete,Action::Return=>SwIcon::Previous,Action::Close=>SwIcon::CheckOk,Action::Create=>SwIcon::NewDoc},action.label(),true,false).clicked(){self.tasks.err=self.task_begin(key,action).err().map(|e|e.to_string());}}
   }
   ui.collapsing(label(ui,"任务历史及留言"),|ui|{for e in list{let b=&e.body;ui.label(format!("#{} · {} · {}",b.seq,b.actor,label(ui,b.action.label())));ui.small(b.stamp.to_rfc3339());if let Some(r)=b.reply_to{ui.small(format!("{} #{}",label(ui,"回复"),r));}ui.label(&b.note);}});
  }
  let(mut preview,mut commit,mut cancel)=(false,false,false);
  if let Some(d)=self.tasks.draft.as_mut(){
   ui.separator();ui.strong(label(ui,d.action.label()));ui.small(format!("{}: {}",label(ui,"当前认证账号"),d.actor));
   if d.action==Action::Create{
    ui.label(label(ui,"任务名称"));ui.text_edit_singleline(&mut d.title);
    ui.horizontal(|ui|{ui.label(label(ui,"关联共享版本"));ui.add(egui::DragValue::new(&mut d.anchor_version).range(1..=self.head.max(1)));});
    egui::ComboBox::from_id_salt("task_owner").selected_text(if d.owner.is_empty(){label(ui,"选择责任账号")}else{d.owner.clone()}).show_ui(ui,|ui|{for n in names.iter().filter(|n|**n!=self.user){ui.selectable_value(&mut d.owner,n.clone(),n);}});
    ui.label(label(ui,"截止日期 YYYY-MM-DD"));ui.text_edit_singleline(&mut d.due);
    if let Some(src)=&scope_doc{
     let chosen=match &d.scope{Scope::Project=>label(ui,"整个工程"),Scope::Component(_)|Scope::Floor(_)=>scope_name(src,&d.scope)};
     egui::ComboBox::from_id_salt("task_scope").selected_text(chosen).show_ui(ui,|ui|{
      ui.selectable_value(&mut d.scope,Scope::Project,label(ui,"整个工程"));
      let floors=src.entities.iter().map(|e|e.storey.clone()).filter(|s|!s.trim().is_empty()).collect::<BTreeSet<_>>();
      for floor in floors{ui.selectable_value(&mut d.scope,Scope::Floor(floor.clone()),format!("{}: {}",label(ui,"楼层"),floor));}
      for e in &src.entities{ui.selectable_value(&mut d.scope,Scope::Component(e.id),format!("{} · {}",e.name,e.id));}
     });
    }
   }
   if d.action==Action::Reply{if let Some(list)=all.get(&d.task){egui::ComboBox::from_id_salt("task_reply").selected_text(d.reply_to.map(|s|format!("#{s}")).unwrap_or_else(||label(ui,"选择留言"))).show_ui(ui,|ui|{for e in list.iter().filter(|e|matches!(e.body.action,Action::Comment|Action::Reply)){ui.selectable_value(&mut d.reply_to,Some(e.body.seq),format!("#{} · {}",e.body.seq,e.body.actor));}});}}
   ui.label(label(ui,"任务内容 / 证据"));ui.add(egui::TextEdit::multiline(&mut d.note).char_limit(2000).desired_rows(3));
   preview=crate::icons::action_button(ui,SwIcon::SearchGlass,"预览协同任务",true,false).clicked();cancel=crate::icons::action_button(ui,SwIcon::ClearX,"取消协同任务候选",true,false).clicked();
  }
  if let Some(p)=&self.tasks.preview{
   ui.label(format!("#{} · {}",p.event.body.seq,label(ui,p.event.body.state.label())));
   if let Some(v)=p.event.body.evidence_version{ui.small(format!("{} V{}",label(ui,"提交完成版本"),v));}
   let current=self.tasks.draft.as_ref().is_some_and(|d|sha(d)==p.draft_sha);
   commit=crate::icons::action_button(ui,SwIcon::CheckOk,"确认协同任务记录",current,false).clicked();
  }
  if preview{self.tasks.preview=None;self.tasks.err=self.task_preview(key).err().map(|e|e.to_string());}
  if commit{self.tasks.err=self.task_commit(key).err().map(|e|e.to_string());}
  if cancel{self.tasks.draft=None;self.tasks.preview=None;self.tasks.err=None;}
  if let Some(e)=&self.tasks.err{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));}
  locate
 }
}
impl EngCraftDesktopApp{
 pub(super) fn locate_task_scope(&mut self,scope:Scope){
  if !scope_ok(&self.doc,&scope){self.notify("当前本地不存在关联对象；原版本定位保留",true);return;}
  self.navigate(ModuleId::Features);if self.active_module!=ModuleId::Features{return;}
  self.sidebar.pages[1]=0;self.left_tab=LeftTab::FeaturePbs;self.left_pane_visible=true;
  match scope{Scope::Component(id)=>{self.selected_id=Some(id);self.tree_filter.clear();self.vp.fit_next=true;},Scope::Floor(f)=>{self.tree_filter=f;self.selected_id=None;self.vp.fit_next=true;},Scope::Project=>{}}
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::compact_ui_tests::{capture,click,full_click};
 fn account(a:&mut EngCraftDesktopApp,path:&std::path::Path,name:&str){
  let db=Connection::open(path).unwrap();init(&db).unwrap();a.sync.db=Some(db);a.sync.login=name.into();a.sync.password="synthetic-task-password".into();a.sync.authenticate(true).unwrap();
 }
 fn refresh(a:&mut EngCraftDesktopApp){a.sync.refresh(&a.doc.project_id).unwrap();}
 fn publish(a:&mut EngCraftDesktopApp,note:&str){a.sync.apply(&a.doc,super::super::Action::Checkout).unwrap();a.sync.note=note.into();a.sync.apply(&a.doc,super::super::Action::Publish).unwrap();}
 fn pull(a:&mut EngCraftDesktopApp){a.sync.tab(Page::Project);refresh(a);click(a,"拉取最新");click(a,"确认拉取");assert_eq!(a.sync.version(&a.doc.project_id),a.sync.head);}
 fn task_tab(a:&mut EngCraftDesktopApp){if a.active_module!=ModuleId::SyncOperation{a.switch_module(ModuleId::SyncOperation);}refresh(a);click(a,"任务与留言");}
 fn content(a:&mut EngCraftDesktopApp,note:&str){a.sync.tasks.draft.as_mut().unwrap().note=note.into();}
 fn commit(a:&mut EngCraftDesktopApp){click(a,"预览协同任务");assert!(a.sync.tasks.preview.is_some(),"{:?}",a.sync.tasks.err);click(a,"确认协同任务记录");assert!(!a.sync.tasks.pending(),"{:?}",a.sync.tasks.err);}
 #[test]
 fn actual_three_accounts_version_bound_tasks_replies_permissions_and_location(){
  let dir=std::env::temp_dir().join(format!("engos-12b2-{}",Uuid::new_v4()));std::fs::create_dir_all(&dir).unwrap();let path=dir.join("tasks.db");
  let mut a=EngCraftDesktopApp::initial();a.switch_module(ModuleId::SyncOperation);a.export_dir=dir.clone();let key=a.doc.project_id.clone();let id=a.doc.entities[0].id;let floor=a.doc.entities[0].storey.clone();
  let mut b=EngCraftDesktopApp::blank();b.replace_document(a.doc.clone());b.switch_module(ModuleId::SyncOperation);b.export_dir=dir.clone();
  let mut c=EngCraftDesktopApp::blank();c.replace_document(a.doc.clone());c.switch_module(ModuleId::SyncOperation);c.export_dir=dir.clone();
  account(&mut a,&path,"Creator A");account(&mut b,&path,"Owner B");account(&mut c,&path,"Observer C");
  publish(&mut a,"Synthetic V1 task anchor");refresh(&mut a);task_tab(&mut a);
  click(&mut a,"创建协同任务");assert!(a.collaboration_pending().contains(&"协同任务候选"));assert!(a.sync.logout().is_err());assert_eq!(a.sync.user,"Creator A");
  {let d=a.sync.tasks.draft.as_mut().unwrap();d.title="Resolve synthetic component".into();d.owner="Owner B".into();d.due=(Utc::now().date_naive()+chrono::Days::new(10)).format("%Y-%m-%d").to_string();d.scope=Scope::Component(Uuid::new_v4());d.note="Check component and publish corrected version".into();}
  assert!(a.sync.task_preview(&key).is_err(),"Invalid anchor component cannot be assigned");
  a.sync.tasks.draft.as_mut().unwrap().scope=Scope::Component(id);
  a.sync.tasks.draft.as_mut().unwrap().actor="Observer C".into();assert!(a.sync.task_preview(&key).is_err(),"Cannot impersonate account");
  a.sync.tasks.draft.as_mut().unwrap().actor="Creator A".into();
  click(&mut a,"预览协同任务");assert!(a.sync.tasks.preview.is_some());capture(&mut a,"12B2_zh_assign_preview");
  a.sync.tasks.draft.as_mut().unwrap().note.push_str(" revised");assert!(a.sync.task_commit(&key).is_err());assert!(history(a.sync.db.as_ref().unwrap(),&key).unwrap().is_empty());commit(&mut a);
  let task=a.sync.tasks.selected.unwrap();let original_entities=a.doc.entities.clone();let h=history(a.sync.db.as_ref().unwrap(),&key).unwrap();assert_eq!(h[&task][0].body.actor,"Creator A");assert_eq!(h[&task][0].body.header.owner,"Owner B");assert_eq!(h[&task][0].body.header.anchor_version,1);
  click(&mut a,"添加任务留言");content(&mut a,"Please confirm the corrected model version.");commit(&mut a);assert_eq!(a.doc.entities,original_entities);
  pull(&mut b);task_tab(&mut b);click(&mut b,"Resolve synthetic component · 待处理");assert_eq!(b.sync.tasks.selected,Some(task));
  click(&mut b,"回复任务留言");b.sync.tasks.draft.as_mut().unwrap().reply_to=Some(2);content(&mut b,"Reviewed source task; will publish V2.");commit(&mut b);
  assert!(b.sync.task_begin(&key,Action::Close).is_err());
  task_tab(&mut c);click(&mut c,"Resolve synthetic component · 待处理");assert!(c.sync.task_begin(&key,Action::Submit).is_err());assert!(c.sync.task_begin(&key,Action::Close).is_err());capture(&mut c,"12B2_zh_observer_permissions");
  // Submit owner must have inspected/published the current version.
  b.doc.entities[0].dims.length=FixedLength::from_mm(2000);b.recompute_all();publish(&mut b,"Synthetic corrected V2");refresh(&mut b);click(&mut b,"提交任务完成");content(&mut b,"Corrected component in V2.");
  click(&mut b,"预览协同任务");assert!(b.sync.tasks.preview.is_some());assert_eq!(b.sync.tasks.preview.as_ref().unwrap().event.body.evidence_version,Some(2));
  // Concurrent comment invalidates exact previous sequence (no overwriting).
  click(&mut c,"添加任务留言");content(&mut c,"Concurrent observer question.");commit(&mut c);
  assert!(b.sync.task_commit(&key).unwrap_err().to_string().contains("过期"));assert!(b.sync.tasks.pending());assert_eq!(history(b.sync.db.as_ref().unwrap(),&key).unwrap()[&task].len(),4);
  commit(&mut b);assert_eq!(history(b.sync.db.as_ref().unwrap(),&key).unwrap()[&task].last().unwrap().body.state,State::Submitted);
  capture(&mut b,"12B2_zh_owner_submitted");
  refresh(&mut a);click(&mut a,"确认关闭任务");content(&mut a,"Need current version before closing.");
  assert!(a.sync.task_preview(&key).unwrap_err().to_string().contains("版本不同"));click(&mut a,"预览协同任务");capture(&mut a,"12B2_zh_close_refused");click(&mut a,"取消协同任务候选");
  pull(&mut a);task_tab(&mut a);click(&mut a,"确认关闭任务");content(&mut a,"Reviewed actual V2 and accepted task completion, not professional sign-off.");click(&mut a,"预览协同任务");assert!(a.sync.tasks.preview.is_some());capture(&mut a,"12B2_zh_close_preview");
  a.ui_lang=UiLang::EnUs;capture(&mut a,"12B2_en_close_preview");click(&mut a,"Confirm task record");assert!(!a.sync.tasks.pending());
  let all=history(a.sync.db.as_ref().unwrap(),&key).unwrap();let list=&all[&task];assert_eq!(list.len(),6);let last=&list.last().unwrap().body;assert_eq!(last.actor,"Creator A");assert_eq!(last.state,State::Closed);assert_eq!(last.evidence_version,Some(2));assert_eq!(list[2].body.reply_to,Some(2));assert_eq!(list[2].body.actor,"Owner B");
  capture(&mut a,"12B2_en_closed");a.ui_lang=UiLang::ZhCn;capture(&mut a,"12B2_zh_closed");
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"任务历史及留言");crate::compact_ui_tests::capture_context(&mut a,&ctx,"12B2_zh_comment_reply_history");
  // Export complete verified task history and locate original stable ID on current local model.
  click(&mut a,"导出协同任务 JSON");let export=std::fs::read_dir(&dir).unwrap().filter_map(|e|e.ok()).find(|e|e.file_name().to_string_lossy().starts_with("collaboration-tasks-")).unwrap().path();let report:serde_json::Value=serde_json::from_slice(&std::fs::read(export).unwrap()).unwrap();assert_eq!(report["sha256"].as_str(),Some(sha(&report["body"]).as_str()));
  click(&mut a,"定位当前本地构件/楼层");assert_eq!(a.active_module,ModuleId::Features);assert_eq!(a.selected_id,Some(id));capture(&mut a,"12B2_zh_component_location");
  // A second task can target a real floor; an invalid floor is rejected.
  task_tab(&mut a);click(&mut a,"创建协同任务");{let d=a.sync.tasks.draft.as_mut().unwrap();d.title="Synthetic floor coordination".into();d.owner="Owner B".into();d.due=(Utc::now().date_naive()+chrono::Days::new(10)).format("%Y-%m-%d").to_string();d.scope=Scope::Floor("not-a-real-floor".into());d.note="Review floor scope".into();}
  assert!(a.sync.task_preview(&key).is_err());a.sync.tasks.draft.as_mut().unwrap().scope=Scope::Floor(floor.clone());commit(&mut a);click(&mut a,"定位当前本地构件/楼层");assert_eq!(a.tree_filter,floor);assert_eq!(a.active_module,ModuleId::Features);
  // Logout and authenticating the same account reads persistent task records.
  a.sync.logout().unwrap();assert!(a.sync.user.is_empty());
  let db=Connection::open(&path).unwrap();init(&db).unwrap();a.sync.db=Some(db);a.sync.login="Creator A".into();a.sync.password="synthetic-task-password".into();a.sync.authenticate(false).unwrap();
  assert_eq!(history(a.sync.db.as_ref().unwrap(),&key).unwrap().len(),2);
  // Malicious direct row alteration cannot appear as verified application history.
  a.sync.db.as_ref().unwrap().execute("UPDATE collaboration_task_events SET body='{}' WHERE project=? AND task=? AND seq=2",params![key,task.to_string()]).unwrap();assert!(history(a.sync.db.as_ref().unwrap(),&key).is_err());
  drop(a);drop(b);drop(c);std::fs::remove_dir_all(dir).unwrap();
 }
 #[test]
 fn r17l_task_membership_rechecked_on_create_and_commit(){
  let path=std::env::temp_dir().join(format!("engos-12c-task-{}.db",Uuid::new_v4()));
  let mut a=EngCraftDesktopApp::initial();let mut b=EngCraftDesktopApp::blank();b.replace_document(a.doc.clone());let mut c=EngCraftDesktopApp::blank();c.replace_document(a.doc.clone());
  account(&mut a,&path,"Admin");account(&mut b,&path,"Reviewer");account(&mut c,&path,"Outsider");let key=a.doc.project_id.clone();
  // Isolated fixture for cross-module guard: main access test exercises actual grant.
  let db=a.sync.db.as_ref().unwrap();
  db.execute("INSERT INTO collaboration_access VALUES (?, 'Admin', 1)",[&key]).unwrap();
  db.execute("INSERT INTO collaboration_members VALUES (?, 'Reviewer', 'reviewer')",[&key]).unwrap();
  publish(&mut a,"Synthetic shared V1");task_tab(&mut a);
  click(&mut a,"创建协同任务");{let d=a.sync.tasks.draft.as_mut().unwrap();d.title="Review V1".into();d.owner="Outsider".into();d.due=(Utc::now().date_naive()+chrono::Days::new(10)).format("%Y-%m-%d").to_string();d.note="Review evidence".into();}
  assert!(a.sync.task_preview(&key).is_err());a.sync.tasks.draft.as_mut().unwrap().owner="Reviewer".into();commit(&mut a);let task=a.sync.tasks.selected.unwrap();
  assert!(c.sync.task_begin(&key,Action::Create).is_err());assert!(c.sync.task_export(&key,&std::env::temp_dir()).is_err());
  task_tab(&mut b);click(&mut b,"Review V1 · 待处理");click(&mut b,"添加任务留言");content(&mut b,"Review comment");click(&mut b,"预览协同任务");assert!(b.sync.tasks.preview.is_some());
  a.sync.db.as_ref().unwrap().execute("DELETE FROM collaboration_members WHERE project=? AND account='Reviewer'",[&key]).unwrap();
  assert!(b.sync.task_commit(&key).is_err());assert_eq!(history(a.sync.db.as_ref().unwrap(),&key).unwrap()[&task].len(),1);assert!(b.sync.task_export(&key,&std::env::temp_dir()).is_err());click(&mut b,"取消协同任务候选");assert!(!b.sync.tasks.pending());
  drop(a);drop(b);drop(c);std::fs::remove_file(path).unwrap();
 }

}
