//! 07A persisted activity plan, independent of legacy entity time and occurrence layout.
use super::*;
use eng_bim::{ActivitySchedule,ConstructionActivity,ActivityDuration,ActivityDependency,ActivityDependencyKind,ActivityPlanRow,ActivityPlanData,ActivityPlanRecord,ActivityQuantitySource,ActivityCashPoint,ActivityProgress,ActivityKeyframe,ActivityAudit,ActivitySpatialConflict};
use eng_constraints::{daily_cpm,MAX_PLAN_DAY};
use rust_decimal::Decimal;
use std::str::FromStr;
use rust_decimal::prelude::ToPrimitive as _;
use std::collections::{BTreeMap,BTreeSet};

#[derive(Debug,Clone,serde::Serialize)]
struct Draft{
    id:Uuid,name:String,phase:String,entities:Vec<Uuid>,rate_mode:bool,days:String,unit:String,rate:String,
    not_before:String,fixed:String,deadline:String,resource:String,temporary:bool,pred:Vec<ActivityDependency>,
    new_pred:Option<Uuid>,kind:ActivityDependencyKind,lag:String,
}
impl Default for Draft{
    fn default()->Self{Self{id:Uuid::new_v4(),name:String::new(),phase:String::new(),entities:vec![],rate_mode:false,days:"1".into(),unit:"m3".into(),rate:String::new(),not_before:"1".into(),fixed:String::new(),deadline:String::new(),resource:String::new(),temporary:false,pred:vec![],new_pred:None,kind:ActivityDependencyKind::FS,lag:"0".into()}}
}
impl Draft{
    fn from_task(t:&ConstructionActivity)->Self{
        let(rate_mode,days,unit,rate)=match &t.duration{ActivityDuration::Manual{days}=>(false,days.to_string(),"m3".into(),String::new()),ActivityDuration::QuantityRate{unit,units_per_day}=>(true,"1".into(),unit.clone(),units_per_day.to_string())};
        Self{id:t.id,name:t.name.clone(),phase:t.phase.clone(),entities:t.entity_ids.clone(),rate_mode,days,unit,rate,not_before:t.not_before_day.to_string(),fixed:t.fixed_start_day.map(|v|v.to_string()).unwrap_or_default(),deadline:t.finish_by_day.map(|v|v.to_string()).unwrap_or_default(),resource:t.resource.clone(),temporary:t.temporary,pred:t.predecessors.clone(),new_pred:None,kind:ActivityDependencyKind::FS,lag:"0".into()}
    }
    fn parse(&self)->Result<ConstructionActivity,String>{
        let name=self.name.trim();if name.is_empty()||name.chars().count()>80||self.phase.chars().count()>80||self.resource.chars().count()>80{return Err("活动名称必填，名称/阶段/资源各≤80字".into());}
        let num=|s:&str|s.trim().parse::<i32>().map_err(|_|format!("日编号/工期须整数：{s}"));
        let opt=|s:&str|if s.trim().is_empty(){Ok(None)}else{num(s).map(Some)};
        let duration=if self.rate_mode{let rate=self.rate.trim().parse::<Decimal>().map_err(|_|"生产率须十进制数")?;
            if !matches!(self.unit.as_str(),"m3"|"m2"|"m"|"kg"|"nr")||!(dec!(0.000001)..=dec!(1000000000)).contains(&rate){return Err("生产率须为正 1e-6至10^9（指定单位/日）".into());}
            ActivityDuration::QuantityRate{unit:self.unit.clone(),units_per_day:rate}
        }else{ActivityDuration::Manual{days:num(&self.days)?}};
        Ok(ConstructionActivity{id:self.id,name:name.into(),phase:self.phase.trim().into(),entity_ids:self.entities.clone(),duration,predecessors:self.pred.clone(),not_before_day:num(&self.not_before)?,fixed_start_day:opt(&self.fixed)?,finish_by_day:opt(&self.deadline)?,resource:self.resource.trim().into(),temporary:self.temporary})
    }
}
#[derive(Clone,Debug)]
struct Proposal{revision:u32,book_sha:String,draft_sha:String,record:ActivityPlanRecord}
#[derive(Debug,Clone)]
pub(crate) struct ActivityUi{
    pub mode:bool,draft:Draft,selected:Option<Uuid>,preview:Option<Proposal>,error:Option<String>,
    actual_view:bool,data_day:String,actual_start:String,actual_finish:String,percent:String,note:String,key_note:String,
}
impl Default for ActivityUi{
    fn default()->Self{Self{mode:false,draft:Default::default(),selected:None,preview:None,error:None,actual_view:false,data_day:String::new(),actual_start:String::new(),actual_finish:String::new(),percent:String::new(),note:String::new(),key_note:String::new()}}
}
fn sha<T:serde::Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).expect("serializable plan")).expect("serializable plan"))}
fn book_hash(d:&ActivitySchedule)->String{sha(&(&d.current,&d.baseline,&d.prior_plans,&d.progress,&d.keyframes))}
fn valid_record(p:&ActivityPlanRecord)->bool{p.result_sha256==sha(&p.data)&&p.data.method=="calendar-daily-cpm-v1"}
fn validate_book(d:&ActivitySchedule)->Result<(),String>{
    if d.current.as_ref().is_some_and(|p|!valid_record(p))||d.baseline.as_ref().is_some_and(|p|!valid_record(p))||d.prior_plans.iter().any(|p|!valid_record(p)){return Err("计划/基准结果摘要不一致".into());}
    if d.audit.is_empty(){return if d.is_empty(){Ok(())}else{Err("计划缺少审计记录".into())};}
    let records=d.current.iter().chain(d.prior_plans.iter()).chain(d.baseline.iter()).collect::<Vec<_>>();
    if d.progress.iter().any(|r|!records.iter().any(|p|p.data.id==r.plan_id&&p.data.rows.iter().any(|t|t.task.id==r.task_id)))||d.keyframes.iter().any(|r|!records.iter().any(|p|p.data.id==r.plan_id)){return Err("实际进度或书签的历史计划引用缺失".into());}
    if d.audit.len() as u32!=d.revision||d.audit[0].before_sha256!=book_hash(&ActivitySchedule::default())||d.audit.last().unwrap().after_sha256!=book_hash(d){return Err("计划修订与审计摘要不一致".into());}
    for(i,a)in d.audit.iter().enumerate(){if a.revision!=i as u32+1||i>0&&a.before_sha256!=d.audit[i-1].after_sha256{return Err("计划审计链断裂".into());}}
    Ok(())
}
fn tasks(d:&ActivitySchedule)->Vec<ConstructionActivity>{d.current.as_ref().map(|p|p.data.rows.iter().map(|r|r.task.clone()).collect()).unwrap_or_default()}
fn projected(rows:&[ActivityPlanRow],entities:&[EngineeringEntity])->Vec<EngineeringEntity>{
    let lookup:BTreeMap<_,_>=rows.iter().flat_map(|r|r.task.entity_ids.iter().map(move |id|(*id,r))).collect();
    entities.iter().filter_map(|e|{let r=lookup.get(&e.id)?;let mut e=e.clone();e.time.start_day=r.timing.early_start;e.time.end_day=r.timing.early_finish;e.time.predecessors.clear();e.time.lag_days=0;e.time.phase_label=r.task.phase.clone();e.time.is_temporary=r.task.temporary;Some(e)}).collect()
}
fn direct_curve(rows:&[ActivityPlanRow],finish:i32)->Vec<ActivityCashPoint>{
    let mut cumulative=Decimal::ZERO;let mut result=vec![];
    for (period,start)in (1..=finish).step_by(30).enumerate(){
        let end=(start+29).min(finish);let mut direct=Decimal::ZERO;
        for r in rows{
            let s=r.timing.early_start;let f=r.timing.early_finish;let lo=s.max(start);let hi=f.min(end);
            if lo<=hi{
                let share=|days:i32|(r.direct_cost_known*Decimal::from(days)/Decimal::from(r.timing.duration_days)).round_dp_with_strategy(2,rust_decimal::RoundingStrategy::MidpointAwayFromZero);
                direct+=share(hi-s+1)-share(lo-s);
            }
        }
        cumulative+=direct;result.push(ActivityCashPoint{period:period as u32+1,start_day:start,end_day:end,direct_cost:direct,cumulative});
    }
    result
}
fn prepare_plan(ts:Vec<ConstructionActivity>,entities:&[EngineeringEntity],q:&eng_qto::QtoReport,cost:&eng_costing::CostSummaryReport,input_sha:String,rev:u32,project_rev:u32)->Result<ActivityPlanRecord,String>{
    if ts.is_empty()||ts.len()>1024{return Err("计划须含1–1024项活动".into());}
    let by_id:BTreeMap<_,_>=entities.iter().map(|e|(e.id,e)).collect();if by_id.len()!=entities.len(){return Err("设计构件ID重复".into());}
    let mut linked=BTreeSet::new();let mut metric=vec![];let mut cpm=vec![];
    for t in &ts{
        let mut sources=vec![];let mut geometry=vec![];let mut unpriced=vec![];let mut known=Decimal::ZERO;let mut price_ids=vec![];let mut quantity=Decimal::ZERO;
        let qty_rule=match &t.duration{ActivityDuration::Manual{..}=>None,ActivityDuration::QuantityRate{unit,units_per_day}=>Some((unit,*units_per_day))};
        for id in &t.entity_ids{
            if !linked.insert(*id){return Err(format!("构件 {} 被同一或不同活动重复分配；一个施工实体只能归属一个活动",id));}
            let e=by_id.get(id).ok_or("活动链接的源构件缺失")?;
            if !eng_constraints::valid_spatial_source(e){return Err(format!("{} 的真实来源/边界待复核，不能作为有效施工对象",e.name));}
            geometry.push((*id,eng_bundle::model_geometry_sha256(e)));
            let qlines:Vec<_>=q.lines.iter().filter(|l|l.entity_id==*id).collect();
            let plines:Vec<_>=cost.boq_lines.iter().filter(|l|l.entity_id==*id).collect();
            if qlines.is_empty()||qlines.iter().any(|q|!plines.iter().any(|p|p.line_id==q.line_id))||plines.iter().any(|p|p.line_total<Decimal::ZERO){unpriced.push(*id);}
            for p in plines{if p.line_total>=Decimal::ZERO{known+=p.line_total;price_ids.push(format!("{id}/{}",p.line_id));}}
            if let Some((unit,_))=qty_rule{
                let m:Vec<_>=qlines.iter().filter(|l|!l.is_composite_subitem).collect();
                if m.len()!=1||m[0].unit!=*unit||m[0].model_quantity.unwrap_or(m[0].raw_quantity)<=Decimal::ZERO||m[0].model_quantity.unwrap_or(m[0].raw_quantity)>dec!(1000000000000){return Err(format!("{} 缺少唯一同单位正式QTO主项，或原量无效；不可用损耗/组合子项或估计量代替",e.name));}
                let model_quantity=m[0].model_quantity.unwrap_or(m[0].raw_quantity);
                quantity+=model_quantity;
                sources.push(ActivityQuantitySource{entity_id:*id,line_id:m[0].line_id.clone(),unit:unit.clone(),raw_quantity:model_quantity,formula:format!("Original model measurement quantity {model_quantity} {}; commercial manual override excluded from productivity quantity. {}",m[0].unit,m[0].formula_audit)});
            }
        }
        let days=match &t.duration{ActivityDuration::Manual{days}=>*days,ActivityDuration::QuantityRate{unit,units_per_day}=>{
            if !matches!(unit.as_str(),"kg"|"m3"|"m2"|"m"|"nr")||quantity<=Decimal::ZERO||quantity>dec!(1000000000000)||!(dec!(0.000001)..=dec!(1000000000)).contains(units_per_day){return Err(format!("{} 产量/单位/生产率无效",t.name));}
            (quantity/units_per_day).ceil().to_i32().filter(|d|(1..=MAX_PLAN_DAY).contains(d)).ok_or("计算工期超出项目日历范围")?
        }};
        cpm.push((t.clone(),days));metric.push((qty_rule.map(|x|x.0.clone()),qty_rule.map(|_|quantity),sources,geometry,known,unpriced,price_ids));
    }
    let timing=daily_cpm(&cpm)?;
    let rows=ts.into_iter().zip(timing).zip(metric).map(|((task,timing),(unit,quantity,quantity_sources,geometry_sources,direct_cost_known,unpriced_entities,priced_line_ids))|ActivityPlanRow{task,timing,quantity,quantity_unit:unit,quantity_sources,geometry_sources,direct_cost_known,unpriced_entities,priced_line_ids}).collect::<Vec<_>>();
    let finish=rows.iter().map(|r|r.timing.early_finish).max().unwrap();
    let scene=projected(&rows,entities);let by_id:BTreeMap<_,_>=scene.iter().map(|e|(e.id,e)).collect();
    let conflicts=eng_constraints::detect_clashes(&scene).into_iter().filter(|c|c.severity=="HARD_CLASH").filter_map(|c|{
        let a=by_id.get(&c.entity_a_id)?;let b=by_id.get(&c.entity_b_id)?;let first_day=a.time.start_day.max(b.time.start_day);
        let last_day=if a.time.is_temporary{a.time.end_day}else{finish}.min(if b.time.is_temporary{b.time.end_day}else{finish});
        Some(ActivitySpatialConflict{a:c.entity_a_id,b:c.entity_b_id,a_name:c.entity_a_name,b_name:c.entity_b_name,basis:c.basis.label().into(),overlap_volume_m3:c.overlap_volume_m3,first_day,last_day})
    }).collect();
    let data=ActivityPlanData{id:Uuid::new_v4(),schedule_revision:rev,project_revision:project_rev,method:"calendar-daily-cpm-v1".into(),input_sha256:input_sha,unassigned_entities:entities.iter().filter(|e|!linked.contains(&e.id)).map(|e|e.id).collect(),finish_day:finish,currency:cost.currency.code().into(),linked_direct_cost:rows.iter().map(|r|r.direct_cost_known).sum(),cash:direct_curve(&rows,finish),rows,conflicts};
    Ok(ActivityPlanRecord{result_sha256:sha(&data),data})
}
impl EngCraftDesktopApp{
    pub(crate) fn activity_mode(&self)->bool{self.active_module==ModuleId::Motion4D&&self.motion4d_state.activities.mode}
    fn activity_input(&self,ts:&[ConstructionActivity])->String{sha(&(ts,&self.doc.entities,&self.qto.lines,&self.cost.boq_lines,self.cost.currency))}
    pub(crate) fn activity_has_pending(&self)->bool{self.motion4d_state.activities.preview.is_some()}
    fn activity_current(&self)->Option<&ActivityPlanRecord>{
        let d=&self.doc.activity_schedule;if validate_book(d).is_err(){return None;}
        let p=d.current.as_ref()?;
        (p.data.input_sha256==self.activity_input(&tasks(d))).then_some(p)
    }
    fn activity_preview_current(&self)->bool{
        let s=&self.motion4d_state.activities;
        s.preview.as_ref().is_some_and(|p|p.revision==self.doc.revision&&p.book_sha==book_hash(&self.doc.activity_schedule)&&p.draft_sha==sha(&s.draft)&&p.record.data.input_sha256==self.activity_input(&p.record.data.rows.iter().map(|r|r.task.clone()).collect::<Vec<_>>())&&valid_record(&p.record))
    }
    pub(crate) fn activity_is_preview(&self)->bool{self.activity_mode()&&self.activity_preview_current()}
    fn displayed_plan(&self)->Option<&ActivityPlanRecord>{
        if self.activity_preview_current(){self.motion4d_state.activities.preview.as_ref().map(|p|&p.record)}else{self.activity_current()}
    }
    pub(crate) fn activity_display_day(&self)->Option<i32>{if self.activity_mode()&&self.motion4d_state.activities.actual_view{Some(self.active_day.unwrap_or(self.activity_horizon()))}else{self.active_day}}
    pub(crate) fn activity_horizon(&self)->i32{
        if !self.activity_mode(){return self.constraints.total_schedule_days.max(1);}
        let planned=self.displayed_plan().map(|p|p.data.finish_day).unwrap_or(1);
        if self.motion4d_state.activities.actual_view{planned.max(self.doc.activity_schedule.progress.iter().map(|p|p.data_day).max().unwrap_or(1))}else{planned}
    }
    fn progress_at(&self,id:Uuid,day:i32)->Option<&ActivityProgress>{self.doc.activity_schedule.progress.iter().rev().find(|p|p.task_id==id&&p.data_day<=day)}
    pub(crate) fn activity_scene(&self)->Option<Vec<EngineeringEntity>>{
        if !self.activity_mode(){return None;}
        let actual=self.motion4d_state.activities.actual_view;
        let p=if actual{self.activity_current()}else{self.displayed_plan()};
        let Some(p)=p else{return Some(vec![]);};
        let scene=projected(&p.data.rows,&self.doc.entities);
        if !actual{return Some(scene);}
        let day=self.active_day.unwrap_or(self.activity_horizon());
        let index:BTreeMap<_,_>=p.data.rows.iter().flat_map(|r|r.task.entity_ids.iter().map(move|id|(*id,r))).collect();
        Some(scene.into_iter().filter_map(|mut e|{
            let task=index.get(&e.id)?;let p=self.progress_at(task.task.id,day)?;let start=p.actual_start?;
            e.time.start_day=start;e.time.end_day=p.actual_finish.unwrap_or(self.activity_horizon());
            Some(e)
        }).collect())
    }
    fn draft_from_task(&mut self,id:Uuid){
        if let Some(t)=tasks(&self.doc.activity_schedule).into_iter().find(|t|t.id==id){
            let s=&mut self.motion4d_state.activities;s.selected=Some(id);s.draft=Draft::from_task(&t);s.preview=None;s.error=None;
            if let Some(e)=t.entity_ids.first(){self.selected_id=Some(*e);}
            if let Some(progress)=self.doc.activity_schedule.progress.iter().rev().find(|p|p.task_id==id){s.actual_start=progress.actual_start.map(|v|v.to_string()).unwrap_or_default();s.actual_finish=progress.actual_finish.map(|v|v.to_string()).unwrap_or_default();s.percent=progress.percent.to_string();s.data_day=progress.data_day.to_string();s.note.clear();}
            else{s.actual_start.clear();s.actual_finish.clear();s.percent.clear();s.data_day.clear();s.note.clear();}
        }
    }
    fn preview_activity(&mut self,edit:bool,delete:bool){
        self.motion4d_state.activities.preview=None;self.motion4d_state.activities.error=None;
        self.refresh_document();
        let result=(||->Result<Proposal,String>{
            if self.cad_active(){return Err("先完成CAD编辑".into());}
            let d=&self.doc.activity_schedule;validate_book(d)?;if d.audit.len()>=4096{return Err("计划审计已达4096条".into());}
            let s=&self.motion4d_state.activities;let mut ts=tasks(d);
            if delete{
                let id=s.selected.ok_or("请选择已提交活动")?;
                if d.progress.iter().any(|p|p.task_id==id){return Err("活动已存在实际进度历史，禁止删除；须保留记录".into());}
                if ts.iter().any(|t|t.predecessors.iter().any(|p|p.predecessor==id)){return Err("活动仍被后续依赖引用，请先修改后续关系".into());}
                ts.retain(|t|t.id!=id);
            }else if edit{
                let t=s.draft.parse()?;
                if let Some(i)=ts.iter().position(|v|v.id==t.id){ts[i]=t;}else{ts.push(t);}
            }
            let input=self.activity_input(&ts);
            let record=prepare_plan(ts,&self.doc.entities,&self.qto,&self.cost,input,d.revision+1,self.doc.revision)?;
            Ok(Proposal{revision:self.doc.revision,book_sha:book_hash(d),draft_sha:sha(&s.draft),record})
        })();
        match result{Ok(p)=>{self.motion4d_state.activities.preview=Some(p);self.motion4d_state.activities.actual_view=false;self.playing_4d=false;self.active_day=None;self.vp.fit_next=true;},Err(e)=>{self.motion4d_state.activities.error=Some(e.clone());self.notify(e,true);}}
    }
    fn preview_activity_history(&mut self,id:Uuid){
        self.motion4d_state.activities.preview=None;self.motion4d_state.activities.error=None;self.refresh_document();
        let r=(||->Result<Proposal,String>{
            let d=&self.doc.activity_schedule;validate_book(d)?;
            let h=d.prior_plans.iter().find(|p|p.data.id==id).ok_or("历史计划不存在")?;
            let ts=h.data.rows.iter().map(|r|r.task.clone()).collect::<Vec<_>>();
            if d.progress.iter().any(|p|!ts.iter().any(|t|t.id==p.task_id)){return Err("历史定义会移除已有实际进度活动，禁止还原".into());}
            let input=self.activity_input(&ts);let record=prepare_plan(ts,&self.doc.entities,&self.qto,&self.cost,input,d.revision+1,self.doc.revision)?;
            Ok(Proposal{revision:self.doc.revision,book_sha:book_hash(d),draft_sha:sha(&self.motion4d_state.activities.draft),record})
        })();
        match r{Ok(p)=>{self.motion4d_state.activities.preview=Some(p);self.motion4d_state.activities.actual_view=false;self.playing_4d=false;self.active_day=None;},Err(e)=>self.motion4d_state.activities.error=Some(e)}
    }
    fn append_schedule(&mut self,mut next:ActivitySchedule,action:&str)->Result<(),String>{
        validate_book(&self.doc.activity_schedule)?;
        if self.doc.activity_schedule.audit.len()>=4096{return Err("计划审计已满，未覆盖历史".into());}
        if self.doc.activity_schedule.audit.len()>=4096||next.prior_plans.len()>256{return Err("计划/版本档案达到容量上限，未覆盖旧记录".into());}
        let project_rev=self.doc.revision.checked_add(1).ok_or("工程修订溢出")?;
        let before=book_hash(&self.doc.activity_schedule);let after=book_hash(&next);
        if before==after{return Err("无记录变化".into());}
        next.revision=self.doc.activity_schedule.revision.checked_add(1).ok_or("计划版本溢出")?;
        next.audit.push(ActivityAudit{revision:next.revision,action:action.into(),before_sha256:before,after_sha256:after});
        validate_book(&next)?;
        self.doc.activity_schedule=next;
        for i in [6,9,10]{if self.doc.workflow.steps[i]==eng_bundle::StepStatus::Done{self.doc.workflow.steps[i]=eng_bundle::StepStatus::Pending;self.doc.workflow.needs_review[i]=true;}}
        self.doc.revision=project_rev;self.doc.updated_at=Utc::now();self.vp.fit_next=true;
        Ok(())
    }
    fn commit_activity_plan(&mut self)->Result<(),String>{
        if !self.activity_preview_current(){return Err("活动、来源、输入或修订变化，须重新预览".into());}
        let p=self.motion4d_state.activities.preview.take().ok_or("先预览")?;
        let mut next=self.doc.activity_schedule.clone();
        let desired=self.motion4d_state.activities.draft.id;
        let selected=p.record.data.rows.iter().any(|r|r.task.id==desired).then_some(desired);
        if let Some(old)=next.current.take(){next.prior_plans.push(old);}
        next.current=Some(p.record);self.append_schedule(next,"确认计划")?;
        if let Some(id)=selected{self.draft_from_task(id);}else{let s=&mut self.motion4d_state.activities;s.selected=None;s.draft=Default::default();}
        Ok(())
    }
    fn freeze_activity_baseline(&mut self)->Result<(),String>{
        if self.activity_has_pending(){return Err("先确认或取消计划预览".into());}
        if self.doc.activity_schedule.baseline.is_some(){return Err("已有锁定基准；本阶段不允许覆盖，请另存受控版本".into());}
        let p=self.activity_current().ok_or("须有来源有效的已提交计划")?.clone();
        let mut next=self.doc.activity_schedule.clone();next.baseline=Some(p);self.append_schedule(next,"锁定原计划基准")
    }
    fn record_progress(&mut self)->Result<(),String>{
        if self.activity_has_pending(){return Err("先确认或取消计划预览".into());}
        let p=self.activity_current().ok_or("需要有效当前计划")?;
        let s=&self.motion4d_state.activities;let id=s.selected.ok_or("先选择活动")?;
        if !p.data.rows.iter().any(|r|r.task.id==id){return Err("活动已不存在".into());}
        let num=|x:&str|x.trim().parse::<i32>().map_err(|_|"实际日编号必须为整数");
        let opt=|x:&str|if x.trim().is_empty(){Ok(None)}else{num(x).map(Some)};
        let day=num(&s.data_day)?;let start=opt(&s.actual_start)?;let finish=opt(&s.actual_finish)?;let percent=Decimal::from_str(s.percent.trim()).map_err(|_|"进度须十进制百分比")?;
        if !(1..=MAX_PLAN_DAY).contains(&day)||!(Decimal::ZERO..=dec!(100)).contains(&percent)||start.is_some_and(|v|v<1||v>day)||finish.is_some_and(|v|start.is_none_or(|a|v<a)||v>day)||percent>Decimal::ZERO&&start.is_none()||(percent==dec!(100))!=finish.is_some()||s.note.trim().is_empty()||s.note.chars().count()>500{return Err("实际记录不一致：数据日、开完工、0–100%、100%才有完工日，并填写事实依据（≤500字）".into());}
        if let Some(old)=self.doc.activity_schedule.progress.iter().rev().find(|r|r.task_id==id){
            if day<=old.data_day||percent<old.percent||old.actual_start.is_some()&&old.actual_start!=start||old.actual_finish.is_some()&&old.actual_finish!=finish{return Err("实际历史不可覆盖/倒退，请另行受控纠错；数据日须严格递增".into());}
        }
        let mut next=self.doc.activity_schedule.clone();next.progress.push(ActivityProgress{id:Uuid::new_v4(),task_id:id,plan_id:p.data.id,data_day:day,actual_start:start,actual_finish:finish,percent,note:s.note.trim().into()});
        self.append_schedule(next,"追加实际进度")?;self.motion4d_state.activities.note.clear();Ok(())
    }
    fn add_activity_keyframe(&mut self)->Result<(),String>{
        if self.activity_has_pending(){return Err("未提交计划不能保存正式节点".into());}
        let p=self.activity_current().ok_or("须有有效当前计划")?;
        let day=self.active_day.unwrap_or(p.data.finish_day);let s=&self.motion4d_state.activities;
        let note=s.key_note.trim();if note.is_empty()||note.chars().count()>200{return Err("请输入关键节点说明（1–200字）".into());}
        if ! (1..=self.activity_horizon()).contains(&day)||self.doc.activity_schedule.keyframes.iter().any(|k|k.plan_id==p.data.id&&k.day==day&&k.actual==s.actual_view){return Err("节点超出时间范围或当前计划同日节点已存在".into());}
        let mut next=self.doc.activity_schedule.clone();next.keyframes.push(ActivityKeyframe{id:Uuid::new_v4(),plan_id:p.data.id,day,note:note.into(),actual:s.actual_view});
        self.append_schedule(next,"保存施工书签")?;self.motion4d_state.activities.key_note.clear();Ok(())
    }
    pub(crate) fn activity_completion_check(&self)->Result<(),String>{
        if !self.activity_mode()&&self.doc.activity_schedule.is_empty(){return Ok(());}
        if !self.activity_mode(){return Err("工程有独立活动计划，切换活动排程空间复核".into());}
        if self.activity_has_pending(){return Err("尚有未确认计划预览".into());}
        let p=self.activity_current().ok_or("无有效当前活动计划")?;
        if !p.data.unassigned_entities.is_empty()||!p.data.conflicts.is_empty(){return Err("存在未分配构件或同时存在干涉/候选，不能标记完整施工计划".into());}
        Ok(())
    }
    pub(crate) fn activity_review_issues(&self)->Vec<String>{
        let d=&self.doc.activity_schedule;if d.is_empty(){return vec![];}
        let Some(p)=self.activity_current()else{return vec!["独立活动计划来源过期或档案异常".into()];};
        let mut v=vec![];
        if !p.data.unassigned_entities.is_empty(){v.push(format!("独立活动计划有{}个设计构件未分配",p.data.unassigned_entities.len()));}
        for c in &p.data.conflicts{v.push(format!("活动计划 D{}–{} · {} ↔ {} · {}",c.first_day,c.last_day,c.a_name,c.b_name,c.basis));}
        v
    }
    pub(crate) fn activity_export(&mut self){
        if !self.collaboration_pending().is_empty(){self.notify("先确认或取消工作候选，再导出施工来源",true);return;}
        if !self.doc.imported_motion.is_empty(){self.external_export_plan();return;}
        let Some(p)=self.activity_current().cloned()else{self.notify("先提交有效当前活动计划；过期历史仍保存在ECP",true);return;};
        let archive=serde_json::json!({"project":self.doc.project_id,"project_revision":self.doc.revision,"scope":"Legacy internal activity calendar, not imported construction plan; daily calendar days; projected design source only; direct known priced scope, not project cash flow; actual facts user-recorded.","schedule":self.doc.activity_schedule});
        if let Ok(bytes)=serde_json::to_vec_pretty(&archive){self.save_export_file(&format!("activities-r{}-{}.json",self.doc.activity_schedule.revision,&p.result_sha256[..12]),&bytes);}
        let mut csv=String::from("ActivityUUID,Name,Phase,StartDay,FinishDay,DurationCalendarDays,LS,LF,TotalFloat,FreeFloat,Quantity,Unit,KnownDirectCost,UnpricedEntityCount,LinkedEntityUUIDs,Predecessors,Resource,Temporary\n");
        let esc=|v:&str|format!("\"{}\"",v.replace('"',"\"\""));
        for r in &p.data.rows{
            csv+=&format!("{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",r.task.id,esc(&r.task.name),esc(&r.task.phase),r.timing.early_start,r.timing.early_finish,r.timing.duration_days,r.timing.late_start,r.timing.late_finish,r.timing.total_float,r.timing.free_float,r.quantity.map(|v|v.to_string()).unwrap_or_default(),r.quantity_unit.as_deref().unwrap_or(""),r.direct_cost_known,r.unpriced_entities.len(),esc(&r.task.entity_ids.iter().map(ToString::to_string).collect::<Vec<_>>().join(";")),esc(&r.task.predecessors.iter().map(|d|format!("{}:{:?}:{:+}",d.predecessor,d.kind,d.lag_days)).collect::<Vec<_>>().join(";")),esc(&r.task.resource),r.task.temporary);
        }
        self.save_export_file(&format!("activities-r{}-{}.csv",self.doc.activity_schedule.revision,&p.result_sha256[..12]),csv.as_bytes());
    }
    pub(crate) fn activity_replan(&mut self){self.preview_activity(false,false);}
    pub(crate) fn activity_clash_report(&mut self){
        let Some(p)=self.activity_current()else{self.notify("无有效活动计划",true);return;};
        let lines=p.data.conflicts.iter().map(|c|format!("D{}–D{} {} ↔ {} · {} · {} m³",c.first_day,c.last_day,c.a_name,c.b_name,c.basis,c.overlap_volume_m3)).collect::<Vec<_>>();
        self.show_report("活动施工时段干涉",format!("已链接范围{}对同时存在候选。永久实体自开工持续存在；临时设施完工日后撤除。未分配{}项。\\n{}",lines.len(),p.data.unassigned_entities.len(),lines.join("\n")));
    }
    fn text_field(ui:&mut Ui,label:&str,value:&mut String){ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),label));ui.add(egui::TextEdit::singleline(value).desired_width(115.));});}
}

impl EngCraftDesktopApp{
    pub(crate) fn activity_ribbon(&mut self,ui:&mut Ui){
        let max=self.activity_horizon();
        if sw_ribbon_btn(ui,if self.playing_4d{SwIcon::Pause}else{SwIcon::Play},if self.playing_4d{"暂停4D"}else{"播放4D"},self.playing_4d).clicked(){
            if self.displayed_plan().is_none(){self.notify("先预览或提交有效活动计划",true);}
            else{if self.active_day.is_none_or(|d|d>=max){self.active_day=Some(1);}self.playing_4d=!self.playing_4d;}
        }
        if sw_ribbon_btn(ui,SwIcon::StepForward,"后一天",false).clicked(){self.active_day=Some((self.active_day.unwrap_or(0)+1).clamp(1,max));self.playing_4d=false;}
        if sw_ribbon_btn(ui,SwIcon::RebuildTrafficLight,"全周期",self.active_day.is_none()).clicked(){self.active_day=None;self.playing_4d=false;}
        if sw_ribbon_btn(ui,SwIcon::BenchmarkGauge,"关键路径",false).clicked(){self.activity_replan();}
        if sw_ribbon_btn(ui,SwIcon::KeyframeDiamond,"施工书签",false).clicked(){self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;}
        if sw_ribbon_btn(ui,SwIcon::AssemblyMates,"时段干涉",false).clicked(){self.activity_clash_report();}
        if sw_ribbon_btn(ui,SwIcon::ExportArrow,"导出活动",false).clicked(){self.activity_export();}
        if sw_ribbon_btn(ui,SwIcon::Motion4D,"旧构件时段",false).clicked(){self.motion4d_state.activities.mode=false;self.playing_4d=false;self.active_day=None;self.vp.fit_next=true;}
    }
    pub(crate) fn activity_panel(&mut self,ui:&mut Ui){
        let d=self.doc.activity_schedule.clone();
        let current=self.activity_current().cloned();
        let proposed=self.displayed_plan().cloned();
        let preview=self.motion4d_state.activities.preview.clone();
        let preview_valid=self.activity_preview_current();
        let max=self.activity_horizon();
        ui.label(crate::localize::tr(ui.ctx(),"设计源活动排程 · 每日均为日历日（不排除周末/假日）· D1起，FS+0为前项完工后次日。独立装配实例不自动纳入。"));
        if let Err(e)=validate_book(&d){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));}
        if d.current.is_some()&&current.is_none(){ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"原计划来源过期/摘要异常；历史保留，当前4D不显示旧结果，请重排并确认。"));}
        let mut replan=false;let mut freeze=false;let mut export=false;let mut historical=None;
        Self::group_box(ui,crate::localize::tr(ui.ctx(),"1. 计划、锁定基准与甘特图"),|ui|{
            ui.label(crate::localize::tr_message(ui.ctx(),format!("活动台账 R{} · 当前计划 {} · 基准 {}",d.revision,d.current.as_ref().map(|p|format!("R{}",p.data.schedule_revision)).unwrap_or_else(||crate::localize::tr(ui.ctx(),"未提交").into()),d.baseline.as_ref().map(|p|format!("R{}",p.data.schedule_revision)).unwrap_or_else(||crate::localize::tr(ui.ctx(),"未锁定").into()))));
            ui.horizontal_wrapped(|ui|{
                if crate::icons::action_button(ui,crate::icons::SwIcon::NewDoc,"新建活动",true,false).clicked(){let s=&mut self.motion4d_state.activities;s.selected=None;s.draft=Draft::default();s.preview=None;s.error=None;}
                replan=crate::icons::action_button(ui,crate::icons::SwIcon::RebuildTrafficLight,"预览重排已提交活动",true,false).clicked();freeze=crate::icons::action_button(ui,crate::icons::SwIcon::Lock,"锁定当前计划为基准",d.baseline.is_none()&&current.is_some()&&preview.is_none(),false).clicked();
                export=crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"导出活动计划 CSV/JSON",true,false).clicked();
            });
            if !d.prior_plans.is_empty(){ui.collapsing(crate::localize::tr(ui.ctx(),"历史计划（完整结果保留，复算为新版本）"),|ui|for p in d.prior_plans.iter().rev(){
                if crate::icons::action_button_target(ui,SwIcon::Reopen,"预览历史定义",&format!("R{} · D{}",p.data.schedule_revision,p.data.finish_day),&crate::localize::tr_message(ui.ctx(),format!("预览历史定义 R{} · D{}",p.data.schedule_revision,p.data.finish_day)),true,false).clicked(){historical=Some(p.data.id);}
            });}
            ui.horizontal(|ui|{
                let s=&mut self.motion4d_state.activities;
                let old=s.actual_view;
                ui.selectable_value(&mut s.actual_view,false,crate::localize::tr(ui.ctx(),"计划回放"));
                ui.add_enabled_ui(preview.is_none(),|ui|{ui.selectable_value(&mut s.actual_view,true,crate::localize::tr(ui.ctx(),"实际记录回看"));});
                if old!=s.actual_view{self.playing_4d=false;self.active_day=None;self.vp.fit_next=true;}
            });
            let mut day=self.active_day.unwrap_or(max).clamp(1,max);
            if ui.add(egui::Slider::new(&mut day,1..=max).prefix("D").text(format!("/ D{max}"))).changed(){self.active_day=Some(day);self.playing_4d=false;}
            ui.horizontal(|ui|{
                if crate::icons::action_button(ui,crate::icons::SwIcon::Previous,"前一天",true,false).clicked(){self.active_day=Some((day-1).max(1));self.playing_4d=false;}
                if crate::icons::action_button(ui,crate::icons::SwIcon::StepForward,"后一天",true,false).clicked(){self.active_day=Some((day+1).min(max));self.playing_4d=false;}
                if crate::icons::action_button(ui,if self.playing_4d{SwIcon::Pause}else{SwIcon::Play},if self.playing_4d{"暂停"}else{"播放"},true,self.playing_4d).clicked(){self.playing_4d=!self.playing_4d;self.active_day=Some(if day==max{1}else{day});}
            });
            ui.small(crate::localize::tr(ui.ctx(),if self.motion4d_state.activities.actual_view{"实际回看：只显示截至所选数据日已记录开工的构件；完整模型可见不等于已实物完成。"}else{"计划回放：开工后显示完整模型；永久保留，临时设施完工日后撤除。状态为所选日结束时的计划状态，不是实际验收。"}));
            if let Some(p)=&proposed{
                ui.strong(crate::localize::tr_message(ui.ctx(),format!("{} D{} 完工 · 零总时差受依赖与限制约束",crate::localize::tr(ui.ctx(),if preview_valid{"候选计划（未提交）"}else{"已提交计划"}),p.data.finish_day)));
                let span=p.data.finish_day.max(1);
                for r in &p.data.rows{
                    ui.horizontal(|ui|{
                        let title=format!("{} {}",if r.timing.total_float==0{"★"}else{"·"},r.task.name);
                        if ui.selectable_label(self.motion4d_state.activities.selected==Some(r.task.id),title).clicked(){self.draft_from_task(r.task.id);}
                        ui.small(format!("D{}–{} TF={} FF={}",r.timing.early_start,r.timing.early_finish,r.timing.total_float,r.timing.free_float));
                    });
                    let (rect,_)=ui.allocate_exact_size(Vec2::new(ui.available_width().max(100.),15.),egui::Sense::hover());let painter=ui.painter();
                    painter.rect_filled(rect,3.,Color32::from_rgb(233,238,244));
                    let to_x=|n:i32|rect.left()+rect.width()*(n as f32/span as f32).clamp(0.,1.);
                    let x1=to_x(r.timing.early_start-1);let x2=to_x(r.timing.early_finish);
                    painter.rect_filled(egui::Rect::from_min_max(egui::pos2(x1,rect.top()+1.),egui::pos2(x2,rect.bottom()-1.)),2.,if r.timing.total_float==0{SW_ERR}else{SW_BLUE});
                    painter.line_segment([egui::pos2(to_x(day),rect.top()),egui::pos2(to_x(day),rect.bottom())],Stroke::new(1_f32,SW_MUTED));
                    if let Some(b)=d.baseline.as_ref().and_then(|b|b.data.rows.iter().find(|b|b.task.id==r.task.id)){ui.small(crate::localize::tr_message(ui.ctx(),format!("基准 D{}–{} → 当前完工偏差 {:+}日",b.timing.early_start,b.timing.early_finish,r.timing.early_finish-b.timing.early_finish)));}
                    let status=if self.motion4d_state.activities.actual_view{self.progress_at(r.task.id,day).map(|p|format!("记录 D{} · {}% · 实开偏差 {} · 实完偏差 {}",p.data_day,p.percent,p.actual_start.map(|v|format!("{:+}日",v-r.timing.early_start)).unwrap_or("未开工".into()),p.actual_finish.map(|v|format!("{:+}日",v-r.timing.early_finish)).unwrap_or("未完工".into()))).unwrap_or("无该日以前实际记录".into())}
                    else if day<r.timing.early_start{"计划未开始".into()}else if day<r.timing.early_finish{"计划施工中".into()}else if r.task.temporary&&day>r.timing.early_finish{"计划撤除".into()}else{"计划完工".into()};
                    ui.small(crate::localize::tr_message(ui.ctx(),status));
                }
                if let Some(b)=&d.baseline{let missing=b.data.rows.iter().filter(|b|!p.data.rows.iter().any(|r|r.task.id==b.task.id)).count();if missing>0{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("{missing}项基准活动已不在当前计划，历史仍保留")));}}
            }else{
                ui.label(crate::localize::tr(ui.ctx(),"无可用当前计划。新建活动，或重新预览历史活动。"));
                for row in d.current.iter().flat_map(|p|p.data.rows.iter()){if ui.selectable_label(self.motion4d_state.activities.selected==Some(row.task.id),format!("{} · {}",crate::localize::tr(ui.ctx(),"历史"),row.task.name)).clicked(){self.draft_from_task(row.task.id);}}
            }
        });
        if replan{self.activity_replan();}
        if let Some(id)=historical{self.preview_activity_history(id);}
        if freeze{if let Err(e)=self.freeze_activity_baseline(){self.motion4d_state.activities.error=Some(e);}}
        if export{self.activity_export();}
        let mut edit=false;let mut delete=false;
        Self::group_box(ui,crate::localize::tr(ui.ctx(),"2. 活动编辑（只修改草稿）"),|ui|{
            let s=&mut self.motion4d_state.activities;
            ui.small(crate::localize::tr_message(ui.ctx(),format!("活动 UUID {:.8}",s.draft.id.to_string())));
            Self::text_field(ui,"活动名称",&mut s.draft.name);Self::text_field(ui,"阶段",&mut s.draft.phase);
            ui.menu_button(crate::localize::tr_message(ui.ctx(),format!("链接设计构件（{}）",s.draft.entities.len())),|ui|{
                for e in &self.doc.entities{
                    let mut selected=s.draft.entities.contains(&e.id);if ui.checkbox(&mut selected,format!("{} · {:.8}",e.name,e.id.to_string())).changed(){if selected{s.draft.entities.push(e.id);}else{s.draft.entities.retain(|id|*id!=e.id);}}
                }
            });
            ui.horizontal(|ui|{ui.selectable_value(&mut s.draft.rate_mode,false,crate::localize::tr(ui.ctx(),"指定日历工期"));ui.selectable_value(&mut s.draft.rate_mode,true,crate::localize::tr(ui.ctx(),"QTO原量 ÷ 生产率"));});
            if s.draft.rate_mode{
                egui::ComboBox::from_id_salt("activity_unit").selected_text(&s.draft.unit).show_ui(ui,|ui|for u in ["m3","m2","m","kg","nr"]{ui.selectable_value(&mut s.draft.unit,u.into(),u);});
                Self::text_field(ui,"生产率（单位/日）",&mut s.draft.rate);
                ui.small(crate::localize::tr(ui.ctx(),"只取每个链接构件的正式同单位QTO主项raw原量；不计损耗和组合子项，向上取整到日。"));
            }else{Self::text_field(ui,"工期（日历日）",&mut s.draft.days);}
            Self::text_field(ui,"最早开工D",&mut s.draft.not_before);Self::text_field(ui,"固定开工D（可空）",&mut s.draft.fixed);Self::text_field(ui,"最迟完工D（可空）",&mut s.draft.deadline);
            Self::text_field(ui,"独占资源（可空）",&mut s.draft.resource);ui.small(crate::localize::tr(ui.ctx(),"同名资源容量1，重叠拒绝，不自动资源平衡；留空不作资源能力证明。"));
            ui.checkbox(&mut s.draft.temporary,crate::localize::tr(ui.ctx(),"临时设施（完工日后拆除）"));
            ui.separator();ui.label(crate::localize::tr(ui.ctx(),"前置依赖：每条关系独立类型和滞后"));
            egui::ComboBox::from_id_salt("activity_pred").selected_text(tasks(&d).iter().find(|t|Some(t.id)==s.draft.new_pred).map(|t|t.name.as_str()).unwrap_or(crate::localize::tr(ui.ctx(),"请选择前置活动"))).show_ui(ui,|ui|for t in tasks(&d){if t.id!=s.draft.id{ui.selectable_value(&mut s.draft.new_pred,Some(t.id),format!("{} · {:.8}",t.name,t.id.to_string()));}});
            ui.horizontal(|ui|{
                for k in [ActivityDependencyKind::FS,ActivityDependencyKind::SS,ActivityDependencyKind::FF,ActivityDependencyKind::SF]{ui.selectable_value(&mut s.draft.kind,k,format!("{k:?}"));}
            });
            Self::text_field(ui,"滞后/提前（±日）",&mut s.draft.lag);
            if crate::icons::action_button(ui,crate::icons::SwIcon::Chain,"添加到前置草稿",true,false).clicked(){
                if let (Some(id),Ok(lag))=(s.draft.new_pred,s.draft.lag.trim().parse::<i32>()){
                    if s.draft.pred.iter().any(|p|p.predecessor==id&&p.kind==s.draft.kind){s.error=Some("同一前置/类型已存在".into());}else{s.draft.pred.push(ActivityDependency{predecessor:id,kind:s.draft.kind,lag_days:lag});}
                }else{s.error=Some("请选择前置并输入整数滞后".into());}
            }
            let mut rem=None;for(i,p)in s.draft.pred.iter().enumerate(){ui.horizontal(|ui|{ui.small(crate::localize::tr_message(ui.ctx(),format!("前置 {:.8} {:?} {:+}日",p.predecessor.to_string(),p.kind,p.lag_days)));if crate::icons::action_button_target(ui,SwIcon::Trash,"删除前置草稿",&p.predecessor.to_string(),"×",true,false).clicked(){rem=Some(i);}});}if let Some(i)=rem{s.draft.pred.remove(i);}
            ui.horizontal(|ui|{edit=crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"预览活动编辑",true,false).clicked();delete=crate::icons::action_button(ui,crate::icons::SwIcon::Trash,"预览删除活动",s.selected.is_some(),false).clicked();});
        });
        if edit||delete{self.preview_activity(edit,delete);}
        let mut confirm=false;let mut cancel=false;
        if let Some(p)=self.motion4d_state.activities.preview.clone(){
            let valid=self.activity_preview_current();
            Self::group_box(ui,crate::localize::tr(ui.ctx(),"3. 事务预览（尚未提交）"),|ui|{
                ui.label(crate::localize::tr_message(ui.ctx(),format!("最早完工 D{} / 旧 D{} · 活动 {} · 未分配构件 {}",p.record.data.finish_day,d.current.as_ref().map(|r|r.data.finish_day).unwrap_or(0),p.record.data.rows.len(),p.record.data.unassigned_entities.len())));
                ui.small(crate::localize::tr_message(ui.ctx(),format!("输入SHA {}…",&p.record.data.input_sha256[..12])));
                for r in &p.record.data.rows{if r.quantity.is_some(){ui.label(crate::localize::tr_message(ui.ctx(),format!("{}：{} {} → {}日",r.task.name,r.quantity.unwrap(),r.quantity_unit.as_deref().unwrap_or(""),r.timing.duration_days)));}}
                if !valid{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"输入/来源/修订变化，须重新预览"));}
                ui.horizontal(|ui|{confirm=crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"确认活动计划",valid,false).clicked();cancel=crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消计划预览",true,false).clicked();});
            });
        }
        if confirm{if let Err(e)=self.commit_activity_plan(){self.motion4d_state.activities.error=Some(e);}}
        if cancel{self.motion4d_state.activities.preview=None;self.motion4d_state.activities.error=None;self.active_day=None;self.vp.fit_next=true;}
        if let Some(e)=&self.motion4d_state.activities.error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));}
        let mut progress=false;let mut key=false;
        Self::group_box(ui,crate::localize::tr(ui.ctx(),"4. 实际记录与施工书签（追加、不覆盖计划）"),|ui|{
            let s=&mut self.motion4d_state.activities;
            ui.small(crate::localize::tr_message(ui.ctx(),format!("活动：{}",tasks(&d).iter().find(|t|Some(t.id)==s.selected).map(|t|t.name.as_str()).unwrap_or(crate::localize::tr(ui.ctx(),"请选择已提交活动")))));
            Self::text_field(ui,"数据日D",&mut s.data_day);Self::text_field(ui,"实际开工D（可空）",&mut s.actual_start);Self::text_field(ui,"实际完工D（可空）",&mut s.actual_finish);Self::text_field(ui,"实际完成 %",&mut s.percent);Self::text_field(ui,"事实依据",&mut s.note);
            progress=crate::icons::action_button(ui,crate::icons::SwIcon::InsertComponent,"追加实际进度",true,false).clicked();
            for p in d.progress.iter().filter(|p|Some(p.task_id)==s.selected).rev().take(3){ui.small(crate::localize::tr_message(ui.ctx(),format!("D{} · {}% · 开工 {:?} · 完工 {:?}",p.data_day,p.percent,p.actual_start,p.actual_finish)));}
            Self::text_field(ui,"施工节点说明",&mut s.key_note);key=crate::icons::action_button(ui,crate::icons::SwIcon::SaveDisk,"保存当前施工书签",true,false).clicked();
            let current_id=current.as_ref().map(|p|p.data.id);
            for k in &d.keyframes{
                let enabled=Some(k.plan_id)==current_id&&k.actual==s.actual_view;
                if ui.add_enabled_ui(enabled,|ui|ui.selectable_label(self.active_day==Some(k.day),format!("D{} {} · {}",k.day,k.note,crate::localize::tr(ui.ctx(),if enabled{"当前"}else{"历史"})))).inner.clicked(){self.active_day=Some(k.day);self.playing_4d=false;}
            }
        });
        if progress{if let Err(e)=self.record_progress(){self.motion4d_state.activities.error=Some(e);}}
        if key{if let Err(e)=self.add_activity_keyframe(){self.motion4d_state.activities.error=Some(e);}}
        Self::group_box(ui,crate::localize::tr(ui.ctx(),"5. 计划直费曲线及施工时段检查"),|ui|{
            if let Some(p)=&proposed{
                let missing=p.data.rows.iter().map(|r|r.unpriced_entities.len()).sum::<usize>();
                ui.label(crate::localize::tr_message(ui.ctx(),format!("关联已计价直接成本 {} {} · 未完整计价 {} 构件 · 未分配 {} 构件",p.data.currency,p.data.linked_direct_cost,missing,p.data.unassigned_entities.len())));
                ui.small(crate::localize::tr(ui.ctx(),"按活动日历工期均摊，累计舍入差额保全；仅已计价直费，不含税费、间接费或实际支付，不替代项目5D。"));
                for c in p.data.cash.iter().take(4){ui.label(crate::localize::tr_message(ui.ctx(),format!("D{}–{} · 本期 {} · 累计 {}",c.start_day,c.end_day,c.direct_cost,c.cumulative)));}
                ui.label(crate::localize::tr_message(ui.ctx(),format!("同时存在干涉/未证实候选 {} 对",p.data.conflicts.len())));
                for c in p.data.conflicts.iter().take(6){ui.colored_label(SW_ERR,format!("D{}–{} · {} ↔ {} · {}",c.first_day,c.last_day,c.a_name,c.b_name,crate::localize::tr(ui.ctx(),&c.basis)));}
            }else{ui.small(crate::localize::tr(ui.ctx(),"无有效当前/候选计划，不展示伪现金流或碰撞结果。"));}
        });
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn fixture()->EngCraftDesktopApp{
        let mut a=EngCraftDesktopApp::blank();let base=seed::build_seed_project().entities[1].clone();
        for(i,x)in [0,5000,7000,9000].into_iter().enumerate(){
            let mut e=base.clone();e.id=Uuid::new_v4();e.name=["A 基础4m³","B 主体","C 并行","D 收尾"][i].into();
            e.origin=FixedPoint3D::from_mm(x,0,0);e.dims=ExactDimension3D::from_mm(if i==0{4000}else{1000},1000,1000);
            e.param_bindings=Default::default();e.property_overrides.clear();e.time=eng_bim::TimeConstraint{start_day:90,end_day:99,..Default::default()};
            if let TagClassification::Classified{ref mut pbs,..}=e.classification{pbs.sequence+=i as u32;}
            a.doc.entities.push(e);
        }
        a.recompute_all();a.switch_module(ModuleId::Motion4D);a.motion4d_state.activities.mode=true;a
    }
    fn click(a:&mut EngCraftDesktopApp,label:&str){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,2150.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.motion4d_panel(ui));});
        let _=run(a,vec![]);let out=run(a,vec![]);
        let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing control {label}"));
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    fn capture(a:&mut EngCraftDesktopApp,name:&str){
        let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE")else{return};
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);ctx.set_pixels_per_point(1.);
        let render=|a:&mut EngCraftDesktopApp|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1920.,1860.))),..Default::default()},|ctx|{
            a.top_bar(ctx);
            egui::SidePanel::left("activity-capture").exact_width(720.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|a.motion4d_panel(ui));});
            egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx,|ui|{
                let items=a.activity_scene().unwrap_or_default();
                ui.colored_label(SW_BLUE,if a.activity_is_preview(){"活动排程候选回放（未提交）"}else{"独立活动计划/实际记录回放（非施工形态模拟）"});
                let day=a.activity_display_day();
                show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,&items,&a.hidden_ids,&a.transparent_ids,items.len(),a.selected_id,day,None,None,None,true);
            });
        });
        for _ in 0..10{let _=render(a);}let out=render(a);
        let mesh=ctx.tessellate(out.shapes,out.pixels_per_point);let font=ctx.fonts(|f|f.image());
        let pixels:Vec<u8>=font.srgba_pixels(None).flat_map(|c|c.to_array()).collect();
        let meshes:Vec<_>=mesh.into_iter().map(|m|{
            let egui::epaint::Primitive::Mesh(v)=m.primitive else{panic!("capture requires vector mesh");};
            assert_eq!(v.texture_id,egui::TextureId::Managed(0));let vertices:Vec<_>=v.vertices.iter().map(|v|serde_json::json!([v.pos.x,v.pos.y,v.uv.x,v.uv.y,v.color.to_array()])).collect();
            serde_json::json!({"clip":[m.clip_rect.min.x,m.clip_rect.min.y,m.clip_rect.max.x,m.clip_rect.max.y],"vertices":vertices,"indices":v.indices})
        }).collect();let dir=std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();std::fs::write(dir.join(format!("{name}.rgba")),pixels).unwrap();
        std::fs::write(dir.join(format!("{name}.json")),serde_json::to_vec(&serde_json::json!({"size":[1920,1860],"atlas_size":font.size,"meshes":meshes})).unwrap()).unwrap();
    }
    fn build(a:&mut EngCraftDesktopApp,i:usize,name:&str,days:&str,pred:Vec<ActivityDependency>,quantity:bool)->Uuid{
        click(a,"新建活动");let s=&mut a.motion4d_state.activities;
        s.draft.name=name.into();s.draft.phase="合成施工".into();s.draft.entities=vec![a.doc.entities[i].id];s.draft.days=days.into();s.draft.pred=pred;s.draft.rate_mode=quantity;s.draft.unit="m3".into();s.draft.rate="1".into();s.draft.resource=format!("合成独占班组{}",i+1);s.draft.temporary=i==2;
        let id=s.draft.id;click(a,"预览活动编辑");assert!(a.activity_preview_current(),"{:?}",a.motion4d_state.activities.error);click(a,"确认活动计划");assert!(a.activity_current().is_some());id
    }
    fn dep(id:Uuid,kind:ActivityDependencyKind,lag:i32)->ActivityDependency{ActivityDependency{predecessor:id,kind,lag_days:lag}}
    #[test]
    fn actual_ui_network_baseline_quantity_progress_replay_and_source_invalidation(){
        let mut a=fixture();let original=a.doc.entities.clone();assert!(a.activity_scene().unwrap().is_empty());capture(&mut a,"07A_blank");
        let aa=build(&mut a,0,"A 基础","4",vec![],true);
        let bb=build(&mut a,1,"B 主体","3",vec![dep(aa,ActivityDependencyKind::FS,0)],false);
        let cc=build(&mut a,2,"C 临时并行","2",vec![dep(aa,ActivityDependencyKind::SS,1)],false);
        // Final task preview shown before confirmation.
        click(&mut a,"新建活动");let s=&mut a.motion4d_state.activities;s.draft.name="D 收尾".into();s.draft.entities=vec![a.doc.entities[3].id];s.draft.days="2".into();s.draft.pred=vec![dep(bb,ActivityDependencyKind::FS,1),dep(cc,ActivityDependencyKind::FS,0)];s.draft.resource="合成班组D".into();
        let dd=s.draft.id;let rev=a.doc.revision;click(&mut a,"预览活动编辑");let preview=a.motion4d_state.activities.preview.as_ref().unwrap();
        assert_eq!(preview.record.data.finish_day,10);assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.activity_schedule.current.as_ref().unwrap().data.rows.len(),3);
        capture(&mut a,"07A_preview");click(&mut a,"确认活动计划");
        let p=a.activity_current().unwrap().clone();
        assert_eq!(p.data.rows.iter().map(|r|(r.timing.early_start,r.timing.early_finish,r.timing.total_float,r.timing.free_float)).collect::<Vec<_>>(),vec![(1,4,0,0),(5,7,0,0),(2,3,5,5),(9,10,0,0)]);
        assert_eq!(p.data.rows[0].quantity,Some(dec!(4)));assert_eq!(p.data.rows[0].quantity_sources.len(),1);assert!(p.data.unassigned_entities.is_empty());assert!(p.data.conflicts.is_empty());
        assert_eq!(p.data.cash.last().unwrap().cumulative,p.data.linked_direct_cost);assert_eq!(p.data.linked_direct_cost,a.cost.direct_cost_total);assert!(p.data.rows.iter().all(|r|r.unpriced_entities.is_empty()));
        assert_eq!(a.doc.entities,original);assert_eq!(a.doc.activity_schedule.prior_plans.len(),3);
        assert!(a.activity_completion_check().is_ok());
        click(&mut a,"锁定当前计划为基准");let baseline=a.doc.activity_schedule.baseline.clone().unwrap();assert_eq!(baseline.data.finish_day,10);assert!(a.freeze_activity_baseline().is_err());
        a.active_day=Some(3);let scene=a.activity_scene().unwrap();assert_eq!(scene.iter().filter(|e|e.time.is_active_at(3)).count(),2);assert_eq!(scene.iter().filter(|e|e.time.is_active_at(4)).count(),1);assert_eq!(scene.iter().filter(|e|e.time.is_active_at(9)).count(),3);
        capture(&mut a,"07A_committed_baseline");
        // actual is explicitly user-recorded; plan completion is not actual.
        a.draft_from_task(aa);let s=&mut a.motion4d_state.activities;s.data_day="3".into();s.actual_start="1".into();s.actual_finish.clear();s.percent="50".into();s.note="合成验收：D3 现场记录50%".into();
        click(&mut a,"追加实际进度");assert_eq!(a.doc.activity_schedule.progress.len(),1);assert_eq!(a.doc.activity_schedule.progress[0].percent,dec!(50));assert_eq!(a.doc.activity_schedule.current.as_ref().unwrap(),&p);
        a.motion4d_state.activities.actual_view=true;a.active_day=Some(3);assert_eq!(a.activity_scene().unwrap().len(),1);capture(&mut a,"07A_actual");
        a.motion4d_state.activities.key_note="D3实际进度节点".into();click(&mut a,"保存当前施工书签");assert_eq!(a.doc.activity_schedule.keyframes.len(),1);
        assert!(a.record_progress().is_err());a.motion4d_state.activities.actual_view=false;
        // A -> D -> B -> A cycle rejected; no modification to current or histories.
        a.draft_from_task(aa);a.motion4d_state.activities.draft.pred=vec![dep(dd,ActivityDependencyKind::FS,0)];
        let before=a.doc.activity_schedule.clone();click(&mut a,"预览活动编辑");assert!(a.motion4d_state.activities.preview.is_none());assert!(a.motion4d_state.activities.error.as_ref().unwrap().contains("循环"));assert_eq!(a.doc.activity_schedule,before);capture(&mut a,"07A_cycle_error");
        a.draft_from_task(aa);a.motion4d_state.activities.draft.resource="合成独占班组3".into();click(&mut a,"预览活动编辑");assert!(a.motion4d_state.activities.error.as_ref().unwrap().contains("资源"));
        // source edits without revision invalidate and require refreshed QTO; no automatic overwrite.
        a.draft_from_task(aa);a.doc.entities[0].dims.length=FixedLength::from_mm(5000);assert!(a.activity_current().is_none());assert!(a.activity_scene().unwrap().is_empty());assert!(a.activity_completion_check().is_err());
        click(&mut a,"预览重排已提交活动");let proposal=a.motion4d_state.activities.preview.as_ref().unwrap();assert_eq!(proposal.record.data.rows[0].quantity,Some(dec!(5)));assert_eq!(proposal.record.data.finish_day,11);
        click(&mut a,"确认活动计划");assert_eq!(a.activity_current().unwrap().data.finish_day,11);assert_eq!(a.doc.activity_schedule.baseline.as_ref().unwrap(),&baseline);assert_eq!(a.doc.activity_schedule.prior_plans.len(),4);assert!(a.doc.activity_schedule.prior_plans.iter().any(|r|r.data.id==p.data.id));assert_eq!(a.doc.activity_schedule.keyframes[0].plan_id,p.data.id);
        capture(&mut a,"07A_replan_variance");
        let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();a.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);
        assert_eq!(a.doc.activity_schedule.current.as_ref().unwrap().data.finish_day,11);assert_eq!(a.doc.activity_schedule.baseline.as_ref().unwrap().data.finish_day,10);assert_eq!(a.doc.activity_schedule.progress.len(),1);assert_eq!(a.doc.activity_schedule.keyframes.len(),1);assert!(validate_book(&a.doc.activity_schedule).is_ok());
        a.switch_module(ModuleId::Motion4D);assert!(a.activity_mode());assert!(a.activity_current().is_some());
        let dir=std::env::temp_dir().join(format!("engos-07a-{}",Uuid::new_v4()));a.export_dir=dir.clone();let sha=a.activity_current().unwrap().result_sha256.clone();let rev=a.doc.activity_schedule.revision;a.activity_export();
        let text=std::fs::read_to_string(dir.join(format!("activities-r{}-{}.csv",rev,&sha[..12]))).unwrap();assert!(text.contains("TotalFloat"));assert!(text.contains(&aa.to_string()));assert!(text.contains(":SS:+1"));
        assert!(std::fs::read(dir.join(format!("activities-r{}-{}.json",rev,&sha[..12]))).is_ok());std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn quantity_invalid_duplicate_and_direct_curve_cents(){
        let mut a=fixture();let aa=build(&mut a,0,"A","4",vec![],true);
        let p=a.activity_current().unwrap().clone();let mut t=p.data.rows[0].task.clone();let costs=a.cost.clone();let mut t2=t.clone();t2.id=Uuid::new_v4();
        assert!(prepare_plan(vec![t.clone(),t2],&a.doc.entities,&a.qto,&costs,"test".into(),2,1).is_err());
        t.duration=ActivityDuration::QuantityRate{unit:"kg".into(),units_per_day:dec!(1)};assert!(prepare_plan(vec![t],&a.doc.entities,&a.qto,&costs,"test".into(),2,1).is_err());
        let mut r=p.data.rows[0].clone();r.timing.early_start=29;r.timing.early_finish=33;r.timing.duration_days=5;r.direct_cost_known=dec!(100.01);
        let curve=direct_curve(&[r],33);assert_eq!(curve[0].direct_cost,dec!(40.00));assert_eq!(curve[1].direct_cost,dec!(60.01));assert_eq!(curve[1].cumulative,dec!(100.01));
        a.draft_from_task(aa);a.motion4d_state.activities.draft.name="A modified".into();a.preview_activity(true,false);assert!(a.activity_preview_current());
        a.motion4d_state.activities.draft.name="changed after preview".into();assert!(a.commit_activity_plan().is_err());assert_eq!(a.doc.activity_schedule.current.as_ref().unwrap(),&p);
        let mut corrupt=a.doc.activity_schedule.clone();corrupt.current.as_mut().unwrap().data.finish_day=999;assert!(validate_book(&corrupt).is_err());
    }
    #[test]
    fn actual_temporary_time_conflict_has_exact_first_and_last_day(){
        let mut a=fixture();a.doc.entities.truncate(2);
        a.doc.entities[0].dims=ExactDimension3D::from_mm(1000,1000,1000);
        a.doc.entities[1].origin=FixedPoint3D::from_mm(500,0,0);a.refresh_document();
        let mk=|name:&str,id:Uuid,temporary:bool|ConstructionActivity{id:Uuid::new_v4(),name:name.into(),phase:"".into(),entity_ids:vec![id],duration:ActivityDuration::Manual{days:2},predecessors:vec![],not_before_day:1,fixed_start_day:None,finish_by_day:None,resource:"".into(),temporary};
        let t1=mk("临时",a.doc.entities[0].id,true);let mut t2=mk("永久",a.doc.entities[1].id,false);
        t2.predecessors=vec![dep(t1.id,ActivityDependencyKind::FS,0)];
        let p=prepare_plan(vec![t1.clone(),t2.clone()],&a.doc.entities,&a.qto,&a.cost,"synthetic".into(),1,1).unwrap();
        assert_eq!(p.data.rows[1].timing.early_start,3);assert!(p.data.conflicts.is_empty());
        t2.predecessors=vec![dep(t1.id,ActivityDependencyKind::SS,1)];
        let p=prepare_plan(vec![t1,t2],&a.doc.entities,&a.qto,&a.cost,"synthetic".into(),1,1).unwrap();
        assert_eq!(p.data.conflicts.len(),1);let c=&p.data.conflicts[0];
        assert_eq!((c.first_day,c.last_day,c.overlap_volume_m3),(2,2,dec!(0.5)));
    }

}
