//! Independent working analytical cases. The evidence is still the existing
//! bounded analytical solver output, never a new FEM implementation.
use super::*;
use serde::{Deserialize,Serialize};
use std::collections::HashSet;

pub(super) const MAX_WORKING:usize=8;
pub(super) const MAX_RUNS:usize=64;
#[derive(Debug,Clone,PartialEq,Serialize,Deserialize)]
pub(super) struct Inputs {
    domain:SimulationDomain,fixture:FixtureKind,mesh:MeshDensity,gravity_enabled:bool,
    load_input:String,secondary_input:String,structural_load_kind:StructuralLoadKind,point_input:String,screen_factor_input:String,
    plate_axis:Option<PlateAxis>,plate_basis:String,plate_first:String,plate_second:String,plate_limit:String,corrosion_faces:u8,
}
impl Inputs{
    fn defaults(domain:SimulationDomain)->Self{let mut s=SimState::default();s.set_domain(domain);s.inputs()}
    fn state(&self)->SimState{let mut s=SimState::default();s.set_inputs(self);s}
    fn valid_size(&self)->bool{[&self.load_input,&self.secondary_input,&self.point_input,&self.screen_factor_input,&self.plate_first,&self.plate_second,&self.plate_limit,&self.plate_basis].into_iter().all(|s|s.len()<=1_048_576)}
}
impl SimState {
    pub(super) fn inputs(&self)->Inputs{Inputs{domain:self.domain,fixture:self.fixture,mesh:self.mesh,gravity_enabled:self.gravity_enabled,load_input:self.load_input.clone(),secondary_input:self.secondary_input.clone(),structural_load_kind:self.structural_load_kind,point_input:self.point_input.clone(),screen_factor_input:self.screen_factor_input.clone(),plate_axis:self.plate_axis,plate_basis:self.plate_basis.clone(),plate_first:self.plate_first.clone(),plate_second:self.plate_second.clone(),plate_limit:self.plate_limit.clone(),corrosion_faces:self.corrosion_faces}}
    pub(super) fn set_inputs(&mut self,i:&Inputs){self.domain=i.domain;self.fixture=i.fixture;self.mesh=i.mesh;self.gravity_enabled=i.gravity_enabled;self.load_input=i.load_input.clone();self.secondary_input=i.secondary_input.clone();self.structural_load_kind=i.structural_load_kind;self.point_input=i.point_input.clone();self.screen_factor_input=i.screen_factor_input.clone();self.plate_axis=i.plate_axis;self.plate_basis=i.plate_basis.clone();self.plate_first=i.plate_first.clone();self.plate_second=i.plate_second.clone();self.plate_limit=i.plate_limit.clone();self.corrosion_faces=i.corrosion_faces;}
}
#[derive(Debug,Clone,PartialEq,Serialize,Deserialize)]
pub(super) struct Entry {
    pub(super) id:Uuid,pub(super) name:String,pub(super) target:Option<Uuid>,pub(super) input:Inputs,
    pub(super) last_run:Option<Uuid>,#[serde(default)] pub(super) last_error:Option<String>,
}
#[derive(Debug,Clone,PartialEq,Serialize,Deserialize)]
pub(super) struct Book {pub(super) active:Uuid,pub(super) entries:Vec<Entry>}
impl Book {
    pub(super) fn active(&self)->Option<&Entry>{self.entries.iter().find(|e|e.id==self.active)}
    pub(super) fn active_mut(&mut self)->Option<&mut Entry>{self.entries.iter_mut().find(|e|e.id==self.active)}
    fn valid(&self)->bool{
        let mut ids=HashSet::new();let mut runs=HashSet::new();
        !self.entries.is_empty()&&self.entries.len()<=MAX_WORKING&&self.active().is_some()&&self.entries.iter().all(|e|!e.id.is_nil()&&ids.insert(e.id)&&!e.name.trim().is_empty()&&e.name.chars().count()<=80&&e.target.is_none_or(|id|!id.is_nil())&&e.last_run.is_none_or(|id|!id.is_nil()&&runs.insert(id))&&e.input.valid_size()&&e.last_error.as_ref().is_none_or(|s|s.len()<=1_048_576))
    }
}
impl SimState {
    pub(super) fn restore_book(&mut self,raw:&serde_json::Value){
        self.book=None;self.book_error=None;self.session_runs.clear();
        if raw.is_null(){return;}
        match serde_json::from_value::<Book>(raw.clone()){
            Ok(book) if book.valid()&&book.entries.iter().all(|e|e.last_run.is_none_or(|id|{
                let mut records=self.history.iter().filter(|c|c.id==id);
                records.next().is_some_and(|c|c.verified()&&c.slot_id.is_none_or(|slot|slot==e.id))&&records.next().is_none()
            }))=>{let e=book.active().unwrap().clone();self.set_inputs(&e.input);self.error=e.last_error.clone();self.book_name=e.name.clone();self.book=Some(book);}
            _=>self.book_error=Some("算例册记录无效；原始ECP数据保留，禁止覆盖或作为当前证据".into()),
        }
    }
}
impl EngCraftDesktopApp{
    pub(crate) fn analysis_book_target(&self)->Option<Option<Uuid>>{self.sim_state.book.as_ref().map(|b|b.active().and_then(|e|e.target))}
    pub(super) fn analysis_target(&self)->Option<Uuid>{self.analysis_book_target().unwrap_or(self.selected_id)}
    pub(super) fn active_slot(&self)->Option<Uuid>{self.sim_state.book.as_ref().map(|b|b.active)}
    fn effective_entry(&self,e:&Entry)->Entry{let mut c=e.clone();if self.active_slot()==Some(e.id){c.input=self.sim_state.inputs();c.last_error=self.sim_state.error.clone();}c}
    // Snapshot observes current text inputs even between egui frames, while
    // never serializing a session-only verified-run set.
    pub(crate) fn simulation_book_snapshot(&self)->serde_json::Value{
        if self.sim_state.book_error.is_some(){return self.doc.simulation_casebook.clone();}
        let Some(mut b)=self.sim_state.book.clone()else{return self.doc.simulation_casebook.clone();};
        if let Some(e)=b.active_mut(){e.input=self.sim_state.inputs();e.last_error=self.sim_state.error.clone();}
        serde_json::to_value(b).expect("serializable working cases")
    }
    pub(crate) fn canonical_analysis_book(&self)->Option<serde_json::Value>{
        if self.sim_state.book_error.is_some()||self.sim_state.book.is_none(){return None;}
        let mut v=self.simulation_book_snapshot();v.as_object_mut()?.remove("active");Some(v)
    }
    pub(super) fn sync_working_book(&mut self){
        let inputs=self.sim_state.inputs();let error=self.sim_state.error.clone();
        if let Some(book)=self.sim_state.book.as_mut(){if let Some(e)=book.active_mut(){if e.input!=inputs{if let Some(id)=e.last_run{self.sim_state.session_runs.remove(&id);}e.input=inputs;}e.last_error=error;}}
        // On any observed source/input mismatch, permanently retire this
        // session's eligibility; returning to old values is not a new run.
        let invalid:Vec<_>=self.sim_state.book.as_ref().into_iter().flat_map(|b|b.entries.iter()).filter_map(|e|e.last_run.filter(|id|self.sim_state.session_runs.contains(id)&&self.verified_book_case(e).is_err())).collect();
        for id in invalid{self.sim_state.session_runs.remove(&id);}
        if self.sim_state.book.is_some(){let raw=self.simulation_book_snapshot();if self.doc.simulation_casebook!=raw{self.doc.simulation_casebook=raw;self.doc.updated_at=Utc::now();}}
    }
    pub(super) fn retire_active_run(&mut self){if let Some(id)=self.sim_state.book.as_ref().and_then(|b|b.active()).and_then(|e|e.last_run){self.sim_state.session_runs.remove(&id);}}
    pub(super) fn record_book_run(&mut self,id:Uuid){let inputs=self.sim_state.inputs();if let Some(e)=self.sim_state.book.as_mut().and_then(|b|b.active_mut()){e.input=inputs;e.last_run=Some(id);e.last_error=None;self.sim_state.session_runs.insert(id);}}
    pub(super) fn verified_book_case(&self,entry:&Entry)->Result<&Case,&'static str>{
        let e=self.effective_entry(entry);let id=e.last_run.ok_or("算例尚未运行")?;
        if !self.sim_state.session_runs.contains(&id){return Err("历史结果保留；当前会话须重新运行");}
        let case=self.sim_state.history.iter().find(|c|c.id==id).ok_or("算例冻结记录缺失")?;
        if case.slot_id!=Some(e.id)||case.slot_run.is_none_or(|v|v==0)||!case.verified(){return Err("算例冻结记录完整性异常");}
        let mut records=self.doc.simulation_cases.iter().filter(|v|v.get("id").and_then(|x|x.as_str())==Some(id.to_string().as_str()));
        if records.next()!=serde_json::to_value(case).ok().as_ref()||records.next().is_some(){return Err("算例冻结记录完整性异常");}
        if case.revision!=self.doc.revision||e.target!=Some(case.request.entity_id)||case.fixture!=e.input.fixture||case.mesh!=e.input.mesh||case.gravity!=e.input.gravity_enabled{return Err("当前算例来源/边界已变；须重新运行");}
        let req=e.input.state().parse_request(case.request.entity_id).map_err(|_|"当前算例输入无效；须重新运行")?;
        if req!=case.request{return Err("当前算例输入已变；须重新运行");}
        let mut entities=self.doc.entities.iter().filter(|v|v.id==case.request.entity_id);let ent=entities.next().ok_or("当前算例目标不存在")?;if entities.next().is_some(){return Err("当前算例目标身份重复");}
        let mat=ent.property_id.as_ref().and_then(|i|self.doc.property_library.get(i)).ok_or("当前算例材料未绑定")?;
        if case.source_digest.as_ref()!=Some(&Self::sim_input_digest(ent,mat,&req,e.input.fixture,e.input.mesh,e.input.gravity_enabled)){return Err("当前算例模型/材料已变；须重新运行");}
        if self.cad_active(){return Err("存在未确认模型/草图；当前算例不可完成");}
        if self.doc.model_features.iter().any(|f|f.applied&&f.review_reason.is_some()){return Err("当前算例模型/材料已变；须重新运行");}
        Ok(case)
    }
    fn create_entry(&self,domain:SimulationDomain,target:Option<Uuid>)->Entry{
        let n=self.sim_state.book.as_ref().map_or(1,|b|b.entries.len()+1);
        Entry{id:Uuid::new_v4(),name:format!("Case {n:02}"),target,input:Inputs::defaults(domain),last_run:None,last_error:None}
    }
    pub(super) fn create_working_case(&mut self,domain:SimulationDomain)->bool{
        if self.sim_state.book_error.is_some(){self.notify("算例册记录无效；原始ECP数据保留，禁止覆盖或作为当前证据",true);return false;}
        if self.cad_active(){self.notify("请先确认或取消当前模型/草图操作",true);return false;}
        let target=self.selected_id.filter(|id|!id.is_nil()&&self.doc.entities.iter().any(|e|e.id==*id));self.sync_working_book();
        if self.sim_state.book.as_ref().is_some_and(|b|b.entries.len()>=MAX_WORKING){self.notify("算例册最多8项；未覆盖任何算例",true);return false;}
        if self.sim_state.book.is_none(){
            // Legacy single workspace can be adopted only as a historical
            // draft; never manufacture a slot ID for its immutable old run.
            let input=self.sim_state.inputs();let configured=input!=Inputs::defaults(SimulationDomain::PhysicalStructural)||self.sim_result.is_some();
            let mut entries=Vec::new();
            if configured{let prior_target=self.sim_result.as_ref().map(|r|r.entity_id).or(target);let last=self.sim_state.history.first().filter(|c|c.verified()&&Some(c.request.entity_id)==prior_target&&input.state().parse_request(c.request.entity_id).ok().as_ref()==Some(&c.request)).map(|c|c.id);entries.push(Entry{id:Uuid::new_v4(),name:"Case 01".into(),target:prior_target,input,last_run:last,last_error:self.sim_state.error.clone()});}
            self.sim_state.book=Some(Book{active:Uuid::nil(),entries});
        }
        let entry=self.create_entry(domain,target);let id=entry.id;
        let book=self.sim_state.book.as_mut().unwrap();book.entries.push(entry);book.active=id;self.load_working_case(id);self.mark_analysis_review();self.sidebar.pages[4]=4;self.sync_working_book();true
    }
    fn load_working_case(&mut self,id:Uuid){
        let Some(e)=self.sim_state.book.as_ref().and_then(|b|b.entries.iter().find(|e|e.id==id)).cloned()else{return;};
        self.sim_state.book.as_mut().unwrap().active=id;self.sim_state.set_inputs(&e.input);self.sim_state.book_name=e.name.clone();self.sim_state.error=e.last_error.clone();self.selected_id=e.target.filter(|id|self.doc.entities.iter().any(|v|v.id==*id));self.sim_result=None;
        if let Ok(c)=self.verified_book_case(&e){self.sim_result=Some(c.result.clone());}
        self.sim_state.probe_idx=self.sim_result.as_ref().map_or(5,|r|r.contour_samples.len()/2);self.vp.show_fea_mesh=false;
        self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;
    }
    fn select_working_case(&mut self,id:Uuid){self.sync_working_book();if self.active_slot()!=Some(id){self.load_working_case(id);self.sync_working_book();}}
    fn bind_case_target(&mut self){
        let Some(id)=self.selected_id.filter(|id|!id.is_nil()&&self.doc.entities.iter().filter(|e|e.id==*id).count()==1)else{self.notify("请选择有效且唯一的构件",true);return;};
        self.sync_working_book();if self.analysis_book_target()!=Some(Some(id)){self.retire_active_run();if let Some(e)=self.sim_state.book.as_mut().and_then(|b|b.active_mut()){e.target=Some(id);}self.sim_result=None;self.sim_state.error=None;self.mark_analysis_review();self.sync_working_book();}
    }
    pub(super) fn book_evidence(&self)->Option<(&'static str,serde_json::Value)>{
        let scope="All explicitly created working analytical cases; not certification or FEM; old historical runs are not current";
        if let Some(e)=&self.sim_state.book_error{return Some(("REVIEW",serde_json::json!({"state":"BOOK_INVALID","reason":e,"scope":scope})));}
        let b=self.sim_state.book.as_ref()?;let mut all=true;let mut rows=Vec::new();
        for e in &b.entries{let mut row=serde_json::json!({"slot_id":e.id,"name":e.name,"target_id":e.target,"last_run_id":e.last_run,"domain":self.effective_entry(e).input.domain,"last_error":self.effective_entry(e).last_error});
            match self.verified_book_case(e){Ok(c)=>{row["state"]=serde_json::json!(if c.result.passed{"CURRENT_PASS"}else{"CURRENT_FAIL"});row["passed"]=serde_json::json!(c.result.passed);row["revision"]=serde_json::json!(c.revision);row["run_version"]=serde_json::json!(c.slot_run);row["source_sha256"]=serde_json::json!(c.source_digest);row["result_sha256"]=serde_json::json!(c.result_digest);all&=c.result.passed;},Err(reason)=>{row["state"]=serde_json::json!("NOT_CURRENT");row["reason"]=serde_json::json!(reason);all=false;}}
            rows.push(row);
        }
        Some((if all{"PASS"}else{"REVIEW"},serde_json::json!({"state":if all{"ALL_CURRENT_PASS"}else{"CASE_BOOK_REVIEW"},"cases":rows,"historical_cases":self.doc.simulation_cases.len(),"scope":scope})))
    }
    pub(super) fn casebook_panel(&mut self,ui:&mut Ui){
        if let Some(e)=&self.sim_state.book_error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));return;}
        let Some(b)=self.sim_state.book.clone()else{ui.small(crate::localize::tr(ui.ctx(),"顶部新算例创建独立算例；旧版冻结历史保留。"));return;};
        ui.small(crate::localize::tr(ui.ctx(),"所有工作算例均纳入05/10核查；历史结果不等于当前。"));
        let mut pick=None;
        for e in &b.entries{
            let status=match self.verified_book_case(e){Ok(c) if c.result.passed=>"✓",Ok(_)=>"×",Err(_)=>"!"};
            if ui.selectable_label(b.active==e.id,format!("{status} {} · {}",e.name,&e.id.to_string()[..8])).clicked(){pick=Some(e.id);}
            let target=e.target.and_then(|id|self.doc.entities.iter().find(|v|v.id==id)).map(|v|v.name.as_str()).unwrap_or("—");
            ui.small(format!("{} · {}",crate::localize::tr(ui.ctx(),SimState::domain_label(self.effective_entry(e).input.domain)),target));
            if let Some(c)=e.last_run.and_then(|id|self.sim_state.history.iter().find(|c|c.id==id)).filter(|c|c.verified()){
                ui.small(format!("{} {} {} · v{} · {}",crate::localize::tr(ui.ctx(),if self.verified_book_case(e).is_ok(){"当前结果"}else{"历史结果（非当前）"}),c.result.primary_value,c.result.primary_unit,c.slot_run.map_or("—".into(),|v|v.to_string()),c.result.entity_name));
            }
            if let Some(error)=self.effective_entry(e).last_error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),error));}
        }
        if let Some(id)=pick{self.select_working_case(id);}
        ui.separator();ui.label(crate::localize::tr(ui.ctx(),"当前工作算例名称"));ui.text_edit_singleline(&mut self.sim_state.book_name);
        let valid=!self.sim_state.book_name.trim().is_empty()&&self.sim_state.book_name.chars().count()<=80;
        if crate::icons::action_button(ui,SwIcon::SaveDisk,"保存算例名称",valid,false).clicked(){if let Some(e)=self.sim_state.book.as_mut().and_then(|b|b.active_mut()){e.name=self.sim_state.book_name.trim().into();}self.sync_working_book();}
        if crate::icons::action_button(ui,SwIcon::Chain,"绑定当前选中构件",self.selected_id.is_some(),false).clicked(){self.bind_case_target();}
        let remove=self.sim_state.book.as_ref().is_some_and(|b|b.entries.len()>1&&b.active().is_some_and(|e|e.last_run.is_none()&&e.last_error.is_none()&&e.input==Inputs::defaults(e.input.domain)))&&self.sim_state.error.is_none()&&self.sim_state.inputs()==Inputs::defaults(self.sim_state.domain);
        if crate::icons::action_button(ui,SwIcon::Trash,"移除未运行空白算例",remove,false).clicked(){let b=self.sim_state.book.as_mut().unwrap();b.entries.retain(|e|e.id!=b.active);let next=b.entries[0].id;b.active=next;self.load_working_case(next);self.sync_working_book();self.mark_analysis_review();}
        ui.small(crate::localize::tr(ui.ctx(),"ECP保存各自输入和历史引用；重开需逐项复算。"));
    }
}
