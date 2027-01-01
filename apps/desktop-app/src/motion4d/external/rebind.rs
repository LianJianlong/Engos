//! Scope-bound review of a stale confirmed external scenario. No name matching,
//! no automatic installation/path transfer to newly created occurrences.
use super::*;
use eng_bim::{ImportedMotionDocument,MotionSceneMember,MotionRebindDecision,MotionRebindReview};
#[derive(Debug,Clone,Copy,PartialEq,Eq,serde::Serialize)]
enum Status{Unchanged,Changed,Missing,LegacyUnknown}
#[derive(Debug,Clone,Copy,PartialEq,Eq,serde::Serialize)]
enum Decision{KeepSame,Remove}
#[derive(Debug,Clone,serde::Serialize)]
pub(super) struct RebindDraft{
    revision:u32,book_sha:String,source_sha:String,
    current_members:Vec<MotionSceneMember>,decisions:BTreeMap<Uuid,Decision>,
}
pub(super) fn members(es:&[EngineeringEntity])->Vec<MotionSceneMember>{
    let mut v=es.iter().map(|e|MotionSceneMember{id:e.id,geometry_sha256:eng_bundle::model_geometry_sha256(e),quarter_turns:e.property_overrides.get("assembly.scene_quarter_turns").cloned()}).collect::<Vec<_>>();
    v.sort_by_key(|e|e.id);v
}
fn member_digest(v:&[MotionSceneMember])->String{
    let list=v.iter().map(|e|(e.id,e.geometry_sha256.clone(),true)).collect::<Vec<_>>();
    let turns=v.iter().filter_map(|e|e.quarter_turns.as_ref().map(|t|(e.id,t))).collect::<Vec<_>>();
    if turns.is_empty(){sha(&list)}else{sha(&(&list,&turns))}
}
pub(super) fn book_integrity(b:&ImportedMotionDocument)->bool{
    let Some(r)=&b.current else{return false};
    if b.revision as usize!=b.history.len()+1{return false}
    let mut prior:Option<&MotionScenarioRecord>=None;
    for r in b.history.iter().chain(std::iter::once(r)){
        let s=&r.scenario;let v=&s.scene_members;
        if r.sha256!=sha(s)||(!v.is_empty()&&(v.windows(2).any(|p|p[0].id>=p[1].id)||member_digest(v)!=s.scene_sha256)){return false}
        if let Some(review)=&s.plan_revision_review{
            if s.rebind_review.is_some()||prior.is_none_or(|p|review.prior_scenario_sha256!=p.sha256||!plan_revision::integrity(&p.scenario,s,review)){return false}
        }
        if let Some(review)=&s.rebind_review{
            if prior.is_none_or(|p|review.prior_scenario_sha256!=p.sha256||!review_integrity(&p.scenario,s,review)){return false}
        }
        prior=Some(r);
    }
    true
}
fn classify(s:&MotionScenario,a:&ImportedMotionAction,now:&[MotionSceneMember])->Status{
    let Some(n)=now.iter().find(|e|e.id==a.target_id)else{return Status::Missing};
    if n.geometry_sha256!=a.target_geometry_sha256{return Status::Changed}
    if let Some(old)=s.scene_members.iter().find(|e|e.id==a.target_id){
        if old==n{Status::Unchanged}else{Status::Changed}
    }else if s.space==MotionSpace::Assembly{
        // Old ECPs contain aggregate scene hash but no per-member orientation.
        // A symmetric box can rotate without changing its geometry hash.
        Status::LegacyUnknown
    }else{Status::Unchanged}
}
/// Rebind history is not just a label: reconcile every decision with its exact
/// predecessor and successor; do not allow unrecorded new actions or remapping.
fn review_integrity(old:&MotionScenario,new:&MotionScenario,review:&MotionRebindReview)->bool{
    if old.import!=new.import||old.space!=new.space||review.prior_membership_known!=(!old.scene_members.is_empty())||review.decisions.len()!=old.actions.len(){return false}
    let mut expected=vec![];
    for (a,d) in old.actions.iter().zip(&review.decisions){
        let before=old.scene_members.iter().find(|e|e.id==a.target_id);
        let after=new.scene_members.iter().find(|e|e.id==a.target_id);
        if d.action_id!=a.id||d.target_id!=a.target_id||d.before_geometry_sha256!=a.target_geometry_sha256||d.after_geometry_sha256!=after.map(|e|e.geometry_sha256.clone())||d.before_quarter_turns!=before.and_then(|e|e.quarter_turns.clone())||d.after_quarter_turns!=after.and_then(|e|e.quarter_turns.clone()){return false}
        match (classify(old,a,&new.scene_members),d.disposition.as_str()){
            (Status::Unchanged,"retained_unchanged")=>expected.push(a.clone()),
            (Status::Missing,"removed_unavailable")=>{},
            (Status::Changed|Status::LegacyUnknown,"removed_after_review")=>{},
            (Status::Changed|Status::LegacyUnknown,"reviewed_same_uuid_world_path")=>{
                let Some(n)=after else{return false};let mut a=a.clone();a.target_geometry_sha256=n.geometry_sha256.clone();expected.push(a);
            },
            _=>return false,
        }
    }
    expected==new.actions
}
impl EngCraftDesktopApp{
    pub(super) fn begin_scene_rebind(&mut self)->Result<(),String>{
        if self.cad_active()||!self.collaboration_pending().is_empty(){return Err("先确认或取消当前工程候选".into())}
        let b=&self.doc.imported_motion;
        if !book_integrity(b){return Err("4D档案完整性异常，禁止重绑".into())}
        let r=b.current.as_ref().unwrap();let es=self.motion_source(r.scenario.space)?;
        if es.len()>512||es.iter().any(|e|!eng_constraints::valid_spatial_source(e))||es.iter().map(|e|e.id).collect::<BTreeSet<_>>().len()!=es.len(){return Err("模型ID重复、几何陈旧或源不合法".into())}
        if verify(&r.scenario,&es).is_ok(){return Err("当前场景未过期，无需重绑".into())}
        if r.scenario.scene_sha256==scene_sha(&es){return Err("4D档案完整性异常，禁止重绑".into())}
        self.motion4d_state.external.rebind=Some(RebindDraft{revision:self.doc.revision,book_sha:sha(b),source_sha:scene_sha(&es),current_members:members(&es),decisions:BTreeMap::new()});
        self.motion4d_state.external.preview=None;self.playing_4d=false;self.mark_motion_evidence_review();Ok(())
    }
    pub(super) fn rebind_current(&self,d:&RebindDraft)->bool{
        if self.cad_active()||self.activity_has_pending()||self.collaboration_pending().iter().any(|r|*r!="施工场景或活动候选"){return false}
        let b=&self.doc.imported_motion;
        d.revision==self.doc.revision&&d.book_sha==sha(b)&&book_integrity(b)&&b.current.as_ref().is_some_and(|r|self.motion_source(r.scenario.space).is_ok_and(|es|scene_sha(&es)==d.source_sha&&members(&es)==d.current_members))
    }
    fn rebind_candidate(&self,d:&RebindDraft)->Result<MotionScenario,String>{
        if !self.rebind_current(d){return Err("重绑审阅来源已变；取消后重新审阅".into())}
        let old=self.doc.imported_motion.current.as_ref().unwrap();
        let es=self.motion_source(old.scenario.space)?;
        let mut next=old.scenario.clone();next.scene_sha256=d.source_sha.clone();next.scene_members=d.current_members.clone();
        let mut actions=vec![];let mut review=vec![];
        for a in &old.scenario.actions{
            let state=classify(&old.scenario,a,&d.current_members);
            let before=old.scenario.scene_members.iter().find(|e|e.id==a.target_id);
            let after=d.current_members.iter().find(|e|e.id==a.target_id);
            let selection=d.decisions.get(&a.id);
            let disposition=match (state,selection){
                (Status::Unchanged,None)=>{actions.push(a.clone());"retained_unchanged"},
                (Status::Missing,Some(Decision::Remove))=> "removed_unavailable",
                (Status::Changed|Status::LegacyUnknown,Some(Decision::Remove))=> "removed_after_review",
                (Status::Changed|Status::LegacyUnknown,Some(Decision::KeepSame))=>{
                    let mut a=a.clone();a.target_geometry_sha256=after.ok_or("目标过期")?.geometry_sha256.clone();actions.push(a);"reviewed_same_uuid_world_path"
                },
                _=>return Err("逐项审阅变化/不可用动作，未处理不能预览".into()),
            };
            review.push(MotionRebindDecision{action_id:a.id,target_id:a.target_id,disposition:disposition.into(),before_geometry_sha256:a.target_geometry_sha256.clone(),after_geometry_sha256:after.map(|e|e.geometry_sha256.clone()),before_quarter_turns:before.and_then(|e|e.quarter_turns.clone()),after_quarter_turns:after.and_then(|e|e.quarter_turns.clone())});
        }
        next.actions=actions;next.plan_revision_review=None;next.rebind_review=Some(MotionRebindReview{prior_scenario_sha256:old.sha256.clone(),prior_membership_known:!old.scenario.scene_members.is_empty(),decisions:review});
        verify(&next,&es)?;Ok(next)
    }
    fn preview_scene_rebind(&mut self)->Result<(),String>{
        let d=self.motion4d_state.external.rebind.as_ref().ok_or("先审阅现有场景重绑")?;
        let next=self.rebind_candidate(d)?;
        self.make_motion_preview(next)
    }
    pub(super) fn rebind_panel(&mut self,ui:&mut Ui){
        let Some(mut d)=self.motion4d_state.external.rebind.clone()else{return};
        let current=self.rebind_current(&d);let old=self.doc.imported_motion.current.as_ref().cloned();
        ui.strong(crate::localize::tr(ui.ctx(),"现有场景重绑 · 逐项审阅"));
        ui.small(crate::localize::tr(ui.ctx(),"原计划日期和世界路径不自动改动；新增对象无任务，作为静态背景。"));
        if !current{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"重绑审阅来源已变；取消后重新审阅"));}
        let mut changed=false;
        if let Some(old)=old{
            let s=&old.scenario;ui.small(format!("R{} · SHA {:.12}",self.doc.imported_motion.revision,old.sha256));
            let (mut kept,mut altered,mut missing)=(0,0,0);
            for a in &s.actions{match classify(s,a,&d.current_members){Status::Unchanged=>kept+=1,Status::Changed|Status::LegacyUnknown=>altered+=1,Status::Missing=>missing+=1}}
            ui.label(crate::localize::tr_message(ui.ctx(),format!("原动作 {} · 不变 {} · 需审阅 {} · 不可用 {}",s.actions.len(),kept,altered,missing)));
            if s.scene_members.is_empty(){ui.small(crate::localize::tr(ui.ctx(),"旧档案无逐对象清单；不得推断历史新增/删除或朝向。"));}
            else{
                let added=d.current_members.iter().filter(|n|!s.scene_members.iter().any(|o|o.id==n.id)).collect::<Vec<_>>();
                let removed=s.scene_members.iter().filter(|o|!d.current_members.iter().any(|n|n.id==o.id)).collect::<Vec<_>>();
                ui.label(crate::localize::tr_message(ui.ctx(),format!("场景对象 {} → {} · 新增 {} · 不再有效 {}",s.scene_members.len(),d.current_members.len(),added.len(),removed.len())));
                if !added.is_empty(){ui.collapsing(crate::localize::tr(ui.ctx(),"新增对象 · 不自动绑定"),|ui|for e in added{ui.small(format!("UUID {}\nSHA {}",e.id,e.geometry_sha256));});}
            }
            for a in &s.actions{
                let state=classify(s,a,&d.current_members);let t=task(s,&a.task_key).ok();
                ui.push_id(a.id,|ui|{
                    ui.separator();ui.label(format!("{} · UUID {:.8}",t.map(|t|t.code.as_str()).unwrap_or("—"),a.target_id)).on_hover_text(a.target_id.to_string());
                    let label=match state{Status::Unchanged=>"保留不变动作",Status::Changed=>"目标几何/朝向变化",Status::Missing=>"目标已删除/不可用",Status::LegacyUnknown=>"旧目标朝向无逐项依据"};
                    ui.colored_label(if state==Status::Unchanged{SW_OK}else{SW_ERR},crate::localize::tr(ui.ctx(),label));
                    if let Some(t)=t{ui.small(format!("UID {}\n{} → {}",t.key,clock_label(t.start_second),clock_label(t.finish_second)));}
                    ui.collapsing(crate::localize::tr(ui.ctx(),"动作UUID / SHA / 世界路径"),|ui|{
                        ui.small(format!("Action {}\nTarget {}\nSHA {}",a.id,a.target_id,a.target_geometry_sha256));
                        ui.label(crate::localize::tr(ui.ctx(),action_label(&a.kind)));
                        if let Some(n)=d.current_members.iter().find(|e|e.id==a.target_id){ui.small(format!("SHA → {}\nZ quarter turns: {}",n.geometry_sha256,n.quarter_turns.as_deref().unwrap_or("0")));}
                        if let ImportedMotionKind::TranslatePath{waypoints}=&a.kind{for w in waypoints{ui.small(format!("{}% · {}",Decimal::from(w.progress_ppm)/dec!(10000),point_text(w.origin)));}}
                    });
                    if state!=Status::Unchanged{
                        if state==Status::Missing{ui.small(crate::localize::tr(ui.ctx(),"移除后可手动创建新动作，不自动替换目标。"));}
                        if state!=Status::Missing&&crate::icons::action_button(ui,crate::icons::SwIcon::Chain,"复核同UUID及原世界路径",current,false).clicked(){d.decisions.insert(a.id,Decision::KeepSame);changed=true;}
                        if crate::icons::action_button(ui,crate::icons::SwIcon::Trash,"移除该动作",current,false).clicked(){d.decisions.insert(a.id,Decision::Remove);changed=true;}
                        ui.small(crate::localize::tr(ui.ctx(),match d.decisions.get(&a.id){Some(Decision::KeepSame)=>"已选择复核同UUID",Some(Decision::Remove)=>"已选择移除",None=>"待选择"}));
                    }
                });
            }
        }
        if changed{self.motion4d_state.external.rebind=Some(d.clone());self.motion4d_state.external.preview=None;}
        let ready=self.rebind_candidate(&d).is_ok();
        if crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"预览重绑候选",ready,false).clicked(){let r=self.preview_scene_rebind();self.external_error(r);}
        let valid=self.imported_preview_valid();
        if valid{ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"重绑候选 · 未确认；旧碰撞证据不可复用"));}
        if crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"确认重绑新场景",valid,false).clicked(){let r=self.commit_motion();self.external_error(r);}
        if crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消重绑审阅",true,false).clicked(){self.motion4d_state.external.rebind=None;self.motion4d_state.external.preview=None;self.motion4d_state.external.error=None;self.playing_4d=false;}
    }
}
