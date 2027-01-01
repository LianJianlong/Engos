//! Imported schedule → explicit model binding → kinematic translation/show
//! → snapshot and sampled-time intersection. Never modifies source geometry,
//! reschedules imported dates, or manufactures solver/dynamics results.
use super::*;
use super::imported_schedule::{import,clock_label,clock,SIZE_LIMIT};
use eng_bim::{ImportedMotionAction,ImportedMotionKind,MotionScenario,MotionScenarioRecord,MotionSpace,MotionWaypoint,ImportedMotionTask};
use rust_decimal::Decimal;
use std::collections::{BTreeMap,BTreeSet};
use std::path::Path;
use std::io::Read;
mod rebind;
mod plan_revision;
mod batch_binding;
mod sweep;
use rebind::RebindDraft;

#[derive(Debug,Clone,Copy,PartialEq,Eq,serde::Serialize)]
enum ActionMode{Move,Install,Remove}
fn action_label(kind:&ImportedMotionKind)->&'static str{match kind{ImportedMotionKind::TranslatePath{..}=>"路径移动",ImportedMotionKind::InstallAtFinish=>"安装显示",ImportedMotionKind::RemoveAtFinish=>"拆除完工隐藏"}}
#[derive(Debug,Clone)]
pub(crate) struct ExternalUi{
    pub mode:bool,collision_tab:bool,dynamic_tab:bool,path:String,space:MotionSpace,selected_task:Option<String>,target:Option<Uuid>,action_mode:ActionMode,
    waypoints:String,selected_action:Option<Uuid>,preview:Option<Proposal>,rebind:Option<RebindDraft>,plan_revision:Option<plan_revision::Draft>,batch_binding:Option<batch_binding::Draft>,error:Option<String>,
    instant:Option<i64>,seek:String,step_seconds:String,dynamic_needs_rescan:bool,dynamic:Option<Scan>,static_result:Option<Scan>,
}
impl Default for ExternalUi{fn default()->Self{Self{mode:true,collision_tab:false,dynamic_tab:false,path:String::new(),space:MotionSpace::Design,selected_task:None,target:None,action_mode:ActionMode::Move,waypoints:String::new(),selected_action:None,preview:None,rebind:None,plan_revision:None,batch_binding:None,error:None,instant:None,seek:String::new(),step_seconds:"3600".into(),dynamic_needs_rescan:false,dynamic:None,static_result:None}}}
#[derive(Debug,Clone)]
struct Proposal{base_revision:u32,book_sha:String,source_sha:String,draft_sha:String,record:MotionScenarioRecord}
#[derive(Debug,Clone,serde::Serialize)]
struct Finding{
    second:i64,a:Uuid,b:Uuid,a_name:String,b_name:String,task_a:String,task_b:String,basis:eng_constraints::SpatialBasis,overlap_m3:Decimal,location_mm:[Decimal;3],
}
#[derive(Debug,Clone,serde::Serialize)]
struct Clearance{a_name:String,b_name:String,basis:eng_constraints::SpatialBasis,clearance_mm:Decimal}
#[derive(Debug,Clone,serde::Serialize)]
struct Scan{signature:String,frames:usize,pairs:usize,findings:Vec<Finding>,truncated:bool,sampled:bool,unknown_pairs:usize,nearest:Option<Clearance>,interval_seconds:Option<i64>,#[serde(skip_serializing_if="Option::is_none")]sweep:Option<sweep::SweepScan>}
fn sha<T:serde::Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(v).expect("serializable scenario"))}
fn scene_sha(es:&[EngineeringEntity])->String{
    let mut list=es.iter().map(|e|(e.id,eng_bundle::model_geometry_sha256(e),eng_constraints::valid_spatial_source(e))).collect::<Vec<_>>();list.sort();
    let mut turns=es.iter().filter_map(|e|e.property_overrides.get("assembly.scene_quarter_turns").map(|v|(e.id,v))).collect::<Vec<_>>();turns.sort();
    if turns.is_empty(){sha(&list)}else{sha(&(&list,&turns))}
}
fn record(s:MotionScenario)->MotionScenarioRecord{MotionScenarioRecord{sha256:sha(&s),scenario:s}}
fn task<'a>(s:&'a MotionScenario,key:&str)->Result<&'a ImportedMotionTask,String>{s.import.tasks.iter().find(|t|t.key==key).ok_or("活动唯一ID不存在".into())}
fn bounds(s:&MotionScenario)->(i64,i64){(s.import.tasks.iter().map(|t|t.start_second).min().unwrap_or(0),s.import.tasks.iter().map(|t|t.finish_second).max().unwrap_or(0))}
fn point_nm(p:FixedPoint3D)->[i128;3]{[p.x.as_nm(),p.y.as_nm(),p.z.as_nm()]}
fn point_from(v:[i128;3])->FixedPoint3D{FixedPoint3D{x:FixedLength::from_nm(v[0]),y:FixedLength::from_nm(v[1]),z:FixedLength::from_nm(v[2])}}
fn point_text(p:FixedPoint3D)->String{format!("({}, {}, {}) mm",p.x.to_decimal_mm(),p.y.to_decimal_mm(),p.z.to_decimal_mm())}
fn path_parse(raw:&str)->Result<Vec<MotionWaypoint>,String>{
    let mut points=vec![];
    for line in raw.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split(',').map(str::trim).collect();
        if fields.len()!=4{return Err("每行路径点：时间百分比,X毫米,Y毫米,Z毫米".into())}
        let dec=|s:&str|s.parse::<Decimal>().map_err(|_|format!("无效十进制数：{s}"));
        let ppm=dec(fields[0])?*dec!(10000);
        use rust_decimal::prelude::ToPrimitive;
        if ppm.fract()!=Decimal::ZERO||ppm<Decimal::ZERO||ppm>dec!(1000000){return Err("百分比0–100，最多4位小数".into())}
        let mut xyz=[0i128;3];for i in 0..3{
            let d=dec(fields[i+1])?;
            if !(-dec!(10000000000)..=dec!(10000000000)).contains(&d){return Err("路径坐标超限".into())}
            let nm=d*dec!(1000000);if nm.fract()!=Decimal::ZERO{return Err("坐标必须可精确表示为整数纳米".into())}
            xyz[i]=nm.to_i128().ok_or("坐标溢出")?;
        }
        points.push(MotionWaypoint{progress_ppm:ppm.to_u32().unwrap(),origin:point_from(xyz)});
    }
    validate_path(&points)?;Ok(points)
}
/// Import errors can carry a source task code before a known diagnostic.
/// Keep the code opaque; translate only the app-owned suffix.
fn external_error_ui(ctx:&egui::Context,s:&str)->String{
    let translated=crate::localize::tr_message(ctx,s);
    if translated!=s||!crate::localize::english(ctx){return translated;}
    if let Some((code,reason))=s.rsplit_once(": "){let v=crate::localize::tr_message(ctx,reason);if v!=reason{return format!("{code}: {v}");}}
    translated
}
fn waypoint_boxes(ui:&mut Ui,raw:&mut String){
    let mut rows=raw.lines().map(|line|{
        let cells=line.split(',').map(str::trim).collect::<Vec<_>>();
        std::array::from_fn::<String,4,_>(|i|cells.get(i).copied().unwrap_or("").into())
    }).collect::<Vec<_>>();
    let mut changed=false;let mut remove=None;
    ui.horizontal(|ui|{ui.spacing_mut().item_spacing.x=3.;let w=((ui.available_width()-44.)/4.).max(25.);for label in ["时刻 %","X mm","Y mm","Z mm"]{ui.add_sized([w,17.],egui::Label::new(crate::localize::tr(ui.ctx(),label)));}});
    for (i,row) in rows.iter_mut().enumerate(){ui.horizontal(|ui|{
        ui.spacing_mut().item_spacing.x=3.;let w=((ui.available_width()-44.)/4.).max(25.);
        for v in row.iter_mut(){changed|=ui.add_sized([w,20.],egui::TextEdit::singleline(v).desired_width((w-10.).max(10.))).changed();}
        if crate::icons::action_button_target(ui,SwIcon::Trash,"删除路径点",&format!("#{}",i+1),"×",true,false).clicked(){remove=Some(i);}
    });}
    if let Some(i)=remove{rows.remove(i);changed=true;}
    if crate::icons::action_button(ui,crate::icons::SwIcon::InsertComponent,"添加路径点",true,false).clicked()&&rows.len()<64{rows.push(std::array::from_fn(|_|String::new()));changed=true;}
    if changed{*raw=rows.iter().map(|r|r.join(",")).collect::<Vec<_>>().join("\n");}
}
fn validate_path(points:&[MotionWaypoint])->Result<(),String>{
    if points.len()<2||points.len()>64||points.first().unwrap().progress_ppm!=0||points.last().unwrap().progress_ppm!=1_000_000||points.windows(2).any(|p|p[0].progress_ppm>=p[1].progress_ppm)||points.iter().flat_map(|p|point_nm(p.origin)).any(|v|!(-10_000_000_000_000_000..=10_000_000_000_000_000).contains(&v)){return Err("路径须2–64点，首0%、末100%，时间严格递增，坐标有限".into())}Ok(())
}
fn path_at(points:&[MotionWaypoint],start:i64,end:i64,t:i64)->Result<FixedPoint3D,String>{
    validate_path(points)?;if end<=start{return Err("移动活动必须有正时间跨度".into())}
    if t<=start{return Ok(points[0].origin)}if t>=end{return Ok(points.last().unwrap().origin)}
    let d=i128::from(end-start);let q=i128::from(t-start)*1_000_000;
    let seg=points.windows(2).find(|p|q<=i128::from(p[1].progress_ppm)*d).ok_or("路径时间区间无效")?;
    let n=q-i128::from(seg[0].progress_ppm)*d;let den=i128::from(seg[1].progress_ppm-seg[0].progress_ppm)*d;
    let a=point_nm(seg[0].origin);let b=point_nm(seg[1].origin);
    // Exact integer nanometre interpolation, truncation < 1 nm.
    Ok(point_from(std::array::from_fn(|i|a[i]+(b[i]-a[i])*n/den)))
}
fn verify(s:&MotionScenario,es:&[EngineeringEntity])->Result<(),String>{
    if s.import.tasks.is_empty()||s.import.tasks.len()>4096||s.actions.len()>512||es.len()>512||s.scene_sha256!=scene_sha(es)||(!s.scene_members.is_empty()&&s.scene_members!=rebind::members(es)){return Err("场景来源/数量变化，须重新复核链接；不自动使用过期位置".into())}
    let mut ids=BTreeSet::new();let mut actions=BTreeSet::new();let mut task_ids=BTreeSet::new();
    if s.import.tasks.iter().any(|t|t.key.is_empty()||t.finish_second<t.start_second||!task_ids.insert(&t.key)){return Err("外部活动ID/日期异常".into())}
    if es.iter().any(|e|!ids.insert(e.id)||!eng_constraints::valid_spatial_source(e)){return Err("模型ID重复、几何陈旧或源不合法".into())}
    let by_id:BTreeMap<_,_>=es.iter().map(|e|(e.id,e)).collect();let mut per_target=BTreeMap::<Uuid,Vec<(&ImportedMotionAction,&ImportedMotionTask)>>::new();
    for a in &s.actions{
        let e=by_id.get(&a.target_id).ok_or("动作源构件/实例已不存在")?;
        if a.plan_id!=s.import.id||a.id.is_nil()||!actions.insert(a.id)||a.target_geometry_sha256!=eng_bundle::model_geometry_sha256(e){return Err("动作重复或源/计划版本不匹配".into())}
        let t=task(s,&a.task_key)?;
        if let ImportedMotionKind::TranslatePath{waypoints}=&a.kind{validate_path(waypoints)?;if t.finish_second<=t.start_second{return Err("零工期里程碑不能设置移动".into())}
            let dims=[e.dims.length.as_nm(),e.dims.width.as_nm(),e.dims.height.as_nm()];
            for w in waypoints{let p=point_nm(w.origin);if (0..3).any(|i|p[i].checked_add(dims[i]).is_none_or(|v|v>10_000_000_000_000_000)){return Err("移动实体在路径端点的完整外包几何超出验证范围".into())}}}
        per_target.entry(a.target_id).or_default().push((a,t));
    }
    for (id,mut entries) in per_target{
        entries.sort_by_key(|(_,t)|(t.start_second,t.finish_second));let mut prior:Option<(i64,FixedPoint3D)>=None;let mut removed=false;
        for (a,t) in entries{
            if removed{return Err("拆除为终止动作；拆除后不得追加动作".into());}
            if matches!(a.kind,ImportedMotionKind::RemoveAtFinish){
                if prior.is_some_and(|(finish,_)|t.start_second<finish||t.finish_second<=finish){return Err("拆除活动与前一动作时间重叠".into());}
                removed=true;continue;
            }
            let (start,end)=match &a.kind{ImportedMotionKind::InstallAtFinish=>(by_id[&id].origin,by_id[&id].origin),ImportedMotionKind::TranslatePath{waypoints}=>(waypoints[0].origin,waypoints.last().unwrap().origin),ImportedMotionKind::RemoveAtFinish=>unreachable!()};
            if let Some((finish,end_pos))=prior{
                if t.start_second<finish||start!=end_pos||matches!(a.kind,ImportedMotionKind::InstallAtFinish){return Err("同一目标的动作时间重叠、重复安装或路径断开；不自动调计划".into())}
            }
            prior=Some((t.finish_second,end));
        }
    }
    Ok(())
}
fn pose_scene(s:&MotionScenario,es:&[EngineeringEntity],t:i64)->Result<Vec<EngineeringEntity>,String>{
    verify(s,es)?;
    let mut scene=vec![];
    for e in es{
        let mut actions=s.actions.iter().filter(|a|a.target_id==e.id).map(|a|Ok((a,task(s,&a.task_key)?))).collect::<Result<Vec<_>,String>>()?;
        if actions.is_empty(){scene.push(e.clone());continue}
        actions.sort_by_key(|(_,t)|(t.start_second,t.finish_second));
        let mut pose=matches!(actions[0].0.kind,ImportedMotionKind::RemoveAtFinish).then_some(e.origin);
        for (a,at) in actions{
            if t<at.start_second{break}
            match &a.kind{
                ImportedMotionKind::InstallAtFinish=>if t>=at.finish_second{pose=Some(e.origin)},
                ImportedMotionKind::RemoveAtFinish=>if t>=at.finish_second{pose=None},
                ImportedMotionKind::TranslatePath{waypoints}=>{pose=Some(path_at(waypoints,at.start_second,at.finish_second,t)?);}
            }
        }
        if let Some(p)=pose{let mut e=e.clone();e.origin=p;scene.push(e);}
    }
    Ok(scene)
}
fn collision_at(es:&[EngineeringEntity],s:Option<&MotionScenario>,t:i64,linked_only:bool)->(Vec<Finding>,usize,usize,Option<Clearance>){
    let task_for=|id|s.map(|s|s.actions.iter().filter(|a|a.target_id==id).filter_map(|a|task(s,&a.task_key).ok()).filter(|a|a.start_second<=t&&t<=a.finish_second).map(|a|a.code.clone()).collect::<Vec<_>>().join(";")).unwrap_or_default();
    let mut out=vec![];let mut pairs=0;let mut unknown=0;let mut nearest:Option<Clearance>=None;
    for i in 0..es.len(){for j in i+1..es.len(){
        let a=&es[i];let b=&es[j];
        if linked_only&&s.is_some_and(|s|!s.actions.iter().any(|v|v.target_id==a.id||v.target_id==b.id)){continue}
        pairs+=1;let p=eng_constraints::spatial_pair(a,b);
        if p.basis==eng_constraints::SpatialBasis::BoundsOnly{unknown+=1;}
        if nearest.as_ref().is_none_or(|n|p.clearance_mm<n.clearance_mm){nearest=Some(Clearance{a_name:a.name.clone(),b_name:b.name.clone(),basis:p.basis,clearance_mm:p.clearance_mm});}
        if p.overlap_volume_m3<=Decimal::ZERO{continue}
        let Some(bb)=a.bbox().intersection(&b.bbox())else{continue};
        let location_mm=std::array::from_fn(|k|FixedLength::from_nm((point_nm(bb.min)[k]+point_nm(bb.max)[k])/2).to_decimal_mm());
        out.push(Finding{second:t,a:a.id,b:b.id,a_name:a.name.clone(),b_name:b.name.clone(),task_a:task_for(a.id),task_b:task_for(b.id),basis:p.basis,overlap_m3:p.overlap_volume_m3,location_mm});
    }}
    (out,pairs,unknown,nearest)
}
fn parse_step(raw:&str)->Result<i64,String>{
    let step=raw.parse::<i64>().map_err(|_|"采样步长须整数秒")?;
    if !(1..=86400*30).contains(&step){return Err("采样步长须1秒–30天".into())}
    Ok(step)
}
fn scan(s:&MotionScenario,es:&[EngineeringEntity],interval:i64)->Result<Scan,String>{
    verify(s,es)?;if s.actions.is_empty(){return Err("先链接活动并设置动作".into())}
    if !(1..=86400*30).contains(&interval){return Err("采样步长须1秒–30天".into())}
    let (a,b)=bounds(s);if (b-a)/interval>2048{return Err("采样超过2048时点，请提高步长/缩小计划范围".into())}
    let mut ticks=BTreeSet::new();let mut t=a;while t<b{ticks.insert(t);t+=interval}ticks.insert(b);
    for action in &s.actions{let t=task(s,&action.task_key)?;ticks.insert(t.start_second);ticks.insert(t.finish_second);if matches!(action.kind,ImportedMotionKind::RemoveAtFinish){ticks.insert(t.finish_second-1);}if let ImportedMotionKind::TranslatePath{waypoints}=&action.kind{for w in waypoints{ticks.insert(t.start_second+((t.finish_second-t.start_second)*i64::from(w.progress_ppm))/1_000_000);}}}
    if ticks.len()>2048||ticks.len().saturating_mul(es.len().saturating_mul(es.len().saturating_sub(1))/2)>500_000{return Err("动态采样或实体配对超出本阶段预算".into())}
    let mut result=Scan{signature:sha(s),frames:0,pairs:0,findings:vec![],truncated:false,sampled:true,unknown_pairs:0,nearest:None,interval_seconds:Some(interval),sweep:None};
    for t in ticks{
        let posed=pose_scene(s,es,t)?;let (mut found,n,u,near)=collision_at(&posed,Some(s),t,true);result.frames+=1;result.pairs+=n;result.unknown_pairs+=u;
        if let Some(near)=near{if result.nearest.as_ref().is_none_or(|n|near.clearance_mm<n.clearance_mm){result.nearest=Some(near);}}
        let remaining=1000usize.saturating_sub(result.findings.len());if found.len()>remaining{found.truncate(remaining);result.truncated=true;}result.findings.extend(found);
    }
    result.sweep=Some(sweep::run(s,es)?);
    Ok(result)
}
impl ExternalUi{
    fn draft_sha(&self)->String{sha(&(&self.path,self.space,&self.selected_task,self.target,self.action_mode,&self.waypoints,self.selected_action,&self.rebind,&self.plan_revision,&self.batch_binding))}
    pub(crate) fn restore(&mut self,doc:&eng_bundle::ProjectDocument){
        if let Some(r)=&doc.imported_motion.current{self.space=r.scenario.space;self.instant=Some(bounds(&r.scenario).0);}
        else if !doc.activity_schedule.is_empty(){self.mode=false;}
    }
}
impl EngCraftDesktopApp{
    pub(crate) fn external_mode(&self)->bool{self.active_module==ModuleId::Motion4D&&self.motion4d_state.external.mode&&!self.motion4d_state.activities.mode}
    fn motion_source(&self,space:MotionSpace)->Result<Vec<EngineeringEntity>,String>{match space{MotionSpace::Design=>Ok(self.doc.entities.clone()),MotionSpace::Assembly=>self.instance_scene_for_motion()}}
    fn imported_preview_valid(&self)->bool{
        let u=&self.motion4d_state.external;u.rebind.as_ref().is_none_or(|d|self.rebind_current(d))&&u.plan_revision.as_ref().is_none_or(|d|self.plan_revision_current(d))&&u.batch_binding.as_ref().is_none_or(|d|self.batch_binding_current(d))&&u.preview.as_ref().is_some_and(|p|p.base_revision==self.doc.revision&&p.book_sha==sha(&self.doc.imported_motion)&&p.draft_sha==u.draft_sha()&&p.record.sha256==sha(&p.record.scenario)&&self.motion_source(p.record.scenario.space).is_ok_and(|es|scene_sha(&es)==p.source_sha&&verify(&p.record.scenario,&es).is_ok()))
    }
    pub(crate) fn external_pending(&self)->bool{self.motion4d_state.external.preview.is_some()||self.motion4d_state.external.rebind.is_some()||self.motion4d_state.external.plan_revision.is_some()||self.motion4d_state.external.batch_binding.is_some()}
    fn motion_record(&self)->Option<&MotionScenarioRecord>{
        let b=&self.doc.imported_motion;let r=b.current.as_ref()?;
        if !rebind::book_integrity(b){return None}
        let es=self.motion_source(r.scenario.space).ok()?;verify(&r.scenario,&es).ok()?;Some(r)
    }
    fn motion_display(&self)->Option<&MotionScenarioRecord>{if self.imported_preview_valid(){self.motion4d_state.external.preview.as_ref().map(|p|&p.record)}else{self.motion_record()}}
    fn motion_time(&self,s:&MotionScenario)->i64{let (a,b)=bounds(s);self.motion4d_state.external.instant.unwrap_or(a).clamp(a.saturating_sub(1),b)}
    fn make_motion_preview(&mut self,mut s:MotionScenario)->Result<(),String>{
        if self.cad_active(){return Err("先提交或取消CAD草稿".into())}
        let es=self.motion_source(s.space)?;verify(&s,&es)?;
        if s.scene_members.is_empty(){s.scene_members=rebind::members(&es);}
        let p=Proposal{base_revision:self.doc.revision,book_sha:sha(&self.doc.imported_motion),source_sha:scene_sha(&es),draft_sha:self.motion4d_state.external.draft_sha(),record:record(s)};
        let t=bounds(&p.record.scenario).0;self.motion4d_state.external.preview=Some(p);self.motion4d_state.external.error=None;self.motion4d_state.external.instant=Some(t);self.playing_4d=false;self.vp.fit_next=true;Ok(())
    }
    fn preview_import_file(&mut self)->Result<(),String>{
        if self.external_pending(){return Err("先确认或取消当前4D候选".into())}
        let u=&self.motion4d_state.external;let p=Path::new(u.path.trim());
        let name=p.file_name().and_then(|v|v.to_str()).ok_or("请输入本地计划文件路径")?;
        let f=std::fs::File::open(p).map_err(|e|format!("无法打开计划文件：{e}"))?;let mut bytes=Vec::new();f.take((SIZE_LIMIT+1) as u64).read_to_end(&mut bytes).map_err(|e|format!("计划读取失败：{e}"))?;
        let imported=import(name,&bytes)?;let space=u.space;let es=self.motion_source(space)?;
        if self.doc.imported_motion.current.is_some(){return self.begin_plan_revision(imported,space,&es);}
        self.make_motion_preview(MotionScenario{import:imported,space,actions:vec![],scene_sha256:scene_sha(&es),scene_members:vec![],rebind_review:None,plan_revision_review:None})
    }
    fn preview_motion_action(&mut self,delete:bool)->Result<(),String>{
        if self.external_pending(){return Err("先确认或取消当前4D候选".into())}
        let r=self.motion_record().ok_or("先提交有效外部计划；模型变更需重新导入/复核")?;
        let mut s=r.scenario.clone();s.rebind_review=None;s.plan_revision_review=None;let u=&self.motion4d_state.external;
        if delete{let id=u.selected_action.ok_or("请选择已有动作")?;s.actions.retain(|a|a.id!=id);}
        else{
            let id=u.target.ok_or("请选择模型构件或实例")?;
            let key=u.selected_task.clone().ok_or("请选择外部任务")?;
            let es=self.motion_source(s.space)?;let e=es.iter().find(|e|e.id==id).ok_or("目标不存在")?;
            let kind=match u.action_mode{ActionMode::Move=>ImportedMotionKind::TranslatePath{waypoints:path_parse(&u.waypoints)?},ActionMode::Install=>ImportedMotionKind::InstallAtFinish,ActionMode::Remove=>ImportedMotionKind::RemoveAtFinish};
            let aid=u.selected_action.unwrap_or_else(Uuid::new_v4);s.actions.retain(|a|a.id!=aid);
            s.actions.push(ImportedMotionAction{id:aid,plan_id:s.import.id,task_key:key,target_id:id,target_geometry_sha256:eng_bundle::model_geometry_sha256(e),kind});
        }
        self.make_motion_preview(s)
    }
    fn commit_motion(&mut self)->Result<(),String>{
        if !self.imported_preview_valid(){return Err("预览输入、工程/源版本已变化；重新预览".into())}
        let mut next=self.doc.imported_motion.clone();if next.history.len()>=256{return Err("场景档案达256版，不覆盖旧记录".into())}
        let p=self.motion4d_state.external.preview.as_ref().unwrap().clone();let r=p.record;let new_import=next.current.as_ref().is_none_or(|old|old.scenario.import.id!=r.scenario.import.id);
        if let Some(old)=next.current.take(){next.history.push(old)}next.current=Some(r);next.revision=next.revision.checked_add(1).ok_or("场景修订溢出")?;
        if serde_json::to_vec(&next).map_err(|e|e.to_string())?.len()>32*1024*1024{return Err("4D历史档案超过32MiB；未覆盖旧记录".into())}
        self.doc.revision=self.doc.revision.checked_add(1).ok_or("工程修订溢出")?;self.doc.imported_motion=next;self.doc.updated_at=Utc::now();self.mark_motion_evidence_review();
        let u=&mut self.motion4d_state.external;u.preview=None;u.rebind=None;u.plan_revision=None;u.batch_binding=None;u.dynamic_needs_rescan=false;u.dynamic=None;u.static_result=None;u.selected_action=None;if new_import{u.selected_task=None;u.target=None;u.waypoints.clear();u.action_mode=ActionMode::Move;}u.error=None;self.playing_4d=false;self.sidebar.pages[6]=if new_import{1}else{2};Ok(())
    }
    pub(crate) fn imported_tick(&mut self){
        if let Some(s)=self.motion_display().map(|r|&r.scenario){let (_,b)=bounds(s);let t=self.motion_time(s);let step=match parse_step(&self.motion4d_state.external.step_seconds){Ok(v)=>v,Err(e)=>{self.playing_4d=false;self.external_error(Err(e));return;}};
            let next=t.saturating_add(step).min(b);self.motion4d_state.external.instant=Some(next);if next>=b{self.playing_4d=false}
        }else{self.playing_4d=false;}
    }
    pub(crate) fn motion_overlays(&self)->(Vec<Vec<FixedPoint3D>>,Vec<FixedPoint3D>,Vec<FixedPoint3D>){
        if !self.external_mode(){return (vec![],vec![],vec![])}
        let Some(r)=self.motion_display()else{return (vec![],vec![],vec![])};let s=&r.scenario;let t=self.motion_time(s);
        let paths=s.actions.iter().filter_map(|a|match &a.kind{ImportedMotionKind::TranslatePath{waypoints}=>Some(waypoints.iter().map(|p|p.origin).collect()),_=>None}).collect();
        let sources=self.motion_source(s.space).unwrap_or_default();
        let es=pose_scene(s,&sources,t).unwrap_or_default();
        // Camera fit only: include whole body extents over waypoint bounds,
        // never use this as a collision volume.
        let mut fit=vec![];
        if self.vp.fit_next{for action in &s.actions{
            if let ImportedMotionKind::TranslatePath{waypoints}=&action.kind{
                if let Some(e)=sources.iter().find(|e|e.id==action.target_id){
                    let dims=[e.dims.length.as_nm(),e.dims.width.as_nm(),e.dims.height.as_nm()];
                    let lo:[i128;3]=std::array::from_fn(|i|waypoints.iter().map(|w|point_nm(w.origin)[i]).min().unwrap_or(0));
                    let hi:[i128;3]=std::array::from_fn(|i|waypoints.iter().map(|w|point_nm(w.origin)[i]).max().unwrap_or(0)+dims[i]);
                    for x in [lo[0],hi[0]]{for y in [lo[1],hi[1]]{for z in [lo[2],hi[2]]{fit.push(point_from([x,y,z]));}}}
                }
            }
        }}

        let findings=if let Some(scan)=self.motion4d_state.external.static_result.as_ref().filter(|v|v.signature==sha(&(s,t))){scan.findings.clone()}else if es.len()<=128{collision_at(&es,Some(s),t,true).0}else{vec![]};
        let markers=findings.iter().filter_map(|f|Some(FixedPoint3D{x:FixedLength::from_decimal_mm(f.location_mm[0]).ok()?,y:FixedLength::from_decimal_mm(f.location_mm[1]).ok()?,z:FixedLength::from_decimal_mm(f.location_mm[2]).ok()?})).collect();
        (paths,markers,fit)
    }
    pub(crate) fn external_scene(&self)->Option<Vec<EngineeringEntity>>{
        if !self.external_mode(){return None}
        let Some(r)=self.motion_display()else{
            if self.doc.imported_motion.current.is_some(){return Some(vec![])}
            let mut es=self.motion_source(self.motion4d_state.external.space).unwrap_or_default();let sig=scene_sha(&es);
            if let Some(scan)=self.motion4d_state.external.static_result.as_ref().filter(|v|v.signature==sig){
                for e in &mut es{if scan.findings.iter().any(|f|f.a==e.id||f.b==e.id){e.color_hex="#dc2626".into();}}
            }return Some(es)
        };
        let s=&r.scenario;let Ok(es)=self.motion_source(s.space)else{return Some(vec![])};let t=self.motion_time(s);let Ok(mut posed)=pose_scene(s,&es,t)else{return Some(vec![])};
        // Actual current geometry interference marks, not a fictional cloud plot.
        let findings=if let Some(scan)=self.motion4d_state.external.static_result.as_ref().filter(|v|v.signature==sha(&(s,t))){scan.findings.clone()}else if posed.len()<=128{collision_at(&posed,Some(s),t,true).0}else{vec![]};
        for e in &mut posed{if findings.iter().any(|f|f.a==e.id||f.b==e.id){e.color_hex="#dc2626".into();}}
        Some(posed)
    }
    /// The one current-evidence predicate shared by UI, audit, completion and release.
    fn current_dynamic_scan(&self)->Result<&Scan,String>{
        let u=&self.motion4d_state.external;
        let step=parse_step(&u.step_seconds)?;
        if self.external_pending(){return Err("4D场景尚未确认".into())}
        let r=self.motion_record().ok_or("须有有效导入计划与场景")?;
        let scan=u.dynamic.as_ref().ok_or("先运行当前场景动态采样检查；不能证明连续路径安全")?;
        if u.dynamic_needs_rescan||scan.signature!=sha(&r.scenario)||scan.interval_seconds!=Some(step){
            return Err("动态采样证据已过期；须按当前步长重新扫描".into())
        }
        Ok(scan)
    }
    pub(crate) fn mark_motion_evidence_review(&mut self){
        if self.doc.imported_motion.is_empty(){return}
        for i in [6,9]{
            if self.doc.workflow.steps[i]!=eng_bundle::StepStatus::Skipped{
                self.doc.workflow.steps[i]=eng_bundle::StepStatus::Pending;
                self.doc.workflow.needs_review[i]=true;
            }
        }
    }
    fn edit_motion_step(&mut self,old:&str){
        let now=&self.motion4d_state.external.step_seconds;
        if old!=now{
            self.motion4d_state.external.dynamic_needs_rescan=true;
            self.playing_4d=false;
            self.mark_motion_evidence_review();
        }
    }
    pub(crate) fn external_audit_evidence(&self)->serde_json::Value{
        let u=&self.motion4d_state.external;
        if let Some(r)=self.motion_record(){
            let sig=sha(&r.scenario);let t=self.motion_time(&r.scenario);
            let validity=self.current_dynamic_scan();
            let dynamic=validity.as_ref().ok().copied();
            let historical=if dynamic.is_none(){u.dynamic.as_ref()}else{None};
            let requested=parse_step(&u.step_seconds).ok();
            let static_result=u.static_result.as_ref().filter(|s|s.signature==sha(&(&r.scenario,t)));
            let mut evidence=serde_json::json!({"state":"imported_scenario","scenario_sha256":r.sha256,"source_hash":sig,"actions":r.scenario.actions.len(),"removal_actions":r.scenario.actions.iter().filter(|a|matches!(a.kind,ImportedMotionKind::RemoveAtFinish)).count(),"source_tasks":r.scenario.import.tasks.len(),"scene_members":if r.scenario.scene_members.is_empty(){None}else{Some(r.scenario.scene_members.len())},"rebind_review":r.scenario.rebind_review,"time_bounds":bounds(&r.scenario),"current_time":t,"requested_interval_seconds":requested,"dynamic_evidence_status":if dynamic.is_some(){"CURRENT"}else if historical.is_some(){"STALE"}else{"NOT_RUN"},"dynamic_evidence_issue":validity.err(),"dynamic_sample_scan":dynamic,"historical_dynamic_sample_scan":historical,"static_snapshot":static_result,"scope":"Sampled times and separate bounded translation sweep; not general continuous geometry or safety certification"});if let Some(review)=&r.scenario.plan_revision_review{evidence["plan_revision_review"]=serde_json::to_value(review).expect("serializable plan revision");}evidence
        }else if !self.doc.imported_motion.is_empty(){serde_json::json!({"state":"stale_or_invalid_import","requested_interval_seconds":parse_step(&u.step_seconds).ok(),"dynamic_evidence_status":if u.dynamic.is_some(){"STALE"}else{"NOT_RUN"},"dynamic_sample_scan":null,"historical_dynamic_sample_scan":u.dynamic,"scope":"No valid current scenario"})}
        else{
            let scene=self.motion_source(u.space).ok();let current=scene.as_ref().map(|es|scene_sha(es));
            let static_result=u.static_result.as_ref().filter(|s|current.as_ref().is_some_and(|v|v==&s.signature));
            serde_json::json!({"state":"no_import","static_snapshot":static_result,"scope":"Static snapshot only; no dynamic construction path evidence"})
        }
    }
    pub(crate) fn external_completion_check(&self)->Result<(),String>{
        if self.external_pending(){return Err("4D场景尚未确认".into())}
        let r=self.motion_record().ok_or("须有有效导入计划与场景")?;
        if r.scenario.actions.is_empty(){return Err("尚未配置施工动作".into())}
        let scan=self.current_dynamic_scan()?;
        if !scan.findings.is_empty()||scan.unknown_pairs>0||scan.truncated{return Err("采样存在碰撞、未证实几何或截断，须复核后再完成".into())}
        if scan.sweep.as_ref().is_none_or(|v|v.needs_review()){return Err("连续分段存在重叠、待核候选或截断".into())}
        Ok(())
    }
    pub(crate) fn external_review_issues(&self)->Vec<String>{
        if self.doc.imported_motion.is_empty(){return vec![]}
        if let Some(r)=self.motion_record(){
            let mut out=vec![];
            if r.scenario.actions.is_empty(){out.push("外部4D场景尚无施工动作".into());}
            if let Ok(scan)=self.current_dynamic_scan(){
                if !scan.findings.is_empty()||scan.unknown_pairs>0||scan.truncated||scan.sweep.as_ref().is_none_or(|v|v.needs_review()){out.push(format!("4D采样 {} 条重叠/候选、{} 未证实几何对；非连续安全证明",scan.findings.len(),scan.unknown_pairs));if scan.sweep.as_ref().is_none_or(|v|v.needs_review()){out.push("连续分段存在重叠、待核候选或截断".into());}}
            }else if let Err(e)=self.current_dynamic_scan(){out.push(e);}
            out
        }else{vec!["外部4D场景来源过期或档案异常".into()]}
    }
    pub(crate) fn external_static(&mut self)->Result<(),String>{
        if self.motion4d_state.external.rebind.is_some()||self.motion4d_state.external.plan_revision.is_some()||self.motion4d_state.external.batch_binding.is_some(){return Err("4D场景尚未确认".into())}
        self.motion4d_state.external.collision_tab=true;self.motion4d_state.external.dynamic_tab=false;self.sidebar.pages[6]=4;
        let (es,sig,t,scenario)=if let Some(r)=self.motion_display(){
            let s=r.scenario.clone();let t=self.motion_time(&s);let es=pose_scene(&s,&self.motion_source(s.space)?,t)?;(es,sha(&(&s,t)),t,Some(s))
        }else if self.doc.imported_motion.current.is_some(){return Err("当前场景已过期".into())}else{let es=self.motion_source(self.motion4d_state.external.space)?;(es.clone(),scene_sha(&es),0,None)};
        if es.len()>512||es.iter().any(|e|!eng_constraints::valid_spatial_source(e)){return Err("静态场景超限或来源无效".into())}
        let (findings,pairs,unknown_pairs,nearest)=collision_at(&es,scenario.as_ref(),t,false);
        self.motion4d_state.external.static_result=Some(Scan{signature:sig,frames:1,pairs,findings,truncated:false,sampled:false,unknown_pairs,nearest,interval_seconds:None,sweep:None});Ok(())
    }
    fn external_dynamic(&mut self)->Result<(),String>{
        if self.external_pending(){return Err("4D场景尚未确认".into())}
        self.motion4d_state.external.dynamic_needs_rescan=true;
        self.mark_motion_evidence_review();
        let step=parse_step(&self.motion4d_state.external.step_seconds)?;
        let r=self.motion_record().ok_or("先确认有效外部计划和动作")?;
        let result=scan(&r.scenario,&self.motion_source(r.scenario.space)?,step)?;
        self.motion4d_state.external.dynamic=Some(result);
        self.motion4d_state.external.dynamic_needs_rescan=false;
        Ok(())
    }
}
impl EngCraftDesktopApp{
    fn external_error(&mut self,r:Result<(),String>){if let Err(e)=r{self.motion4d_state.external.error=Some(e.clone());self.notify(e,true);}else{self.motion4d_state.external.error=None;}}
    /// One authoritative imported source export, independent of active module.
    /// Dates remain external civil timestamps; scene JSON carries exact action, path,
    /// target UUID/geometry and source provenance. Does not certify collision clearance.
    pub(crate) fn imported_source_files(&self)->Result<Vec<(String,Vec<u8>)>,String>{
        let r=self.motion_record().ok_or("先确认有效外部计划")?;
        let escape=|s:&str|{let v=if s.trim_start().starts_with(['=','+','-','@']){format!("'{s}")}else{s.to_owned()};format!("\"{}\"",v.replace('"',"\"\""))};
        let mut out=String::from("ActivityUID,ActivityCode,Name,WBS,Start,Finish,DateBasis,SourceSHA256,SourceFormat,LinkedActions,SceneSHA256\n");
        for t in &r.scenario.import.tasks{
            out+=&format!("{},{},{},{},{},{},{},{},{},{},{}\n",escape(&t.key),escape(&t.code),escape(&t.name),escape(&t.wbs),clock_label(t.start_second),clock_label(t.finish_second),escape(&r.scenario.import.date_basis),r.scenario.import.source_sha256,escape(&r.scenario.import.format),r.scenario.actions.iter().filter(|a|a.task_key==t.key).count(),r.sha256);
        }
        let state=serde_json::json!({"scope":"Imported source reference; not a reviewed delivery or continuous collision clearance","source_format":r.scenario.import.format,"source_sha256":r.scenario.import.source_sha256,"scene_revision":self.doc.imported_motion.revision,"scene":r,"runtime_evidence":self.external_audit_evidence()});
        Ok(vec![("imported-motion-source-dates.csv".into(),out.into_bytes()),("imported-motion-source-reference.json".into(),serde_json::to_vec_pretty(&state).map_err(|e|e.to_string())?)])
    }
    pub(crate) fn external_export_plan(&mut self){
        if !self.collaboration_pending().is_empty(){self.notify("先确认或取消工作候选，再导出施工来源",true);return;}
        match self.imported_source_files(){
            Ok(files)=>for (name,bytes) in files{self.save_export_file(&name,&bytes);},
            Err(e)=>self.notify(e,true),
        }
    }
    pub(crate) fn external_drawer(&mut self,ui:&mut Ui){
        ui.strong(crate::localize::tr(ui.ctx(),"导入活动时间表（只读）"));
        if let Some(r)=self.motion_display().cloned(){
            let t=self.motion_time(&r.scenario);
            ui.label(crate::localize::tr_message(ui.ctx(),format!("{} · 当前模拟时点 {}",r.scenario.import.format,clock_label(t))));
            egui::ScrollArea::both().id_salt("imported_motion_readonly").show(ui,|ui|{
                egui::Grid::new("imported_motion_dates").striped(true).show(ui,|ui|{
                    for h in ["活动编号 / 名称","WBS","外部开始","外部完成","动作数"]{ui.strong(crate::localize::tr(ui.ctx(),h));}ui.end_row();
                    for task in &r.scenario.import.tasks{
                        ui.label(format!("{} {}",task.code,task.name));ui.label(&task.wbs);ui.label(clock_label(task.start_second));ui.label(clock_label(task.finish_second));ui.label(r.scenario.actions.iter().filter(|a|a.task_key==task.key).count().to_string());ui.end_row();
                    }
                });
            });
        }else{ui.small(crate::localize::tr(ui.ctx(),"导入并确认P6/Project计划后显示源日期；不编辑或重排。"));}
    }
    pub(crate) fn external_ribbon(&mut self,ui:&mut Ui){
        if sw_ribbon_btn(ui,SwIcon::Motion4D,"施工模拟",!self.motion4d_state.external.collision_tab).clicked(){self.motion4d_state.external.collision_tab=false;self.sidebar.pages[6]=0;}
        if sw_ribbon_btn(ui,SwIcon::AssemblyMates,"碰撞检测",self.motion4d_state.external.collision_tab).clicked(){self.motion4d_state.external.collision_tab=true;self.sidebar.pages[6]=3;}
        ui.separator();
        if self.motion4d_state.external.collision_tab{
            if sw_ribbon_btn(ui,SwIcon::StaticClash,"静态检测",!self.motion4d_state.external.dynamic_tab).clicked(){self.motion4d_state.external.dynamic_tab=false;self.sidebar.pages[6]=4;let r=self.external_static();self.external_error(r);}
            if sw_ribbon_btn(ui,SwIcon::DynamicScan,"动态检测",self.motion4d_state.external.dynamic_tab).clicked(){self.motion4d_state.external.dynamic_tab=true;self.sidebar.pages[6]=5;}
        }else{
            if sw_ribbon_btn(ui,if self.playing_4d{SwIcon::Pause}else{SwIcon::Play},if self.playing_4d{"暂停"}else{"播放"},self.playing_4d).clicked(){if self.motion_display().is_some(){self.playing_4d=!self.playing_4d;}}
            if sw_ribbon_btn(ui,SwIcon::StepForward,"后一步",false).clicked(){self.imported_tick();}
        }
    }
    fn motion_timeline(&mut self,ui:&mut Ui,r:&MotionScenarioRecord){
        let s=&r.scenario;let (a,b)=bounds(s);let t=self.motion_time(s);
        ui.strong(format!("{}  ·  {}",crate::localize::tr(ui.ctx(),if self.imported_preview_valid(){"候选场景（未提交）"}else{"已提交场景"}),clock_label(t)));
        ui.small(crate::localize::tr_message(ui.ctx(),format!("开始 {}  /  完工 {}",clock_label(a),clock_label(b))));
        let mut offset=t-a;if ui.add(egui::Slider::new(&mut offset,-1..=(b-a)).text(crate::localize::tr(ui.ctx(),"计划秒偏移"))).changed(){self.motion4d_state.external.instant=Some(a+offset);self.playing_4d=false;}
        ui.horizontal_wrapped(|ui|{
            if crate::icons::action_button(ui,crate::icons::SwIcon::First,"开始前",true,false).clicked(){self.motion4d_state.external.instant=Some(a-1);self.playing_4d=false;}
            if crate::icons::action_button(ui,crate::icons::SwIcon::Play,"开始",true,false).clicked(){self.motion4d_state.external.instant=Some(a);self.playing_4d=false;}
            if crate::icons::action_button(ui,if self.playing_4d{SwIcon::Pause}else{SwIcon::Play},if self.playing_4d{"暂停"}else{"播放"},true,self.playing_4d).clicked(){if t>=b{self.motion4d_state.external.instant=Some(a);}self.playing_4d=!self.playing_4d;}
            if crate::icons::action_button(ui,crate::icons::SwIcon::StepForward,"后一步",true,false).clicked(){self.imported_tick();self.playing_4d=false;}
            if crate::icons::action_button(ui,crate::icons::SwIcon::Last,"结束",true,false).clicked(){self.motion4d_state.external.instant=Some(b);self.playing_4d=false;}
        });
        let mut goto=false;ui.horizontal(|ui|{
            ui.label(crate::localize::tr(ui.ctx(),"定位"));let w=(ui.available_width()-55.).max(60.);ui.add_sized([w,21.],egui::TextEdit::singleline(&mut self.motion4d_state.external.seek).desired_width(w-10.).hint_text(crate::localize::tr(ui.ctx(),"日期 时:分:秒")));goto=crate::icons::action_button(ui,crate::icons::SwIcon::KeyframeDiamond,"跳转",true,false).clicked();
        });
        if goto{match clock(&self.motion4d_state.external.seek){Ok(t) if (a-1..=b).contains(&t)=>{self.motion4d_state.external.instant=Some(t);self.playing_4d=false;},_=>self.motion4d_state.external.error=Some("定位时点格式错误或超出导入计划范围".into())}}
        let old=self.motion4d_state.external.step_seconds.clone();
        ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"播放/采样步长（秒）"));ui.add(egui::TextEdit::singleline(&mut self.motion4d_state.external.step_seconds).desired_width(75.));});
        self.edit_motion_step(&old);
        ui.small(crate::localize::tr(ui.ctx(),"按外部日期回放"));
        if let Ok(es)=self.motion_source(s.space){if let Ok(posed)=pose_scene(s,&es,t){
            for e in posed.iter().filter(|e|s.actions.iter().any(|a|a.target_id==e.id)).take(8){
                ui.label(crate::localize::tr_message(ui.ctx(),format!("{} · 当前原点 {}",e.name,point_text(e.origin))));
            }
            for e in es.iter().filter(|e|s.actions.iter().any(|a|a.target_id==e.id&&matches!(a.kind,ImportedMotionKind::RemoveAtFinish)&&task(s,&a.task_key).is_ok_and(|at|t>=at.finish_second))).take(8){
                ui.horizontal_wrapped(|ui|{ui.label(&e.name);ui.colored_label(SW_MUTED,crate::localize::tr(ui.ctx(),"拆除完工 · 已从施工场景隐藏"));});
            }
        }}
    }
    pub(crate) fn external_panel(&mut self,ui:&mut Ui){
        let nodes=[crate::compact_ui::TreeEntry::new(0,"施工模拟",SwIcon::Motion4D),crate::compact_ui::TreeEntry::new(10,"导入计划",SwIcon::OpenFolder).branch(),crate::compact_ui::TreeEntry::new(1,"动作与路径",SwIcon::MotorActuator).branch(),crate::compact_ui::TreeEntry::new(2,"时间轴",SwIcon::KeyframeDiamond).branch(),crate::compact_ui::TreeEntry::new(3,"碰撞检测",SwIcon::AssemblyMates),crate::compact_ui::TreeEntry::new(4,"静态",SwIcon::ClearanceCheck).branch(),crate::compact_ui::TreeEntry::new(5,"动态",SwIcon::Motion4D).branch()];
        let mut page=self.sidebar.pages[6];crate::compact_ui::tree(ui,"4D",&nodes,&mut page);self.sidebar.pages[6]=page;
        self.motion4d_state.external.collision_tab=matches!(page,3|4|5);self.motion4d_state.external.dynamic_tab=page==5;
        ui.separator();
        let current=self.motion_record().cloned();let displayed=self.motion_display().cloned();let pending=self.external_pending();
        if self.doc.imported_motion.current.is_some()&&current.is_none(){
            ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"场景来源过期/摘要异常。原档案保留，禁止使用旧运动结果；请重新导入/复核。"));
            if !pending&&crate::icons::action_button(ui,crate::icons::SwIcon::Chain,"审阅现有场景重绑",true,false).clicked(){let r=self.begin_scene_rebind();self.external_error(r);}
        }
        if self.motion4d_state.external.batch_binding.is_some(){self.batch_binding_panel(ui);if let Some(e)=&self.motion4d_state.external.error{ui.colored_label(SW_ERR,external_error_ui(ui.ctx(),e));}return;}
        if self.motion4d_state.external.plan_revision.is_some(){self.plan_revision_panel(ui);if let Some(e)=&self.motion4d_state.external.error{ui.colored_label(SW_ERR,external_error_ui(ui.ctx(),e));}return;}
        if self.motion4d_state.external.rebind.is_some(){self.rebind_panel(ui);if let Some(e)=&self.motion4d_state.external.error{ui.colored_label(SW_ERR,external_error_ui(ui.ctx(),e));}return;}
        if self.motion4d_state.external.collision_tab&&current.is_none()&&!pending{ui.horizontal(|ui|{let u=&mut self.motion4d_state.external;ui.selectable_value(&mut u.space,MotionSpace::Design,crate::localize::tr(ui.ctx(),"源设计模型"));ui.selectable_value(&mut u.space,MotionSpace::Assembly,crate::localize::tr(ui.ctx(),"独立装配实例"));});}
        if self.motion4d_state.external.collision_tab{

            if let Some(r)=&displayed{self.motion_timeline(ui,r);}
            if !self.motion4d_state.external.dynamic_tab{
                ui.strong(crate::localize::tr(ui.ctx(),"静态碰撞检测 · 当前时点/模型"));
                ui.small(crate::localize::tr(ui.ctx(),"当前位姿 / 原模型"));
                if crate::icons::action_button(ui,crate::icons::SwIcon::StaticClash,"运行静态碰撞检测",true,false).clicked(){let r=self.external_static();self.external_error(r);}
                let sig=if let Some(r)=&displayed{sha(&(&r.scenario,self.motion_time(&r.scenario)))}else{self.motion_source(self.motion4d_state.external.space).map(|e|scene_sha(&e)).unwrap_or_default()};
                if let Some(scan)=self.motion4d_state.external.static_result.clone(){if scan.signature==sig{self.show_motion_findings(ui,&scan,true);}else{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"静态检测结果已过期，请重新运行。"));}}
            }else{
                ui.strong(crate::localize::tr(ui.ctx(),"动态碰撞检测 · 施工路径"));
                ui.colored_label(SW_MUTED,crate::localize::tr(ui.ctx(),"离散采样与连续分段平移筛查分别报告；非通用连续安全证明"));
                let old=self.motion4d_state.external.step_seconds.clone();
                ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"时间步长（秒）"));ui.add(egui::TextEdit::singleline(&mut self.motion4d_state.external.step_seconds).desired_width(80.));});
                self.edit_motion_step(&old);
                if let Err(e)=parse_step(&self.motion4d_state.external.step_seconds){ui.colored_label(SW_ERR,external_error_ui(ui.ctx(),&e));}
                if crate::icons::action_button(ui,crate::icons::SwIcon::DynamicScan,"运行动态路径碰撞扫描",true,false).clicked(){let r=self.external_dynamic();self.external_error(r);}
                let fresh=self.current_dynamic_scan().is_ok();
                if let Some(scan)=self.motion4d_state.external.dynamic.clone(){
                    if !fresh{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"历史结果（已过期）· 不用于完成、审计通过或当前导出；重新扫描。"));}
                    else{ui.colored_label(SW_OK,crate::localize::tr(ui.ctx(),"当前动态证据（采样及连续分段）"));}
                    self.show_motion_findings(ui,&scan,fresh);
                }
            }
        }else{
            ui.strong(crate::localize::tr(ui.ctx(),"施工模拟"));
            let mut import_clicked=false;
            if matches!(page,0|10){Self::group_box(ui,crate::localize::tr(ui.ctx(),"导入计划"),|ui|{
                ui.horizontal_wrapped(|ui|{let u=&mut self.motion4d_state.external;ui.label(crate::localize::tr(ui.ctx(),"新导入场景空间"));ui.selectable_value(&mut u.space,MotionSpace::Design,crate::localize::tr(ui.ctx(),"源设计模型"));ui.selectable_value(&mut u.space,MotionSpace::Assembly,crate::localize::tr(ui.ctx(),"独立装配实例"));});
                ui.add(egui::TextEdit::singleline(&mut self.motion4d_state.external.path).hint_text(crate::localize::tr(ui.ctx(),"本地 .xer / .xml 完整路径")).desired_width(ui.available_width()));
                ui.small("P6 XER / Project XML · UTF-8");
                if current.is_some(){ui.small(crate::localize::tr(ui.ctx(),"新导入保留旧版"));}
                import_clicked=crate::icons::action_button(ui,crate::icons::SwIcon::OpenFolder,"预览导入计划",true,false).clicked();
            });}
            if import_clicked{let r=self.preview_import_file();self.external_error(r);}
            if let Some(r)=&displayed{
                let s=&r.scenario;
                if page==1{Self::group_box(ui,crate::localize::tr(ui.ctx(),"活动链接"),|ui|{
                    ui.strong(crate::localize::tr_message(ui.ctx(),format!("{} · {} 项明细 · 忽略汇总 {}",s.import.format,s.import.tasks.len(),s.import.ignored_summary_count)));
                    ui.small(crate::localize::tr_message(ui.ctx(),format!("{}  ·  源SHA {}…",s.import.source_name,&s.import.source_sha256[..12])));
                    ui.small(crate::localize::tr(ui.ctx(),if s.import.format=="P6-XER"{"P6计划起止"}else{"Project计划起止"})).on_hover_text(if crate::localize::english(ui.ctx()){s.import.date_basis.as_str()}else if s.import.format=="P6-XER"{"P6 TASK.target_start_date / target_end_date（计划日期）"}else{"Microsoft Project Task.Start / Finish（排定日期）"});
                    let u=&mut self.motion4d_state.external;
                    egui::ComboBox::from_id_salt("imported_tasks").selected_text(u.selected_task.as_ref().and_then(|k|s.import.tasks.iter().find(|t|t.key==*k)).map(|t|format!("{} {}",t.code,t.name)).unwrap_or_else(||crate::localize::tr(ui.ctx(),"选择外部活动").into())).show_ui(ui,|ui|{
                        for t in &s.import.tasks{ui.selectable_value(&mut u.selected_task,Some(t.key.clone()),format!("{} {} · {}",t.code,t.name,t.wbs));}
                    });
                    if let Some(t)=u.selected_task.as_ref().and_then(|key|s.import.tasks.iter().find(|t|t.key==*key)){ui.small(format!("UID {} · WBS {}\n{} → {}",t.key,t.wbs,clock_label(t.start_second),clock_label(t.finish_second)));}
                });
                let es=self.motion_source(s.space).unwrap_or_default();
                let mut edit=false;let mut delete=false;let mut batch=false;
                Self::group_box(ui,crate::localize::tr(ui.ctx(),"模型动作 / 路径 mm"),|ui|{
                    let u=&mut self.motion4d_state.external;
                    ui.small(crate::localize::tr(ui.ctx(),if s.space==MotionSpace::Design{"源设计模型"}else{"独立装配实例"}));
                    batch=crate::icons::action_button(ui,crate::icons::SwIcon::Chain,"新建批量活动绑定",!pending,false).clicked();
                    if crate::icons::action_button(ui,crate::icons::SwIcon::NewDoc,"新建动作",true,false).clicked(){u.selected_action=None;u.waypoints.clear();u.target=None;u.action_mode=ActionMode::Move;}
                    egui::ComboBox::from_id_salt("motion_targets").selected_text(u.target.and_then(|id|es.iter().find(|e|e.id==id)).map(|e|e.name.as_str()).unwrap_or(crate::localize::tr(ui.ctx(),"选择构件/实例"))).show_ui(ui,|ui|for e in &es{ui.selectable_value(&mut u.target,Some(e.id),format!("{} · {:.8}",e.name,e.id.to_string()));});
                    ui.horizontal_wrapped(|ui|{ui.selectable_value(&mut u.action_mode,ActionMode::Move,crate::localize::tr(ui.ctx(),"路径移动"));ui.selectable_value(&mut u.action_mode,ActionMode::Install,crate::localize::tr(ui.ctx(),"安装完工显示"));ui.selectable_value(&mut u.action_mode,ActionMode::Remove,crate::localize::tr(ui.ctx(),"拆除完工隐藏"));});
                    if u.action_mode==ActionMode::Move{
                        ui.small(crate::localize::tr(ui.ctx(),"世界原点 mm"));
                        if let Some(e)=u.target.and_then(|id|es.iter().find(|e|e.id==id)){if crate::icons::action_button(ui,crate::icons::SwIcon::TreeOrigin,"读取模型原点为首末点",true,false).clicked(){let p=e.origin;let xyz=format!("{},{},{}",p.x.to_decimal_mm(),p.y.to_decimal_mm(),p.z.to_decimal_mm());u.waypoints=format!("0,{xyz}\n100,{xyz}");}}
                        waypoint_boxes(ui,&mut u.waypoints);
                    }else{ui.small(crate::localize::tr(ui.ctx(),if u.action_mode==ActionMode::Remove{"保持原位或最后位姿至拆除完工；之后隐藏，不删除源模型"}else{"完工显示"}));}
                    ui.horizontal_wrapped(|ui|{edit=crate::icons::action_button(ui,crate::icons::SwIcon::MotorActuator,"预览动作与路径",!pending,false).clicked();delete=crate::icons::action_button(ui,crate::icons::SwIcon::Trash,"预览删除动作",!pending&&u.selected_action.is_some(),false).clicked();});
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("已配置动作 {}；未链接活动 {}",s.actions.len(),s.import.tasks.iter().filter(|t|!s.actions.iter().any(|a|a.task_key==t.key)).count())));
                    for a in &s.actions{
                        let target=es.iter().find(|v|v.id==a.target_id).map(|e|e.name.as_str()).unwrap_or(crate::localize::tr(ui.ctx(),"目标过期"));
                        let code=task(s,&a.task_key).map(|t|t.code.as_str()).unwrap_or(crate::localize::tr(ui.ctx(),"活动缺失"));
                        if ui.selectable_label(u.selected_action==Some(a.id),format!("{code} → {target} · {}",crate::localize::tr(ui.ctx(),action_label(&a.kind)))).clicked(){
                            u.selected_action=Some(a.id);u.target=Some(a.target_id);u.selected_task=Some(a.task_key.clone());
                            match &a.kind{ImportedMotionKind::RemoveAtFinish=>u.action_mode=ActionMode::Remove,ImportedMotionKind::InstallAtFinish=>u.action_mode=ActionMode::Install,ImportedMotionKind::TranslatePath{waypoints}=>{u.action_mode=ActionMode::Move;u.waypoints=waypoints.iter().map(|w|format!("{},{},{},{}",Decimal::from(w.progress_ppm)/dec!(10000),w.origin.x.to_decimal_mm(),w.origin.y.to_decimal_mm(),w.origin.z.to_decimal_mm())).collect::<Vec<_>>().join("\n");}}
                        }
                    }
                });
                if batch{let r=self.begin_batch_binding();self.external_error(r);}else if edit||delete{let r=self.preview_motion_action(delete);self.external_error(r);}}
                if page==2{Self::group_box(ui,crate::localize::tr(ui.ctx(),"时间轴"),|ui|self.motion_timeline(ui,r));}
            }else{ui.small(crate::localize::tr(ui.ctx(),"未导入计划"));}
            if current.is_some()&&crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"导出已提交4D场景 JSON",self.collaboration_pending().is_empty(),false).clicked(){if let Ok(bytes)=serde_json::to_vec_pretty(&self.doc.imported_motion){self.save_export_file("imported-motion-scenario.json",&bytes);}}
            if self.external_pending(){ui.separator();ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"候选 · 未确认"));
                let valid=self.imported_preview_valid();if !valid{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"预览输入/来源已变，重新预览"));}
                ui.horizontal_wrapped(|ui|{if crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"确认4D场景",valid,false).clicked(){let r=self.commit_motion();self.external_error(r);}if crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消4D预览",true,false).clicked(){self.motion4d_state.external.preview=None;self.playing_4d=false;}});
            }
            ui.collapsing(crate::localize::tr(ui.ctx(),"旧版兼容"),|ui|{if crate::icons::action_button(ui,crate::icons::SwIcon::Previous,"进入旧计划兼容模式",true,false).clicked(){self.motion4d_state.external.mode=false;self.playing_4d=false;self.active_day=None;self.vp.fit_next=true;}});
        }
        if let Some(e)=&self.motion4d_state.external.error{ui.colored_label(SW_ERR,external_error_ui(ui.ctx(),e));}
    }
    fn show_motion_findings(&mut self,ui:&mut Ui,scan:&Scan,fresh:bool){
        if let Some(step)=scan.interval_seconds{ui.label(crate::localize::tr_message(ui.ctx(),format!("本次检测采样间隔 {} 秒，另含活动/路径边界",step)));if self.motion_record().is_some_and(|r|r.scenario.actions.iter().any(|a|matches!(a.kind,ImportedMotionKind::RemoveAtFinish))){ui.small(crate::localize::tr(ui.ctx(),"拆除另含完工前1秒及完工时点；非连续安全证明"));}}
        ui.label(crate::localize::tr_message(ui.ctx(),format!("{} 时点 · {} 对 · {} 冲突/候选 · {} 未证实",scan.frames,scan.pairs,scan.findings.len(),scan.unknown_pairs)));
        if let Some(s)=&scan.sweep{
            ui.separator();ui.strong(crate::localize::tr(ui.ctx(),"连续分段平移筛查"));
            ui.label(format!("{}: {} · {}: {}",crate::localize::tr(ui.ctx(),"分段"),s.intervals,crate::localize::tr(ui.ctx(),"配对"),s.pairs));
            let text=format!("{}: {} · {}: {}",crate::localize::tr(ui.ctx(),"实心盒相交分段"),s.confirmed,crate::localize::tr(ui.ctx(),"待核候选分段"),s.candidates);
            ui.colored_label(if s.needs_review(){SW_ERR}else{SW_OK},text);
            ui.small(crate::localize::tr(ui.ctx(),"仅平移；100 nm数值带，非盒仅包络；时窗为计划起点偏移秒。"));
            for f in s.findings.iter().take(6){ui.colored_label(SW_ERR,format!("{} ↔ {}",f.a_name,f.b_name));ui.small(format!("{} – {} s · {} {} s",f.start_offset_seconds,f.end_offset_seconds,crate::localize::tr(ui.ctx(),"见证时点"),f.witness_offset_seconds));ui.small(crate::localize::tr(ui.ctx(),if f.status=="SOLID_BOX_PENETRATION"{"实心盒相交"}else{"待核包络/数值候选"}));}
            if s.truncated{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"连续分段结果截断，须缩小场景"));}
        }
        if let Some(n)=&scan.nearest{ui.small(crate::localize::tr_message(ui.ctx(),format!("最小净距/下界 {} mm",n.clearance_mm))).on_hover_text(format!("{} ↔ {} · {}",n.a_name,n.b_name,crate::localize::tr(ui.ctx(),n.basis.label())));}
        if scan.truncated{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"结果只保存前1000条，已截断，不表示全部。"));}
        if scan.findings.is_empty(){ui.small(crate::localize::tr(ui.ctx(),if scan.sampled{"本次采样未检出重叠；采样间仍可能发生。"}else{"本时点未检出重叠；不证明连续路径安全。"}));}
        for f in scan.findings.iter().take(40){
            ui.colored_label(SW_ERR,format!("{} ↔ {}",f.a_name,f.b_name));ui.colored_label(SW_ERR,format!("{} {} m³",crate::localize::tr(ui.ctx(),if f.basis==eng_constraints::SpatialBasis::BoundsOnly{"重叠体积上界"}else{"体积相交"}),f.overlap_m3)).on_hover_text(crate::localize::tr(ui.ctx(),f.basis.label()));ui.small(crate::localize::tr(ui.ctx(),f.basis.label()));
            ui.small(crate::localize::tr_message(ui.ctx(),format!("{} · 活动 {} / {} · 交叠外包中心 ({}, {}, {}) mm",if f.second==0{crate::localize::tr(ui.ctx(),"原模型").into()}else{clock_label(f.second)},f.task_a,f.task_b,f.location_mm[0],f.location_mm[1],f.location_mm[2])));
            if fresh&&f.second!=0&&crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"跳转碰撞时点",true,false).clicked(){self.motion4d_state.external.instant=Some(f.second);self.playing_4d=false;}
        }
        if crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"导出碰撞检测 JSON",fresh,false).clicked(){if let Ok(bytes)=serde_json::to_vec_pretty(scan){self.save_export_file(if scan.sampled{"motion-dynamic-sampled.json"}else{"motion-static-snapshot.json"},&bytes);}}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    pub(super) fn fixture()->EngCraftDesktopApp{
        let mut a=EngCraftDesktopApp::blank();let base=seed::build_seed_project().entities[1].clone();
        for (i,x) in [0,2000,6000].into_iter().enumerate(){let mut e=base.clone();e.id=Uuid::new_v4();e.name=["吊装模块 A","固定障碍 B","后续安装 C"][i].into();e.origin=FixedPoint3D::from_mm(x,0,0);e.dims=ExactDimension3D::from_mm(1000,1000,1000);e.category=eng_bim::EntityCategory::BimColumn;e.cylinder=None;e.openings.clear();e.param_bindings=Default::default();e.property_overrides.clear();if let TagClassification::Classified{ref mut pbs,..}=e.classification{pbs.sequence+=i as u32;}
            a.doc.entities.push(e);}
        a.recompute_all();a.switch_module(ModuleId::Motion4D);a
    }
    fn click(a:&mut EngCraftDesktopApp,label:&str){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,2150.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.motion4d_panel(ui));});
        let _=run(a,vec![]);let out=run(a,vec![]);
        let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing control {label}"));
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    fn capture(a:&mut EngCraftDesktopApp,name:&str){
        let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE")else{return};
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);ctx.set_pixels_per_point(1.);
        let render=|a:&mut EngCraftDesktopApp|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,1100.))),..Default::default()},|ctx|{
            a.top_bar(ctx);let audit=a.active_module==ModuleId::Audit;
            egui::SidePanel::left("motion-capture").exact_width(if audit{410.}else{276.}).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|if audit{a.audit_panel(ui)}else{a.motion4d_panel(ui)});});
            egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx,|ui|{
                let items=if audit{a.doc.entities.clone()}else{a.external_scene().unwrap_or_default()};let (paths,markers,fit)=a.motion_overlays();a.vp.motion_paths=paths;a.vp.motion_markers=markers;a.vp.motion_fit_points=fit;
                if !audit{ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"施工模拟 · 当前计算位姿（红色为重叠/候选）"));}
                show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,&items,&a.hidden_ids,&a.transparent_ids,items.len(),None,None,None,None,None,true);
            });
        });
        for _ in 0..10{let _=render(a);}let out=render(a);
        let mesh=ctx.tessellate(out.shapes,out.pixels_per_point);let font=ctx.fonts(|f|f.image());let pixels:Vec<u8>=font.srgba_pixels(None).flat_map(|c|c.to_array()).collect();
        let meshes:Vec<_>=mesh.into_iter().map(|m|{let egui::epaint::Primitive::Mesh(v)=m.primitive else{panic!("capture requires vector mesh");};assert_eq!(v.texture_id,egui::TextureId::Managed(0));let vertices:Vec<_>=v.vertices.iter().map(|v|serde_json::json!([v.pos.x,v.pos.y,v.uv.x,v.uv.y,v.color.to_array()])).collect();serde_json::json!({"clip":[m.clip_rect.min.x,m.clip_rect.min.y,m.clip_rect.max.x,m.clip_rect.max.y],"vertices":vertices,"indices":v.indices})}).collect();let dir=std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();std::fs::write(dir.join(format!("{name}.rgba")),pixels).unwrap();std::fs::write(dir.join(format!("{name}.json")),serde_json::to_vec(&serde_json::json!({"size":[1440,1100],"atlas_size":font.size,"meshes":meshes})).unwrap()).unwrap();
    }
    fn click_surface(a:&mut EngCraftDesktopApp,label:&str,panel:fn(&mut EngCraftDesktopApp,&mut Ui)){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,2150.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|panel(a,ui));});
        let _=run(a,vec![]);let o=run(a,vec![]);
        let pos=o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing control {label}"));
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    fn edit_step(a:&mut EngCraftDesktopApp,old:&str,new:&str,which:usize){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,2150.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.motion4d_panel(ui));});
        let _=run(a,vec![]);let o=run(a,vec![]);
        let title=crate::localize::tr(&ctx,if which==0{"播放/采样步长（秒）"}else{"时间步长（秒）"});
        let y=o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==title=>Some(t.pos.y+t.galley.size().y*0.5),_=>None}).unwrap();
        let pos=o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==old&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).min_by(|a,b|(a.y-y).abs().total_cmp(&(b.y-y).abs())).unwrap_or_else(||panic!("missing step field {old}"));
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
        let modifiers=egui::Modifiers{command:true,ctrl:true,..Default::default()};
        let _=run(a,vec![egui::Event::Key{key:egui::Key::A,physical_key:Some(egui::Key::A),pressed:true,repeat:false,modifiers},egui::Event::Text(new.into())]);
        assert_eq!(a.motion4d_state.external.step_seconds,new);
    }
    fn motion_finding(a:&EngCraftDesktopApp)->serde_json::Value{
        a.audit_payload()["findings"].as_array().unwrap().iter().find(|f|f["code"]=="imported_motion").unwrap().clone()
    }
    fn removal_schedule(xml:bool)->String{
        let tasks=[(101,"Move or install","00","10"),(102,"Removal","15","20"),(103,"Later action","25","30"),(104,"Overlapping action","05","08")];
        if xml{let mut out=String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?><Project xmlns=\"http://schemas.microsoft.com/project\"><UID>SYNTHETIC</UID><Tasks>");for(uid,name,start,end)in tasks{out+=&format!("<Task><UID>{uid}</UID><ID>{uid}</ID><Name>{name}</Name><WBS>1</WBS><Start>2027-01-04T08:00:{start}</Start><Finish>2027-01-04T08:00:{end}</Finish></Task>");}out+"</Tasks></Project>"}
        else{let mut out=String::from("ERMHDR\t26.0\n%T\tPROJECT\n%F\tproj_id\n%R\t100\n%T\tTASK\n%F\tproj_id\ttask_id\ttask_code\ttask_name\twbs_id\ttask_type\ttarget_start_date\ttarget_end_date\n");for(uid,name,start,end)in tasks{out+=&format!("%R\t100\t{uid}\tA{uid}\t{name}\t\tTT_Task\t2027-01-04 08:00:{start}\t2027-01-04 08:00:{end}\n");}out+"%E"}
    }
    fn removal_draft(a:&mut EngCraftDesktopApp,id:Uuid,key:&str){
        click(a,"动作与路径");click(a,"新建动作");let u=&mut a.motion4d_state.external;u.selected_task=Some(key.into());u.target=Some(id);click(a,"拆除完工隐藏");assert_eq!(a.motion4d_state.external.action_mode,ActionMode::Remove);click(a,"预览动作与路径");
    }
    #[test]
    fn r17f_actual_xer_move_then_remove_existing_and_collision_evidence(){
        let mut a=fixture();a.doc.entities[2].origin=FixedPoint3D::from_mm(4000,0,0);a.recompute_all();let source=a.doc.entities.clone();let qty=a.qto.lines.clone();let boqs=sha(&a.cost.boq_lines);let (ai,bi,ci)=(source[0].id,source[1].id,source[2].id);
        let p=std::env::temp_dir().join(format!("r17f-{}.xer",Uuid::new_v4()));let raw=removal_schedule(false);std::fs::write(&p,&raw).unwrap();a.motion4d_state.external.path=p.display().to_string();click(&mut a,"预览导入计划");click(&mut a,"确认4D场景");
        let imported=a.motion_record().unwrap().scenario.import.clone();let t=imported.tasks[0].start_second;assert_eq!(imported.tasks[1].finish_second,t+20);assert_eq!(imported.source_sha256,eng_bundle::sha256_bytes(raw.as_bytes()));
        let u=&mut a.motion4d_state.external;u.selected_task=Some("101".into());u.target=Some(ai);u.waypoints="0,0,0,0\n100,4000,0,0".into();u.action_mode=ActionMode::Move;
        click(&mut a,"预览动作与路径");click(&mut a,"确认4D场景");let old=a.doc.imported_motion.clone();
        removal_draft(&mut a,ai,"104");assert!(!a.external_pending());assert!(a.motion4d_state.external.error.as_ref().unwrap().contains("重叠"));assert_eq!(a.doc.imported_motion,old);
        removal_draft(&mut a,ai,"102");assert!(a.imported_preview_valid());assert_eq!(a.doc.imported_motion,old);capture(&mut a,"R17F_zh_removal_preview");click(&mut a,"取消4D预览");assert_eq!(a.doc.imported_motion,old);
        removal_draft(&mut a,ai,"102");assert!(a.imported_preview_valid());a.motion4d_state.external.selected_task=Some("103".into());assert!(!a.imported_preview_valid());assert!(a.commit_motion().is_err());click(&mut a,"取消4D预览");
        removal_draft(&mut a,ai,"102");click(&mut a,"确认4D场景");let prior=a.doc.imported_motion.clone();
        click(&mut a,"动作与路径");click(&mut a,"新建动作");let u=&mut a.motion4d_state.external;u.selected_task=Some("103".into());u.target=Some(ai);u.waypoints="0,4000,0,0\n100,5000,0,0".into();click(&mut a,"预览动作与路径");assert!(!a.external_pending());assert!(a.motion4d_state.external.error.as_ref().unwrap().contains("终止"));assert_eq!(a.doc.imported_motion,prior);
        removal_draft(&mut a,bi,"102");assert!(a.imported_preview_valid());click(&mut a,"确认4D场景");let current=a.doc.imported_motion.clone();let r=a.motion_record().unwrap();assert_eq!(r.scenario.actions.len(),3);assert_eq!(r.scenario.import,imported);
        let mut observed=vec![];for (dt,x)in [(0,Some(dec!(0))),(5,Some(dec!(2000))),(10,Some(dec!(4000))),(19,Some(dec!(4000))),(20,None),(30,None)]{
            a.motion4d_state.external.seek=clock_label(t+dt);click(&mut a,"时间轴");click(&mut a,"跳转");let scene=a.external_scene().unwrap();assert_eq!(scene.iter().find(|e|e.id==ai).map(|e|e.origin.x.to_decimal_mm()),x);assert_eq!(scene.iter().any(|e|e.id==bi),dt<20);assert!(scene.iter().any(|e|e.id==ci));observed.push(serde_json::json!({"second_after_start":dt,"A_world_x_mm":x,"B_present":dt<20,"C_present":true}));
            if dt==19{capture(&mut a,"R17F_zh_before_removal");}if dt==20{capture(&mut a,"R17F_zh_after_removal");}
        }
        a.motion4d_state.external.instant=Some(t+19);click(&mut a,"静态");click(&mut a,"运行静态碰撞检测");let before=a.motion4d_state.external.static_result.clone().unwrap();assert_eq!(before.findings.len(),1);assert_eq!(before.findings[0].overlap_m3,dec!(1));assert_eq!(before.findings[0].second,t+19);capture(&mut a,"R17F_zh_static_before");
        a.motion4d_state.external.instant=Some(t+20);click(&mut a,"运行静态碰撞检测");let after=a.motion4d_state.external.static_result.clone().unwrap();assert!(after.findings.is_empty());assert_eq!(after.pairs,0);capture(&mut a,"R17F_zh_static_after");
        click(&mut a,"动态");edit_step(&mut a,"3600","5",1);click(&mut a,"运行动态路径碰撞扫描");let d=a.motion4d_state.external.dynamic.clone().unwrap();let offsets=d.findings.iter().map(|f|f.second-t).collect::<Vec<_>>();assert_eq!(offsets,vec![5,10,15,19]);assert!(d.findings.iter().all(|f|f.overlap_m3==dec!(1)));assert!(a.external_completion_check().is_err());assert!(a.external_audit_evidence()["static_snapshot"].is_object());assert_eq!(a.external_audit_evidence()["removal_actions"],2);capture(&mut a,"R17F_zh_dynamic_boundary");
        assert_eq!(a.doc.entities,source);assert_eq!(a.qto.lines,qty);assert_eq!(sha(&a.cost.boq_lines),boqs);assert_eq!(std::fs::read_to_string(&p).unwrap(),raw);
        let files=a.imported_source_files().unwrap();let reference:serde_json::Value=serde_json::from_slice(&files[1].1).unwrap();assert_eq!(reference["scene"]["scenario"]["actions"][1]["kind"],"RemoveAtFinish");
        if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let dir=std::path::PathBuf::from(dir);std::fs::write(dir.join("R17F_xer_readback.json"),serde_json::to_vec_pretty(&serde_json::json!({"observed":observed,"scene":reference,"static_before":before,"static_after":after,"dynamic":d})).unwrap()).unwrap();std::fs::write(dir.join("R17F_source.xer"),&raw).unwrap();}
        let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();a.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);a.switch_module(ModuleId::Motion4D);assert_eq!(a.doc.imported_motion,current);assert!(a.external_completion_check().is_err());a.motion4d_state.external.instant=Some(t+20);assert_eq!(a.external_scene().unwrap().len(),1);a.doc.entities[0].dims.length=FixedLength::from_mm(1001);assert!(a.motion_record().is_none());assert!(a.external_completion_check().is_err());assert!(a.external_scene().unwrap().is_empty());assert_eq!(a.doc.imported_motion,current);std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn r17f_actual_project_xml_install_and_remove_clean_and_invalid_date(){
        let mut a=fixture();let ci=a.doc.entities[2].id;let bi=a.doc.entities[1].id;let source=a.doc.entities.clone();let p=std::env::temp_dir().join(format!("r17f-{}.xml",Uuid::new_v4()));let raw=removal_schedule(true);std::fs::write(&p,&raw).unwrap();a.motion4d_state.external.path=p.display().to_string();click(&mut a,"预览导入计划");click(&mut a,"确认4D场景");let t=a.motion_record().unwrap().scenario.import.tasks[0].start_second;
        let u=&mut a.motion4d_state.external;u.selected_task=Some("101".into());u.target=Some(ci);click(&mut a,"安装完工显示");click(&mut a,"预览动作与路径");click(&mut a,"确认4D场景");
        removal_draft(&mut a,ci,"102");click(&mut a,"确认4D场景");removal_draft(&mut a,bi,"102");click(&mut a,"确认4D场景");let committed=a.doc.imported_motion.clone();let mut observed=vec![];
        for dt in [-1,0,9,10,19,20,30]{a.motion4d_state.external.instant=Some(t+dt);let scene=a.external_scene().unwrap();let got=scene.iter().any(|e|e.id==ci);assert_eq!(got,(10..20).contains(&dt));assert_eq!(scene.iter().any(|e|e.id==bi),dt<20);observed.push(serde_json::json!({"second_after_start":dt,"installed_C_present":got,"existing_B_present":dt<20}));}
        a.ui_lang=UiLang::EnUs;click(&mut a,"Timeline");a.motion4d_state.external.instant=Some(t+10);capture(&mut a,"R17F_en_installed");a.motion4d_state.external.instant=Some(t+20);capture(&mut a,"R17F_en_removed");a.ui_lang=UiLang::ZhCn;click(&mut a,"动态");edit_step(&mut a,"3600","20",1);click(&mut a,"运行动态路径碰撞扫描");assert!(a.external_completion_check().is_ok());let scan=a.current_dynamic_scan().unwrap().clone();assert!(scan.findings.is_empty());assert_eq!(scan.frames,6);a.ui_lang=UiLang::EnUs;capture(&mut a,"R17F_en_clear_dynamic");a.ui_lang=UiLang::ZhCn;
        assert_eq!(a.doc.entities,source);assert_eq!(std::fs::read_to_string(&p).unwrap(),raw);if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let dir=std::path::PathBuf::from(dir);std::fs::write(dir.join("R17F_xml_readback.json"),serde_json::to_vec_pretty(&serde_json::json!({"observed":observed,"scene":committed,"scan":scan})).unwrap()).unwrap();std::fs::write(dir.join("R17F_source.xml"),&raw).unwrap();}
        let bad=raw.replace("2027-01-04T08:00:20","2027-01-04T08:00:14");let invalid=p.with_file_name(format!("r17f-invalid-{}.xml",Uuid::new_v4()));std::fs::write(&invalid,bad).unwrap();click(&mut a,"导入计划");a.motion4d_state.external.path=invalid.display().to_string();click(&mut a,"预览导入计划");assert!(!a.external_pending());assert!(a.motion4d_state.external.error.as_ref().unwrap().contains("完工早于开工"));assert_eq!(a.doc.imported_motion,committed);std::fs::remove_file(invalid).unwrap();std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn r05_actual_step_change_invalidates_motion_audit(){
        use eng_bundle::StepStatus::Pending;
        let mut a=fixture();a.doc.entities.truncate(2);a.recompute_all();let moving=a.doc.entities[0].id;
        let p=std::env::temp_dir().join(format!("r05-{}.xer",Uuid::new_v4()));
        let raw=super::super::imported_schedule::tests::xer();
        let data=raw.lines().filter(|l|!l.starts_with("%R\t100\t102\t")).collect::<Vec<_>>().join("\n").replace("2027-01-04 08:00\t2027-01-04 12:00","2027-01-04 08:00:00\t2027-01-04 08:00:10");
        std::fs::write(&p,&data).unwrap();a.motion4d_state.external.path=p.display().to_string();
        click(&mut a,"预览导入计划");click(&mut a,"确认4D场景");
        let task=a.motion_record().unwrap().scenario.import.tasks[0].clone();assert_eq!(task.finish_second-task.start_second,10);
        let u=&mut a.motion4d_state.external;u.selected_task=Some("101".into());u.target=Some(moving);u.waypoints="0,0,0,0\n100,4000,0,0".into();u.action_mode=ActionMode::Move;
        click(&mut a,"预览动作与路径");click(&mut a,"确认4D场景");click(&mut a,"动态");
        edit_step(&mut a,"3600","10",1);click(&mut a,"运行动态路径碰撞扫描");
        let coarse=a.motion4d_state.external.dynamic.as_ref().unwrap();assert_eq!(coarse.frames,2);assert!(coarse.findings.is_empty());assert_eq!(coarse.interval_seconds,Some(10));
        assert_eq!(motion_finding(&a)["status"],"REVIEW");assert!(a.external_completion_check().is_err());let sw=coarse.sweep.as_ref().unwrap();assert_eq!(sw.confirmed,1);assert_eq!(sw.findings[0].start_offset_seconds,dec!(2.5));assert_eq!(sw.findings[0].end_offset_seconds,dec!(7.5));
        capture(&mut a,"R17O_zh_coarse_10s_sweep");
        let dir=std::env::temp_dir().join(format!("r05-export-{}",Uuid::new_v4()));a.export_dir=dir.clone();
        click(&mut a,"导出碰撞检测 JSON");let file=dir.join("motion-dynamic-sampled.json");
        let exported:serde_json::Value=serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();assert_eq!(exported["interval_seconds"],10);std::fs::remove_file(&file).unwrap();
        click_surface(&mut a,"完成并继续  ›",EngCraftDesktopApp::flow_bar);assert_eq!(a.doc.workflow.steps[6],Pending);
        a.switch_module(ModuleId::Audit);click_surface(&mut a,"生成审计预览",EngCraftDesktopApp::audit_snapshot_panel);
        click_surface(&mut a,"冻结审计证据",EngCraftDesktopApp::audit_snapshot_panel);let frozen=a.doc.audit_snapshots[0].clone();
        a.switch_module(ModuleId::Motion4D);click(&mut a,"动态");edit_step(&mut a,"10","5",1);
        assert!(a.external_completion_check().is_err(),"changing requested interval must invalidate old scan");
        assert_eq!(a.doc.workflow.steps[6],Pending);
        assert_eq!(motion_finding(&a)["status"],"REVIEW");
        let e=a.external_audit_evidence();assert_eq!(e["requested_interval_seconds"],5);assert_eq!(e["dynamic_evidence_status"],"STALE");
        assert!(e["dynamic_sample_scan"].is_null());assert_eq!(e["historical_dynamic_sample_scan"]["interval_seconds"],10);
        assert_eq!(a.doc.audit_snapshots[0],frozen);
        capture(&mut a,"R05_zh_stale_10_to_5");
        a.ui_lang=UiLang::EnUs;capture(&mut a,"R05_en_stale_10_to_5");
        click(&mut a,"Export collision check JSON");assert!(!file.exists());
        click_surface(&mut a,"Complete & continue ›",EngCraftDesktopApp::flow_bar);
        assert_eq!(a.doc.workflow.steps[6],Pending);assert_eq!(a.active_module,ModuleId::Motion4D);
        a.deliver();assert_eq!(std::fs::read_dir(&dir).unwrap().count(),0);
        a.switch_module(ModuleId::Audit);a.sidebar.pages[9]=4;
        click_surface(&mut a,"Preview audit evidence",EngCraftDesktopApp::audit_snapshot_panel);
        capture(&mut a,"R05_en_audit_stale_review");
        // Clear only the audit preview before returning to motion; frozen old snapshot remains.
        click_surface(&mut a,"Cancel audit preview",EngCraftDesktopApp::audit_snapshot_panel);
        a.switch_module(ModuleId::Motion4D);click(&mut a,"Dynamic");
        // Both actual shared step controls, including the playback field, invalidate.
        edit_step(&mut a,"5","0",0);click(&mut a,"Run dynamic path scan");
        assert!(a.external_completion_check().is_err());assert!(motion_finding(&a)["status"]=="REVIEW");
        assert!(a.external_audit_evidence()["requested_interval_seconds"].is_null());
        capture(&mut a,"R05_en_invalid_0");
        edit_step(&mut a,"0","10",0);assert!(a.external_completion_check().is_err(),"reverting the input cannot reauthorize stale evidence");
        edit_step(&mut a,"10","5",1);click(&mut a,"Run dynamic path scan");
        let fine=a.motion4d_state.external.dynamic.as_ref().unwrap();
        assert_eq!(fine.interval_seconds,Some(5));assert_eq!(fine.frames,3);assert_eq!(fine.findings.len(),1);
        assert_eq!(fine.findings[0].second,task.start_second+5);assert_eq!(fine.findings[0].overlap_m3,dec!(1));
        assert_eq!(a.external_audit_evidence()["dynamic_evidence_status"],"CURRENT");assert!(a.external_completion_check().is_err());
        assert_eq!(motion_finding(&a)["status"],"REVIEW");click(&mut a,"Go to collision time");
        assert_eq!(a.motion4d_state.external.instant,Some(task.start_second+5));
        capture(&mut a,"R05_en_fine_overlap");a.ui_lang=UiLang::ZhCn;capture(&mut a,"R05_zh_fine_overlap");
        click(&mut a,"导出碰撞检测 JSON");let exported:serde_json::Value=serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(exported["interval_seconds"],5);assert_eq!(exported["findings"].as_array().unwrap().len(),1);
        std::fs::remove_file(&file).unwrap();a.deliver();assert_eq!(std::fs::read_dir(&dir).unwrap().count(),0);
        assert_eq!(a.doc.audit_snapshots[0],frozen);
        a.switch_module(ModuleId::Audit);click_surface(&mut a,"生成审计预览",EngCraftDesktopApp::audit_snapshot_panel);
        click_surface(&mut a,"冻结审计证据",EngCraftDesktopApp::audit_snapshot_panel);
        assert_eq!(a.doc.audit_snapshots.len(),2);assert_eq!(a.doc.audit_snapshots[0],frozen);
        let fresh=a.doc.audit_snapshots[1]["body"]["payload"]["findings"].as_array().unwrap().iter().find(|f|f["code"]=="imported_motion").unwrap();assert_eq!(fresh["status"],"REVIEW");assert_eq!(fresh["details"]["dynamic_sample_scan"]["interval_seconds"],5);
        let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);
        assert!(b.external_completion_check().is_err());assert_eq!(b.doc.workflow.steps[6],Pending);assert_eq!(b.doc.audit_snapshots[0],frozen);
        assert_eq!(b.external_audit_evidence()["dynamic_evidence_status"],"NOT_RUN");
        std::fs::remove_dir_all(dir).unwrap();std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn r17o_actual_xml_two_moving_boxes_fractional_window_and_clear_touch(){
        let mut a=fixture();a.doc.entities.truncate(2);a.recompute_all();let source=a.doc.entities.clone();let (ai,bi)=(source[0].id,source[1].id);
        let p=std::env::temp_dir().join(format!("r17o-{}.xml",Uuid::new_v4()));
        let raw=r#"<Project xmlns="http://schemas.microsoft.com/project"><UID>R17O-synthetic</UID><Tasks><Task><UID>101</UID><ID>101</ID><Name>Opposing moves</Name><WBS>1</WBS><Start>2027-01-04T08:00:00</Start><Finish>2027-01-04T08:00:10</Finish></Task></Tasks></Project>"#;
        std::fs::write(&p,raw).unwrap();a.motion4d_state.external.path=p.display().to_string();click(&mut a,"预览导入计划");click(&mut a,"确认4D场景");
        for (id,path) in [(ai,"0,0,0,0\n100,4000,0,0"),(bi,"0,4000,0,0\n100,0,0,0")]{click(&mut a,"动作与路径");click(&mut a,"新建动作");let u=&mut a.motion4d_state.external;u.selected_task=Some("101".into());u.target=Some(id);u.waypoints=path.into();click(&mut a,"预览动作与路径");click(&mut a,"确认4D场景");}
        let old=a.doc.imported_motion.clone();let t=a.motion_record().unwrap().scenario.import.tasks[0].start_second;
        click(&mut a,"动态");edit_step(&mut a,"3600","10",1);click(&mut a,"运行动态路径碰撞扫描");let scan=a.current_dynamic_scan().unwrap().clone();assert!(scan.findings.is_empty());let sw=scan.sweep.as_ref().unwrap();assert_eq!((sw.intervals,sw.confirmed,sw.candidates),(1,1,0));let f=&sw.findings[0];assert_eq!((f.start_offset_seconds,f.end_offset_seconds,f.witness_offset_seconds,f.witness_box_overlap_m3),(dec!(3.75),dec!(6.25),dec!(5),dec!(1)));assert!(a.external_completion_check().is_err());assert_eq!(motion_finding(&a)["status"],"REVIEW");
        capture(&mut a,"R17O_zh_two_moves");a.ui_lang=UiLang::EnUs;capture(&mut a,"R17O_en_two_moves");a.ui_lang=UiLang::ZhCn;
        let dir=std::env::temp_dir().join(format!("r17o-export-{}",Uuid::new_v4()));a.export_dir=dir.clone();click(&mut a,"导出碰撞检测 JSON");let file=dir.join("motion-dynamic-sampled.json");let bytes=std::fs::read(&file).unwrap();assert_eq!(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),serde_json::to_value(&scan).unwrap());
        a.motion4d_state.external.instant=Some(t+5);click(&mut a,"静态");click(&mut a,"运行静态碰撞检测");assert_eq!(a.motion4d_state.external.static_result.as_ref().unwrap().findings[0].overlap_m3,dec!(1));assert!(a.motion4d_state.external.static_result.as_ref().unwrap().sweep.is_none());capture(&mut a,"R17O_zh_static_midpoint");
        // Clear reroute by changing the second path only: constant y=1000 mm means face contact, not volume overlap.
        click(&mut a,"动作与路径");let bid=old.current.as_ref().unwrap().scenario.actions.iter().find(|x|x.target_id==bi).unwrap().id;let u=&mut a.motion4d_state.external;u.selected_action=Some(bid);u.target=Some(bi);u.selected_task=Some("101".into());u.waypoints="0,4000,1000,0\n37.5,2500,1000,0\n100,0,1000,0".into();click(&mut a,"预览动作与路径");assert!(a.imported_preview_valid());click(&mut a,"取消4D预览");assert_eq!(a.doc.imported_motion,old);click(&mut a,"预览动作与路径");click(&mut a,"确认4D场景");assert!(a.external_completion_check().is_err());click(&mut a,"动态");click(&mut a,"运行动态路径碰撞扫描");let clear=a.current_dynamic_scan().unwrap().clone();assert!(clear.findings.is_empty());let sw=clear.sweep.as_ref().unwrap();assert_eq!(sw.intervals,2);assert!(!sw.needs_review());assert!(a.external_completion_check().is_ok());assert_eq!(motion_finding(&a)["status"],"PASS");capture(&mut a,"R17O_zh_clear_touch");
        assert_eq!(a.doc.entities,source);assert_eq!(std::fs::read_to_string(&p).unwrap(),raw);
        let committed=a.doc.imported_motion.clone();let ecp=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&ecp).unwrap().1);b.switch_module(ModuleId::Motion4D);assert_eq!(b.doc.imported_motion,committed);assert!(b.external_completion_check().is_err());click(&mut b,"动态");edit_step(&mut b,"3600","10",1);click(&mut b,"运行动态路径碰撞扫描");assert_eq!(serde_json::to_value(b.current_dynamic_scan().unwrap()).unwrap(),serde_json::to_value(&clear).unwrap());assert!(b.external_completion_check().is_ok());b.doc.entities[0].dims.width=FixedLength::from_mm(1001);assert!(b.external_completion_check().is_err());assert!(b.external_audit_evidence()["dynamic_sample_scan"].is_null());
        if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let dir=std::path::PathBuf::from(dir);std::fs::write(dir.join("R17O_two_moves.json"),bytes).unwrap();std::fs::write(dir.join("R17O_clear_touch.json"),serde_json::to_vec_pretty(&clear).unwrap()).unwrap();std::fs::write(dir.join("R17O_source.xml"),raw).unwrap();std::fs::write(dir.join("R17O_clear.ecp"),ecp).unwrap();}
        std::fs::remove_dir_all(dir).unwrap();std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn compact_waypoint_boxes_click_add_delete_at_minimum_width(){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);let mut raw="0,0,0,0\n100,4000,0,0".to_owned();
        let render=|raw:&mut String,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(235.,380.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|waypoint_boxes(ui,raw));});
        let hit=|raw:&mut String,label:&str|{let _=render(raw,vec![]);let o=render(raw,vec![]);let pos=o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos+t.galley.size()*0.5)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("clipped/missing {label}"));let _=render(raw,vec![egui::Event::PointerMoved(pos)]);for pressed in [true,false]{let _=render(raw,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}};
        hit(&mut raw,"添加路径点");assert_eq!(raw.lines().count(),3);hit(&mut raw,"删除路径点 · #1");assert_eq!(raw.lines().count(),2);assert_eq!(raw.lines().next(),Some("100,4000,0,0"));
    }
    #[test]
    fn motion_import_diagnostic_retains_original_code(){
        let ctx=egui::Context::default();crate::localize::set_context(&ctx,UiLang::EnUs);
        let input="活动原编号-A: 日期时间缺失/不支持：T 原始值；需明确本地 YYYY-MM-DD HH:MM[:SS]，不推断时区";
        assert_eq!(external_error_ui(&ctx,input),"活动原编号-A: Missing/unsupported date-time: T 原始值; specify local YYYY-MM-DD HH:MM[:SS], no timezone inference");
    }
    #[test]
    fn motion_i18n_actual_external_import_move_and_collision(){
        let mut a=fixture();let es=a.doc.entities.clone();let qty=a.qto.lines.clone();let moving=es[0].id;
        let p=std::env::temp_dir().join(format!("ui02c-{}.xer",Uuid::new_v4()));
        let bytes=super::super::imported_schedule::tests::xer().into_bytes();std::fs::write(&p,&bytes).unwrap();
        a.motion4d_state.external.path=p.display().to_string();click(&mut a,"预览导入计划");
        assert!(a.imported_preview_valid());capture(&mut a,"UI02C_07_zh_import");
        let before=serde_json::to_value(&a.doc).unwrap();a.ui_lang=UiLang::EnUs;assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
        capture(&mut a,"UI02C_07_en_import");click(&mut a,"Confirm 4D scene");
        let imported=a.motion_record().unwrap().scenario.import.clone();assert_eq!(imported.tasks[0].name,"移动模块");assert_eq!(imported.source_sha256,eng_bundle::sha256_bytes(&bytes));
        let t=imported.tasks[0].start_second;let end=imported.tasks[0].finish_second;
        let u=&mut a.motion4d_state.external;u.selected_task=Some("101".into());u.target=Some(moving);u.waypoints="0,0,0,0\n100,4000,0,0".into();u.action_mode=ActionMode::Move;
        click(&mut a,"Preview action & path");assert!(a.imported_preview_valid());capture(&mut a,"UI02C_07_en_path");
        click(&mut a,"Confirm 4D scene");a.motion4d_state.external.step_seconds="3600".into();
        click(&mut a,"Start");click(&mut a,"Next step");click(&mut a,"Next step");
        assert_eq!(a.external_scene().unwrap().iter().find(|e|e.id==moving).unwrap().origin.x.to_decimal_mm(),dec!(2000));
        capture(&mut a,"UI02C_07_en_midpoint");
        click(&mut a,"Collision detection");click(&mut a,"Run static collision check");
        assert_eq!(a.motion4d_state.external.static_result.as_ref().unwrap().findings[0].overlap_m3,dec!(1));capture(&mut a,"UI02C_07_en_static");
        click(&mut a,"Dynamic");click(&mut a,"Run dynamic path scan");
        let scan=a.motion4d_state.external.dynamic.as_ref().unwrap();assert_eq!(scan.findings.len(),1);assert_eq!(scan.findings[0].second,t+7200);assert_eq!(scan.findings[0].overlap_m3,dec!(1));
        a.motion4d_state.external.instant=Some(end);click(&mut a,"Go to collision time");assert_eq!(a.motion4d_state.external.instant,Some(t+7200));capture(&mut a,"UI02C_07_en_dynamic");
        assert_eq!(a.doc.entities,es);assert_eq!(a.qto.lines,qty);assert_eq!(a.motion_record().unwrap().scenario.import,imported);assert_eq!(std::fs::read(&p).unwrap(),bytes);
        std::fs::remove_file(p).unwrap();
        let mut b=fixture();b.ui_lang=UiLang::EnUs;
        let p=std::env::temp_dir().join(format!("ui02c-{}.xml",Uuid::new_v4()));let bytes=super::super::imported_schedule::tests::XML.as_bytes();std::fs::write(&p,bytes).unwrap();
        b.motion4d_state.external.path=p.display().to_string();click(&mut b,"Preview schedule import");assert!(b.imported_preview_valid());click(&mut b,"Confirm 4D scene");
        let ms=&b.motion_record().unwrap().scenario.import;assert_eq!(ms.format,"MS-Project-XML");assert_eq!(ms.tasks[0].start_second,t);assert_eq!(ms.tasks[0].finish_second,end);assert_eq!(ms.tasks[0].name,"移动模块");assert_eq!(ms.ignored_summary_count,1);
        capture(&mut b,"UI02C_07_en_msp");std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn actual_xer_import_path_playback_static_dynamic_and_ecp(){
        let mut a=fixture();let es=a.doc.entities.clone();let qty=a.qto.lines.clone();let boq=a.cost.boq_lines.clone();let moving=es[0].id;let obstacle=es[1].id;let install=es[2].id;
        assert!(a.external_mode());click(&mut a,"碰撞检测");click(&mut a,"运行静态碰撞检测");assert!(a.motion4d_state.external.static_result.as_ref().unwrap().findings.is_empty());capture(&mut a,"07BR_static_before_import");
        click(&mut a,"施工模拟");
        let p=std::env::temp_dir().join(format!("07br-{}.xer",Uuid::new_v4()));let bytes=super::super::imported_schedule::tests::xer().into_bytes();std::fs::write(&p,&bytes).unwrap();
        a.motion4d_state.external.path=p.display().to_string();click(&mut a,"预览导入计划");assert!(a.imported_preview_valid(),"{:?}",a.motion4d_state.external.error);
        assert!(a.doc.imported_motion.is_empty());capture(&mut a,"07BR_import_preview");
        click(&mut a,"确认4D场景");let imported=a.motion_record().unwrap().scenario.import.clone();assert_eq!(imported.source_sha256,eng_bundle::sha256_bytes(&bytes));assert_eq!(std::fs::read(&p).unwrap(),bytes);
        let t=imported.tasks[0].start_second;let end=imported.tasks[0].finish_second;
        let u=&mut a.motion4d_state.external;u.selected_task=Some("101".into());u.target=Some(moving);u.waypoints="0,0,0,0\n100,4000,0,0".into();u.action_mode=ActionMode::Move;
        click(&mut a,"预览动作与路径");assert!(a.imported_preview_valid(),"{:?}",a.motion4d_state.external.error);assert!(a.doc.imported_motion.current.as_ref().unwrap().scenario.actions.is_empty());
        capture(&mut a,"07BR_path_binding");click(&mut a,"确认4D场景");
        click(&mut a,"动作与路径");click(&mut a,"新建动作");let u=&mut a.motion4d_state.external;u.selected_task=Some("102".into());u.target=Some(install);u.action_mode=ActionMode::Install;
        click(&mut a,"预览动作与路径");click(&mut a,"确认4D场景");
        assert_eq!(a.doc.imported_motion.current.as_ref().unwrap().scenario.actions.len(),2);
        let prior=a.doc.imported_motion.clone();a.motion4d_state.external.instant=Some(t-1);assert!(!a.external_scene().unwrap().iter().any(|e|e.id==moving));assert!(!a.external_scene().unwrap().iter().any(|e|e.id==install));
        click(&mut a,"开始");assert_eq!(a.external_scene().unwrap().iter().find(|e|e.id==moving).unwrap().origin.x.to_decimal_mm(),dec!(0));capture(&mut a,"07BR_move_start");
        a.motion4d_state.external.step_seconds="3600".into();click(&mut a,"后一步");click(&mut a,"后一步");let scene=a.external_scene().unwrap();let e=scene.iter().find(|e|e.id==moving).unwrap();assert_eq!(e.origin.x.to_decimal_mm(),dec!(2000));assert_eq!(e.color_hex,"#dc2626");capture(&mut a,"07BR_move_mid");
        a.motion4d_state.external.instant=Some(end);assert_eq!(a.external_scene().unwrap().iter().find(|e|e.id==moving).unwrap().origin.x.to_decimal_mm(),dec!(4000));assert!(!a.external_scene().unwrap().iter().any(|e|e.id==install));capture(&mut a,"07BR_move_end");
        a.motion4d_state.external.instant=Some(imported.tasks[1].finish_second);assert!(a.external_scene().unwrap().iter().any(|e|e.id==install));
        click(&mut a,"碰撞检测");a.motion4d_state.external.instant=Some(t+7200);click(&mut a,"运行静态碰撞检测");let r=a.motion4d_state.external.static_result.as_ref().unwrap();assert_eq!(r.findings.len(),1);assert_eq!(r.findings[0].overlap_m3,dec!(1));assert_eq!(r.findings[0].location_mm,[dec!(2500),dec!(500),dec!(500)]);capture(&mut a,"07BR_static_mid");
        click(&mut a,"动态");a.motion4d_state.external.step_seconds="18000".into();click(&mut a,"运行动态路径碰撞扫描");assert!(a.motion4d_state.external.dynamic.as_ref().unwrap().findings.is_empty());
        a.motion4d_state.external.step_seconds="3600".into();click(&mut a,"运行动态路径碰撞扫描");let scan=a.motion4d_state.external.dynamic.as_ref().unwrap();assert_eq!(scan.findings.len(),1);assert_eq!(scan.findings[0].second,t+7200);assert!(scan.findings[0].a==moving&&scan.findings[0].b==obstacle);assert_eq!(scan.findings[0].basis,eng_constraints::SpatialBasis::ExactSolidBoxes);
        a.motion4d_state.external.instant=Some(end);click(&mut a,"跳转碰撞时点");assert_eq!(a.motion4d_state.external.instant,Some(t+7200));capture(&mut a,"07BR_dynamic_found");
        let evidence=a.external_audit_evidence();assert_eq!(evidence["state"],"imported_scenario");assert_eq!(evidence["dynamic_sample_scan"]["findings"].as_array().unwrap().len(),1);assert_eq!(evidence["dynamic_sample_scan"]["sampled"],true);assert_eq!(evidence["dynamic_sample_scan"]["interval_seconds"],3600);assert_eq!(evidence["dynamic_sample_scan"]["findings"][0]["second"].as_i64(),Some(t+7200));assert!(!evidence["static_snapshot"].is_null());let audit=a.audit_payload();assert!(audit["findings"].as_array().unwrap().iter().any(|f|f["code"]=="imported_motion"&&f["status"]=="REVIEW"));
        assert!(a.external_completion_check().is_err());assert_eq!(a.doc.entities,es);assert_eq!(a.qto.lines,qty);assert_eq!(sha(&a.cost.boq_lines),sha(&boq));assert_eq!(a.doc.imported_motion,prior);
        // Same target/time incompatible, invalid path, and stale preview never write.
        a.motion4d_state.external.collision_tab=false;click(&mut a,"动作与路径");click(&mut a,"新建动作");let u=&mut a.motion4d_state.external;u.target=Some(moving);u.selected_task=Some("101".into());u.action_mode=ActionMode::Move;u.waypoints="0,0,0,0\n100,5000,0,0".into();
        click(&mut a,"预览动作与路径");assert!(a.motion4d_state.external.error.as_ref().unwrap().contains("重叠"));assert_eq!(a.doc.imported_motion,prior);
        a.motion4d_state.external.selected_action=None;a.motion4d_state.external.target=Some(es[1].id);a.motion4d_state.external.selected_task=Some("101".into());
        a.motion4d_state.external.waypoints="0,0,0,0\n100,10000000000,0,0".into();click(&mut a,"预览动作与路径");assert!(a.motion4d_state.external.error.as_ref().unwrap().contains("外包几何"));assert_eq!(a.doc.imported_motion,prior);
        let dir=std::env::temp_dir().join(format!("motion-export-{}",Uuid::new_v4()));a.export_dir=dir.clone();a.external_export_plan();let csv=std::fs::read_to_string(dir.join("imported-motion-source-dates.csv")).unwrap();assert!(csv.contains("2027-01-04 08:00:00,2027-01-04 12:00:00"));assert!(csv.contains(&imported.source_sha256));std::fs::remove_dir_all(dir).unwrap();
        let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();a.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);a.switch_module(ModuleId::Motion4D);
        assert_eq!(a.doc.imported_motion,prior);a.motion4d_state.external.instant=Some(t+7200);assert_eq!(a.external_scene().unwrap().iter().find(|e|e.id==moving).unwrap().origin.x.to_decimal_mm(),dec!(2000));
        a.doc.entities[0].dims.length=FixedLength::from_mm(1001);assert!(a.motion_record().is_none());assert_eq!(a.external_audit_evidence()["state"],"stale_or_invalid_import");assert!(a.external_scene().unwrap().is_empty());std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn r23a_actual_xer_revision_review_migration_cancel_history_and_collision(){
      let mut a=fixture();let t=std::env::temp_dir().join(format!("r23a-{}.xer",Uuid::new_v4()));
      let old=super::super::imported_schedule::tests::xer();std::fs::write(&t,&old).unwrap();a.motion4d_state.external.path=t.display().to_string();click(&mut a,"预览导入计划");click(&mut a,"确认4D场景");let id=a.doc.entities[0].id;let other=a.doc.entities[2].id;let source=a.doc.entities.clone();let qty=a.qto.lines.clone();
      let u=&mut a.motion4d_state.external;u.selected_task=Some("101".into());u.target=Some(id);u.waypoints="0,0,0,0\n100,4000,0,0".into();u.action_mode=ActionMode::Move;click(&mut a,"预览动作与路径");click(&mut a,"确认4D场景");click(&mut a,"动作与路径");click(&mut a,"新建动作");let u=&mut a.motion4d_state.external;u.selected_task=Some("102".into());u.target=Some(other);u.action_mode=ActionMode::Install;click(&mut a,"预览动作与路径");click(&mut a,"确认4D场景");let b=a.doc.imported_motion.clone();let original=b.current.as_ref().unwrap();let mover=original.scenario.actions[0].id;let installer=original.scenario.actions[1].id;
      let time=clock("2027-01-04 10:30").unwrap();a.motion4d_state.external.instant=Some(time);assert_eq!(a.external_scene().unwrap().iter().find(|e|e.id==id).unwrap().origin.x.to_decimal_mm(),dec!(2500));click(&mut a,"碰撞检测");click(&mut a,"运行静态碰撞检测");assert_eq!(a.motion4d_state.external.static_result.as_ref().unwrap().findings[0].overlap_m3,dec!(0.5));click(&mut a,"动态");a.motion4d_state.external.step_seconds="1800".into();click(&mut a,"运行动态路径碰撞扫描");assert!(a.current_dynamic_scan().is_ok());
      let revised=old.replace("2027-01-04 08:00","2027-01-04 09:00").replace("\t102\tA102","\t103\tA102");std::fs::write(&t,&revised).unwrap();click(&mut a,"施工模拟");click(&mut a,"预览导入计划");assert!(a.external_pending());assert!(!a.imported_preview_valid());assert_eq!(a.doc.imported_motion,b);assert!(a.external_completion_check().is_err());capture(&mut a,"R23A_review_open");
      click(&mut a,"取消计划修订");assert_eq!(a.doc.imported_motion,b);assert!(a.current_dynamic_scan().is_ok());assert_eq!(a.motion4d_state.external.instant,Some(time));click(&mut a,"预览导入计划");click(&mut a,"已核实同一源项目（不仅名称）");
      click(&mut a,&format!("复核保留原动作 · {mover}"));click(&mut a,&format!("明确移除原动作 · {installer}"));capture(&mut a,"R23A_review_choices");click(&mut a,"预览计划修订候选");assert!(a.imported_preview_valid(),"{:?}",a.motion4d_state.external.error);assert_eq!(a.doc.imported_motion,b);a.motion4d_state.external.instant=Some(time);assert_eq!(a.external_scene().unwrap().iter().find(|e|e.id==id).unwrap().origin.x.to_decimal_mm(),dec!(2000));capture(&mut a,"R23A_revision_preview");click(&mut a,"确认计划修订");let new=a.motion_record().unwrap();assert_eq!(new.scenario.actions.len(),1);let act=&new.scenario.actions[0];assert_eq!(act.id,mover);assert_eq!(act.target_id,id);assert_eq!(act.kind,original.scenario.actions[0].kind);assert_eq!(act.plan_id,new.scenario.import.id);assert_ne!(act.plan_id,original.scenario.import.id);assert!(new.scenario.import.tasks.iter().any(|t|t.key=="103"));assert_eq!(new.scenario.plan_revision_review.as_ref().unwrap().prior_scenario_sha256,original.sha256);assert_eq!(a.doc.imported_motion.history.last(),Some(original));assert!(a.current_dynamic_scan().is_err());assert!(a.motion4d_state.external.static_result.is_none());assert_eq!(a.external_audit_evidence()["dynamic_evidence_status"],"NOT_RUN");
      a.motion4d_state.external.instant=Some(time);click(&mut a,"碰撞检测");click(&mut a,"运行静态碰撞检测");assert_eq!(a.motion4d_state.external.static_result.as_ref().unwrap().findings[0].overlap_m3,dec!(1));assert_eq!(a.doc.entities,source);assert_eq!(a.qto.lines,qty);capture(&mut a,"R23A_revised_clash");
      let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let reopened=unpack_ecp_bundle(&bytes).unwrap().1;assert_eq!(reopened.imported_motion,a.doc.imported_motion);assert!(rebind::book_integrity(&reopened.imported_motion));let mut corrupted=reopened.imported_motion.clone();let rec=corrupted.current.as_mut().unwrap();rec.scenario.actions[0].task_key="103".into();rec.sha256=sha(&rec.scenario);assert!(!rebind::book_integrity(&corrupted));let files=a.imported_source_files().unwrap();assert!(std::str::from_utf8(&files[0].1).unwrap().contains("2027-01-04 09:00:00"));assert_eq!(std::fs::read_to_string(&t).unwrap(),revised);
      if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let dir=std::path::PathBuf::from(dir);std::fs::write(dir.join("R23A_actual.ecp"),bytes).unwrap();for (n,v) in files{std::fs::write(dir.join(n),v).unwrap();}}
      std::fs::remove_file(t).unwrap();
    }
    #[test]
    fn r23a_actual_xml_revision_mismatch_stale_and_identical_reject(){
      let mut a=fixture();let t=std::env::temp_dir().join(format!("r23a-{}.xml",Uuid::new_v4()));let old=super::super::imported_schedule::tests::XML;std::fs::write(&t,old).unwrap();a.motion4d_state.external.path=t.display().to_string();click(&mut a,"预览导入计划");click(&mut a,"确认4D场景");let id=a.doc.entities[0].id;let u=&mut a.motion4d_state.external;u.selected_task=Some("101".into());u.target=Some(id);u.waypoints="0,0,0,0\n100,4000,0,0".into();u.action_mode=ActionMode::Move;click(&mut a,"预览动作与路径");click(&mut a,"确认4D场景");let b=a.doc.imported_motion.clone();let action=b.current.as_ref().unwrap().scenario.actions[0].id;
      click(&mut a,"施工模拟");click(&mut a,"预览导入计划");assert!(!a.external_pending());assert!(a.motion4d_state.external.error.as_ref().unwrap().contains("同一计划文件"));
      let other=old.replace("<UID>test</UID>","<UID>different</UID>");std::fs::write(&t,&other).unwrap();click(&mut a,"预览导入计划");assert!(a.external_pending());click(&mut a,&format!("复核保留原动作 · {action}"));assert!(!a.imported_preview_valid());click(&mut a,&format!("明确移除原动作 · {action}"));click(&mut a,"预览计划修订候选");assert!(a.imported_preview_valid());a.doc.revision+=1;assert!(!a.imported_preview_valid());assert!(a.commit_motion().is_err());click(&mut a,"取消计划修订");a.doc.revision-=1;assert_eq!(a.doc.imported_motion,b);
      let revised=old.replace("<Name>安装设备</Name>","<Name>新描述</Name>");std::fs::write(&t,&revised).unwrap();click(&mut a,"预览导入计划");click(&mut a,"已核实同一源项目（不仅名称）");click(&mut a,"保留全部未变化绑定");click(&mut a,"预览计划修订候选");assert!(a.imported_preview_valid());click(&mut a,"确认计划修订");assert_eq!(a.motion_record().unwrap().scenario.actions[0].id,action);assert_eq!(a.motion_record().unwrap().scenario.plan_revision_review.as_ref().unwrap().decisions[0].disposition,"retained_unchanged");std::fs::remove_file(t).unwrap();
    }
    #[test]
    fn r23a_actual_same_target_changed_dates_conflict_no_write(){
      let mut a=fixture();let t=std::env::temp_dir().join(format!("r23a-overlap-{}.xer",Uuid::new_v4()));let old=super::super::imported_schedule::tests::xer();std::fs::write(&t,&old).unwrap();a.motion4d_state.external.path=t.display().to_string();click(&mut a,"预览导入计划");click(&mut a,"确认4D场景");let id=a.doc.entities[0].id;
      for (uid,points) in [("101","0,0,0,0\n100,4000,0,0"),("102","0,4000,0,0\n100,6000,0,0")]{click(&mut a,"动作与路径");click(&mut a,"新建动作");let u=&mut a.motion4d_state.external;u.selected_task=Some(uid.into());u.target=Some(id);u.waypoints=points.into();u.action_mode=ActionMode::Move;click(&mut a,"预览动作与路径");click(&mut a,"确认4D场景");}
      let old_book=a.doc.imported_motion.clone();let orig=old_book.current.as_ref().unwrap();let first=orig.scenario.actions[0].id;let second=orig.scenario.actions[1].id;let revised=old.replace("2027-01-04 08:00\t2027-01-04 12:00","2027-01-04 08:00\t2027-01-04 12:30");assert_ne!(old,revised);std::fs::write(&t,&revised).unwrap();click(&mut a,"施工模拟");click(&mut a,"预览导入计划");click(&mut a,"已核实同一源项目（不仅名称）");click(&mut a,&format!("复核保留原动作 · {first}"));click(&mut a,&format!("复核保留原动作 · {second}"));click(&mut a,"预览计划修订候选");assert!(!a.imported_preview_valid());assert_eq!(a.doc.imported_motion,old_book);capture(&mut a,"R23A_conflict_refused");click(&mut a,"取消计划修订");assert!(!a.external_pending());assert_eq!(a.doc.imported_motion,old_book);std::fs::remove_file(t).unwrap();
    }
    #[test]
    fn r23a_actual_revision_icon_bilingual_hover_shift_option_release(){
      let mut a=fixture();let t=std::env::temp_dir().join(format!("r23a-help-{}.xer",Uuid::new_v4()));let old=super::super::imported_schedule::tests::xer();std::fs::write(&t,&old).unwrap();a.motion4d_state.external.path=t.display().to_string();click(&mut a,"预览导入计划");click(&mut a,"确认4D场景");let revised=old.replace("2027-01-04 08:00","2027-01-04 09:00");std::fs::write(&t,&revised).unwrap();click(&mut a,"施工模拟");click(&mut a,"预览导入计划");let before=a.doc.imported_motion.clone();
      for en in [false,true]{a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);let mut time=0.;let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,1100.))),time:Some(time),events,modifiers,..Default::default()},|ctx|{egui::SidePanel::left("r23a-hover").exact_width(276.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|a.motion4d_panel(ui));});})};let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
       for _ in 0..8{let _=step(&mut a,vec![],Default::default());}let key="取消计划修订";let h=crate::action_help::lookup(key,en).unwrap();let pos=crate::action_help::test_position(&ctx,key).unwrap();let _=step(&mut a,vec![egui::Event::PointerMoved(pos-egui::vec2(4.,0.))],Default::default());let _=step(&mut a,vec![egui::Event::PointerMoved(pos)],Default::default());for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
       let plain=labels(&step(&mut a,vec![],Default::default()));assert!(plain.contains(&h.title.to_owned()));assert!(!plain.contains(&h.steps.to_owned()));let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}let detailed=labels(&step(&mut a,vec![],mods));for v in [h.function,h.steps,h.example]{assert!(detailed.contains(&v.to_owned()),"missing {v}");}assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.steps.to_owned()));capture(&mut a,if en{"R23A_en_review"}else{"R23A_zh_review"});
      }assert_eq!(a.doc.imported_motion,before);std::fs::remove_file(t).unwrap();
    }
    fn r23b_choose_task(a:&mut EngCraftDesktopApp,label:&str){
      let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
      let frame=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,2150.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.motion4d_panel(ui));});
      for key in ["选择外部活动",label]{for _ in 0..3{let _=frame(a,vec![]);}let o=frame(a,vec![]);let p=o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t)if t.galley.text()==key&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).unwrap_or_else(||panic!("missing task choice {key}"));let _=frame(a,vec![egui::Event::PointerMoved(p)]);for pressed in [true,false]{let _=frame(a,vec![egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}}
    }
    fn r23b_choose_targets(a:&mut EngCraftDesktopApp,ids:&[Uuid]){let space=a.motion_record().unwrap().scenario.space;let es=a.motion_source(space).unwrap();for id in ids{let e=es.iter().find(|e|e.id==*id).unwrap();let key=format!("{} · {:.8}",e.name,e.id.to_string());click(a,&key);}}
    fn r23b_type_last_dx(a:&mut EngCraftDesktopApp,value:&str){
      let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);let frame=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,2150.))),events,modifiers,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.motion4d_panel(ui));});
      for _ in 0..4{let _=frame(a,vec![],Default::default());}let o=frame(a,vec![],Default::default());let head=o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t)if t.galley.text()=="X mm"=>Some(t.pos),_=>None}).unwrap();let mut cells=o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)if t.galley.text()=="0"&&(t.pos.x-head.x).abs()<125.&&t.pos.y>head.y&&t.pos.y<head.y+100.=>Some(t.pos+t.galley.size()*0.5),_=>None}).collect::<Vec<_>>();cells.sort_by(|a,b|a.y.total_cmp(&b.y));let p=*cells.last().unwrap_or_else(||panic!("missing actual X delta cell header={head:?}"));let _=frame(a,vec![egui::Event::PointerMoved(p)],Default::default());for pressed in [true,false]{let _=frame(a,vec![egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}],Default::default());}let m=egui::Modifiers{command:true,ctrl:true,..Default::default()};let _=frame(a,vec![egui::Event::Key{key:egui::Key::A,physical_key:Some(egui::Key::A),pressed:true,repeat:false,modifiers:m},egui::Event::Text(value.into())],m);
    }
    #[test]
    fn r23b_actual_xer_batch_relative_world_paths_atomic_collision_and_ecp(){
      let mut a=fixture();let t=std::env::temp_dir().join(format!("r23b-{}.xer",Uuid::new_v4()));let raw=super::super::imported_schedule::tests::xer();std::fs::write(&t,&raw).unwrap();a.motion4d_state.external.path=t.display().to_string();click(&mut a,"预览导入计划");click(&mut a,"确认4D场景");let src=a.doc.entities.clone();let qty=a.qto.lines.clone();let first=src[0].id;let obstacle=src[1].id;let other=src[2].id;let prior=a.doc.imported_motion.clone();let old=prior.current.as_ref().unwrap();let instant=old.scenario.import.tasks[0].start_second+7200;
      click(&mut a,"新建批量活动绑定");assert!(a.external_pending());r23b_choose_task(&mut a,"UID 101 · A101 移动模块");r23b_choose_targets(&mut a,&[first,other]);click(&mut a,"相对路径移动");click(&mut a,"预览批量活动绑定");assert!(!a.imported_preview_valid());assert!(a.motion4d_state.external.error.as_ref().unwrap().contains("非零"));r23b_type_last_dx(&mut a,"4000");click(&mut a,"预览批量活动绑定");assert!(a.imported_preview_valid(),"{:?}",a.motion4d_state.external.error);assert_eq!(a.doc.imported_motion,prior);let cand=&a.motion4d_state.external.preview.as_ref().unwrap().record.scenario;assert_eq!(cand.actions.len(),2);for (id,x) in [(first,0),(other,6000)]{let action=cand.actions.iter().find(|a|a.target_id==id).unwrap();let ImportedMotionKind::TranslatePath{waypoints}= &action.kind else{panic!()};assert_eq!(waypoints[0].origin.x.to_decimal_mm(),Decimal::from(x));assert_eq!(waypoints[1].origin.x.to_decimal_mm(),Decimal::from(x+4000));assert_eq!(waypoints[1].origin.y.to_decimal_mm(),Decimal::ZERO);assert_eq!(action.task_key,"101");}
      a.motion4d_state.external.instant=Some(instant);let scene=a.external_scene().unwrap();assert_eq!(scene.iter().find(|e|e.id==first).unwrap().origin.x.to_decimal_mm(),dec!(2000));assert_eq!(scene.iter().find(|e|e.id==other).unwrap().origin.x.to_decimal_mm(),dec!(8000));capture(&mut a,"R23B_batch_preview");click(&mut a,"确认批量活动绑定");assert_eq!(a.doc.imported_motion.revision,prior.revision+1);assert_eq!(a.doc.imported_motion.history.last(),Some(old));assert_eq!(a.motion_record().unwrap().scenario.actions.len(),2);assert_eq!(a.doc.entities,src);assert_eq!(a.qto.lines,qty);
      a.motion4d_state.external.instant=Some(instant);click(&mut a,"碰撞检测");click(&mut a,"运行静态碰撞检测");assert_eq!(a.motion4d_state.external.static_result.as_ref().unwrap().findings.len(),1);assert_eq!(a.motion4d_state.external.static_result.as_ref().unwrap().findings[0].overlap_m3,dec!(1));capture(&mut a,"R23B_static_mid");click(&mut a,"动态");a.motion4d_state.external.step_seconds="3600".into();click(&mut a,"运行动态路径碰撞扫描");let scan=a.current_dynamic_scan().unwrap();assert_eq!(scan.findings.len(),1);assert_eq!(scan.findings[0].second,instant);assert!(scan.sweep.as_ref().unwrap().needs_review());capture(&mut a,"R23B_dynamic");let before=a.doc.imported_motion.clone();click(&mut a,"施工模拟");click(&mut a,"动作与路径");click(&mut a,"新建批量活动绑定");r23b_choose_task(&mut a,"UID 101 · A101 移动模块");r23b_choose_targets(&mut a,&[first,obstacle]);click(&mut a,"预览批量活动绑定");assert!(a.motion4d_state.external.error.as_ref().unwrap().contains("重复"));assert_eq!(a.doc.imported_motion,before);capture(&mut a,"R23B_duplicate_refuse");assert!(a.external_dynamic().is_err());click(&mut a,"取消批量活动绑定");assert!(a.current_dynamic_scan().is_ok());assert_eq!(a.doc.imported_motion,before);let ecp=pack_ecp_bundle(&a.export_snapshot()).unwrap();let reopen=unpack_ecp_bundle(&ecp).unwrap().1;assert_eq!(reopen.imported_motion,before);assert!(rebind::book_integrity(&reopen.imported_motion));assert_eq!(std::fs::read_to_string(&t).unwrap(),raw);
      if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let dir=std::path::PathBuf::from(dir);std::fs::write(dir.join("R23B_actual.ecp"),ecp).unwrap();for (n,v) in a.imported_source_files().unwrap(){std::fs::write(dir.join(format!("R23B_{n}")),v).unwrap();}}std::fs::remove_file(t).unwrap();
    }
    #[test]
    fn r23b_actual_xml_batch_install_remove_and_stale_cancel(){
      let mut a=fixture();let t=std::env::temp_dir().join(format!("r23b-{}.xml",Uuid::new_v4()));let raw=super::super::imported_schedule::tests::XML;std::fs::write(&t,raw).unwrap();a.motion4d_state.external.path=t.display().to_string();click(&mut a,"预览导入计划");click(&mut a,"确认4D场景");let ids=[a.doc.entities[0].id,a.doc.entities[2].id];let orig=a.doc.imported_motion.clone();let es=a.doc.entities.clone();let tasks=orig.current.as_ref().unwrap().scenario.import.tasks.clone();click(&mut a,"新建批量活动绑定");r23b_choose_task(&mut a,"UID 101 · 1 移动模块");r23b_choose_targets(&mut a,&ids);click(&mut a,"预览批量活动绑定");assert!(a.imported_preview_valid());a.doc.revision+=1;assert!(!a.imported_preview_valid());assert!(a.commit_motion().is_err());click(&mut a,"取消批量活动绑定");a.doc.revision-=1;assert_eq!(a.doc.imported_motion,orig);
      click(&mut a,"新建批量活动绑定");r23b_choose_task(&mut a,"UID 101 · 1 移动模块");r23b_choose_targets(&mut a,&ids);click(&mut a,"预览批量活动绑定");click(&mut a,"确认批量活动绑定");a.motion4d_state.external.instant=Some(tasks[0].finish_second-1);assert!(a.external_scene().unwrap().iter().all(|e|!ids.contains(&e.id)));a.motion4d_state.external.instant=Some(tasks[0].finish_second);assert_eq!(a.external_scene().unwrap().iter().filter(|e|ids.contains(&e.id)).count(),2);capture(&mut a,"R23B_xml_install_finish");
      click(&mut a,"动作与路径");click(&mut a,"新建批量活动绑定");r23b_choose_task(&mut a,"UID 102 · 2 安装设备");r23b_choose_targets(&mut a,&ids);click(&mut a,"拆除完工隐藏");click(&mut a,"预览批量活动绑定");assert!(a.imported_preview_valid(),"{:?}",a.motion4d_state.external.error);click(&mut a,"确认批量活动绑定");let m=a.motion_record().unwrap();assert_eq!(m.scenario.actions.len(),4);assert_eq!(m.scenario.actions.iter().filter(|x|matches!(x.kind,ImportedMotionKind::RemoveAtFinish)).count(),2);a.motion4d_state.external.instant=Some(tasks[1].finish_second-1);assert_eq!(a.external_scene().unwrap().iter().filter(|e|ids.contains(&e.id)).count(),2);a.motion4d_state.external.instant=Some(tasks[1].finish_second);assert!(a.external_scene().unwrap().iter().all(|e|!ids.contains(&e.id)));capture(&mut a,"R23B_xml_remove_finish");assert_eq!(a.doc.entities,es);let ecp=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,doc)=unpack_ecp_bundle(&ecp).unwrap();assert_eq!(doc.imported_motion,a.doc.imported_motion);if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){std::fs::write(std::path::PathBuf::from(dir).join("R23B_XML_actual.ecp"),ecp).unwrap();}assert_eq!(std::fs::read_to_string(&t).unwrap(),raw);std::fs::remove_file(t).unwrap();
    }
    #[test]
    fn r23b_actual_assembly_occurrence_batch_distinct_source_identity_and_stale(){
      let mut a=fixture();a.doc.entities.truncate(1);a.recompute_all();let e=a.doc.entities[0].clone();let q=a.qto.lines.clone();a.switch_module(ModuleId::Assembly);a.selected_id=Some(e.id);actual_pattern(&mut a,"6000");let original=a.instance_scene_for_motion().unwrap();let ids=[original[0].id,original[1].id];assert!(ids[0]!=ids[1]&&!ids.contains(&e.id));let assembly=a.doc.assembly_instances.clone();a.switch_module(ModuleId::Motion4D);a.motion4d_state.external.space=MotionSpace::Assembly;let p=std::env::temp_dir().join(format!("r23b-assembly-{}.xer",Uuid::new_v4()));let raw=super::super::imported_schedule::tests::xer();std::fs::write(&p,&raw).unwrap();a.motion4d_state.external.path=p.display().to_string();click(&mut a,"预览导入计划");click(&mut a,"确认4D场景");click(&mut a,"新建批量活动绑定");r23b_choose_task(&mut a,"UID 101 · A101 移动模块");r23b_choose_targets(&mut a,&ids);click(&mut a,"相对路径移动");r23b_type_last_dx(&mut a,"4000");click(&mut a,"预览批量活动绑定");assert!(a.imported_preview_valid());click(&mut a,"确认批量活动绑定");let r=a.motion_record().unwrap();assert_eq!(r.scenario.space,MotionSpace::Assembly);assert_eq!(r.scenario.actions.iter().map(|a|a.target_id).collect::<BTreeSet<_>>(),ids.into_iter().collect());let inst=r.scenario.import.tasks[0].start_second+7200;a.motion4d_state.external.instant=Some(inst);let poses=a.external_scene().unwrap();for p in &original{let now=poses.iter().find(|x|x.id==p.id).unwrap();assert_eq!(now.origin.x.to_decimal_mm(),p.origin.x.to_decimal_mm()+dec!(2000));}assert_eq!(a.doc.assembly_instances,assembly);assert_eq!(a.doc.entities,vec![e.clone()]);assert_eq!(a.qto.lines,q);capture(&mut a,"R23B_instances_world_mid");click(&mut a,"碰撞检测");click(&mut a,"运行静态碰撞检测");assert!(a.motion4d_state.external.static_result.as_ref().unwrap().findings.is_empty());click(&mut a,"动态");a.motion4d_state.external.step_seconds="3600".into();click(&mut a,"运行动态路径碰撞扫描");assert!(a.external_completion_check().is_ok());let prior=a.doc.imported_motion.clone();let ecp=pack_ecp_bundle(&a.export_snapshot()).unwrap();let(_,doc)=unpack_ecp_bundle(&ecp).unwrap();assert_eq!(doc.imported_motion,prior);assert_eq!(doc.assembly_instances,assembly);if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){std::fs::write(std::path::PathBuf::from(dir).join("R23B_ASSEMBLY_actual.ecp"),ecp).unwrap();}a.switch_module(ModuleId::Assembly);a.instance_pick(ids[0]);actual_pattern(&mut a,"3000");a.switch_module(ModuleId::Motion4D);assert!(a.motion_record().is_none());assert_eq!(a.doc.imported_motion,prior);assert!(a.external_completion_check().is_err());capture(&mut a,"R23B_instances_stale");std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn r23b_actual_batch_icon_bilingual_hover_shift_option_release(){
      let mut a=fixture();let t=std::env::temp_dir().join(format!("r23b-help-{}.xer",Uuid::new_v4()));std::fs::write(&t,super::super::imported_schedule::tests::xer()).unwrap();a.motion4d_state.external.path=t.display().to_string();click(&mut a,"预览导入计划");click(&mut a,"确认4D场景");click(&mut a,"新建批量活动绑定");let prior=a.doc.imported_motion.clone();
      for en in [false,true]{a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);let mut time=0.;let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,1100.))),time:Some(time),events,modifiers,..Default::default()},|ctx|{egui::SidePanel::left("r23b-hover").exact_width(276.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|a.motion4d_panel(ui));});})};let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
       for _ in 0..8{let _=step(&mut a,vec![],Default::default());}let key="取消批量活动绑定";let h=crate::action_help::lookup(key,en).unwrap();let pos=crate::action_help::test_position(&ctx,key).unwrap();let _=step(&mut a,vec![egui::Event::PointerMoved(pos-egui::vec2(4.,0.))],Default::default());let _=step(&mut a,vec![egui::Event::PointerMoved(pos)],Default::default());for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
       let plain=labels(&step(&mut a,vec![],Default::default()));assert!(plain.contains(&h.title.to_owned()));assert!(!plain.contains(&h.steps.to_owned()));let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}let detailed=labels(&step(&mut a,vec![],mods));for v in [h.function,h.steps,h.example]{assert!(detailed.contains(&v.to_owned()),"missing {v}");}assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.steps.to_owned()));capture(&mut a,if en{"R23B_en_batch"}else{"R23B_zh_batch"});
      }assert_eq!(a.doc.imported_motion,prior);std::fs::remove_file(t).unwrap();
    }
    fn fill_assembly_field(a:&mut EngCraftDesktopApp,label:&str,value:&str){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,2150.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.assembly_panel(ui));});
        let _=run(a,vec![]);let out=run(a,vec![]);
        let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label=>Some(t.pos+egui::vec2(t.galley.size().x+35.,t.galley.size().y*0.5)),_=>None}).unwrap_or_else(||panic!("missing assembly input {label}"));
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
        let modifiers=egui::Modifiers{command:true,ctrl:true,..Default::default()};
        let _=run(a,vec![egui::Event::Key{key:egui::Key::A,physical_key:Some(egui::Key::A),pressed:true,repeat:false,modifiers},egui::Event::Text(value.into())]);
    }
    fn actual_pattern(a:&mut EngCraftDesktopApp,pitch:&str){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::compact_ui_tests::full_click(a,&ctx,"线性阵列");
        assert!(a.instance_pattern_pending());fill_assembly_field(a,"总数（含基准）","2");fill_assembly_field(a,"有符号间距 mm",pitch);
        click_surface(a,"预览阵列/镜像",EngCraftDesktopApp::assembly_panel);click_surface(a,"确认实例事务",EngCraftDesktopApp::assembly_panel);
        assert!(!a.instance_has_pending_preview());
    }
    fn r07_imported_fixture(a:&mut EngCraftDesktopApp,xml:bool)->std::path::PathBuf{
        let p=std::env::temp_dir().join(format!("r07-{}.{}",Uuid::new_v4(),if xml{"xml"}else{"xer"}));
        let data=if xml{super::super::imported_schedule::tests::XML.to_owned()}else{super::super::imported_schedule::tests::xer()};
        std::fs::write(&p,&data).unwrap();a.motion4d_state.external.path=p.display().to_string();
        click(a,"预览导入计划");click(a,"确认4D场景");
        let u=&mut a.motion4d_state.external;u.selected_task=Some("101".into());u.target=Some(a.doc.entities[0].id);u.waypoints="0,0,0,0\n100,4000,0,0".into();u.action_mode=ActionMode::Move;
        click(a,"预览动作与路径");click(a,"确认4D场景");click(a,"动态");click(a,"运行动态路径碰撞扫描");
        p
    }
    fn r07_menu(a:&mut EngCraftDesktopApp,ctx:&egui::Context,label:&str){
        use crate::compact_ui_tests::full_click;
        let (file,export)=if a.ui_lang==UiLang::EnUs{("File","Export")}else{("文件","导出")};
        full_click(a,ctx,file);full_click(a,ctx,export);full_click(a,ctx,label);
    }
    #[test]
    fn r07_actual_file_delivery_no_silent_legacy(){
        let mut a=fixture();a.doc.entities.truncate(1);a.recompute_all();let p=r07_imported_fixture(&mut a,false);assert!(a.external_completion_check().is_ok());
        a.switch_module(ModuleId::Features);let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        r07_menu(&mut a,&ctx,"全套工程交付包");
        assert!(!a.export_dir.exists(),"delivery entry must preview scope first, never immediately release a legacy schedule");
        assert!(a.delivery_preview.is_some());crate::compact_ui_tests::capture_context(&mut a,&ctx,"R07_zh_imported_work_preview");
        crate::compact_ui_tests::full_click(&mut a,&ctx,"导出内部审阅交付包");assert!(!a.export_dir.exists());
        crate::compact_ui_tests::full_click(&mut a,&ctx,"导出工作参考包");
        let dir=r07_package(&a,"work-reference");let manifest=r07_validate_manifest(&dir,"WORK_REFERENCE");
        assert_eq!(manifest["assessment"]["source_status"],"CURRENT");assert!(manifest["assessment"]["release_blockers"].as_array().unwrap().len()>0);
        let source=a.doc.imported_motion.current.as_ref().unwrap();
        let csv=std::fs::read_to_string(dir.join("imported-motion-source-dates.csv")).unwrap();
        assert!(csv.contains("2027-01-04 08:00:00,2027-01-04 12:00:00"));assert!(csv.contains("ActivityUID"));assert!(csv.contains(&source.scenario.import.source_sha256));assert!(csv.contains("P6-XER"));
        let json:serde_json::Value=serde_json::from_slice(&std::fs::read(dir.join("imported-motion-source-reference.json")).unwrap()).unwrap();
        assert_eq!(json["scene"],serde_json::to_value(source).unwrap());assert_eq!(json["scene"]["scenario"]["actions"][0]["target_id"],a.doc.entities[0].id.to_string());
        assert_eq!(json["scene"]["scenario"]["actions"][0]["task_key"],"101");assert_eq!(json["source_format"],"P6-XER");
        // Independent source export from Model, not the 07 module, uses identical bytes.
        r07_menu(&mut a,&ctx,"施工计划来源 / 旧构件时段");
        for name in ["imported-motion-source-dates.csv","imported-motion-source-reference.json"]{assert_eq!(std::fs::read(a.export_dir.join(name)).unwrap(),std::fs::read(dir.join(name)).unwrap());}
        assert!(!a.export_dir.join("schedule_4d_gantt.csv").exists());assert!(!a.export_dir.join("legacy-component-timing-reference.csv").exists());
        // Changed source breaks preview and omits schedule from work output; old archive stays in ECP.
        r07_menu(&mut a,&ctx,"全套工程交付包");a.doc.entities[0].dims.length=FixedLength::from_mm(1001);a.recompute_all();
        crate::compact_ui_tests::full_click(&mut a,&ctx,"导出工作参考包");assert_eq!(r07_packages(&a).len(),1);
        crate::compact_ui_tests::full_click(&mut a,&ctx,"刷新交付预览");crate::compact_ui_tests::capture_context(&mut a,&ctx,"R07_zh_stale_source");
        crate::compact_ui_tests::full_click(&mut a,&ctx,"导出工作参考包");assert_eq!(r07_packages(&a).len(),2);
        let stale=r07_packages(&a).into_iter().find(|f|*f!=dir).unwrap();let m=r07_validate_manifest(&stale,"WORK_REFERENCE");
        assert_eq!(m["assessment"]["source_status"],"STALE");assert!(!stale.join("imported-motion-source-dates.csv").exists());assert!(!stale.join("imported-motion-source-reference.json").exists());
        let (_,read)=unpack_ecp_bundle(&std::fs::read(stale.join("project.ecp")).unwrap()).unwrap();assert_eq!(read.imported_motion,a.doc.imported_motion);
        // Old independent export cannot overwrite its last valid bytes after source goes stale.
        let prior=std::fs::read(a.export_dir.join("imported-motion-source-dates.csv")).unwrap();r07_menu(&mut a,&ctx,"施工计划来源 / 旧构件时段");assert_eq!(std::fs::read(a.export_dir.join("imported-motion-source-dates.csv")).unwrap(),prior);
        std::fs::remove_dir_all(&a.export_dir).unwrap();std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn r07_actual_pending_delivery_not_written(){
        let mut a=fixture();let mut e=a.doc.entities[0].clone();e.id=Uuid::new_v4();a.stage("Synthetic pending candidate".into(),vec![e]);assert!(!a.collaboration_pending().is_empty());
        a.switch_module(ModuleId::Features);let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        r07_menu(&mut a,&ctx,"施工计划来源 / 旧构件时段");assert!(!a.export_dir.exists());
        r07_menu(&mut a,&ctx,"全套工程交付包");
        assert!(!a.export_dir.exists(),"pending candidate must block delivery before any package is written");
        crate::compact_ui_tests::capture_context(&mut a,&ctx,"R07_zh_pending_block");
        crate::compact_ui_tests::full_click(&mut a,&ctx,"导出工作参考包");assert!(!a.export_dir.exists());
        crate::compact_ui_tests::full_click(&mut a,&ctx,"取消交付预览");assert!(!a.collaboration_pending().is_empty());
        crate::compact_ui_tests::full_click(&mut a,&ctx,"取消");assert!(a.collaboration_pending().is_empty());
        a.doc.entities[0].classification=TagClassification::Draft;a.recompute_all();
        // The root FeatureManager's actual context button opens the same preview.
        let title=format!("{} · R{}",a.doc.project_name,a.doc.revision);
        crate::compact_ui_tests::full_right_click(&mut a,&ctx,&title);
        crate::compact_ui_tests::full_click(&mut a,&ctx,"导出工程交付包");assert!(a.delivery_preview.is_some());
        a.ui_lang=UiLang::EnUs;crate::compact_ui_tests::capture_context(&mut a,&ctx,"R07_en_no_external_plan");
        crate::compact_ui_tests::full_click(&mut a,&ctx,"Export work reference");let dir=r07_package(&a,"work-reference");let m=r07_validate_manifest(&dir,"WORK_REFERENCE");assert_eq!(m["assessment"]["source_status"],"MISSING");assert!(m["assessment"]["draft_count"].as_u64().unwrap()>0);assert!(!dir.join("imported-motion-source-dates.csv").exists());
        // Explicit standalone compatibility output is labeled as legacy reference.
        r07_menu(&mut a,&ctx,"Construction source / legacy component timing");let csv=std::fs::read_to_string(a.export_dir.join("legacy-component-timing-reference.csv")).unwrap();assert!(csv.starts_with("ReferenceScope,PBS"));assert!(csv.contains("LEGACY_COMPONENT_TIMING_NOT_IMPORTED_PLAN"));assert!(!a.export_dir.join("schedule_4d_gantt.csv").exists());std::fs::remove_dir_all(&a.export_dir).unwrap();
    }
    fn r07_packages(a:&EngCraftDesktopApp)->Vec<std::path::PathBuf>{
        std::fs::read_dir(&a.export_dir).into_iter().flatten().flatten().filter_map(|e|if e.path().is_dir(){Some(e.path())}else{None}).collect()
    }
    fn r07_package(a:&EngCraftDesktopApp,stem:&str)->std::path::PathBuf{
        let dirs=r07_packages(a);assert_eq!(dirs.len(),1,"{:?}",a.status_toast);let dir=dirs[0].clone();assert!(dir.file_name().unwrap().to_string_lossy().starts_with(stem));dir
    }
    fn r07_validate_manifest(dir:&std::path::Path,kind:&str)->serde_json::Value{
        let m:serde_json::Value=serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();assert_eq!(m["issue_class"],kind);assert_eq!(m["certification"],false);
        for f in m["files"].as_array().unwrap(){let bytes=std::fs::read(dir.join(f["name"].as_str().unwrap())).unwrap();assert_eq!(bytes.len() as u64,f["size_bytes"].as_u64().unwrap());assert_eq!(eng_bundle::sha256_bytes(&bytes),f["sha256"].as_str().unwrap());}
        assert_eq!(std::fs::read_dir(dir).unwrap().count(),m["files"].as_array().unwrap().len()+1);assert!(!dir.join("schedule.csv").exists());
        m
    }
    #[test]
    fn r07_actual_current_collision_work_not_reviewed(){
        let mut a=fixture();a.doc.entities.truncate(2);a.recompute_all();let p=r07_imported_fixture(&mut a,false);
        assert!(a.external_completion_check().is_err());assert!(a.motion4d_state.external.dynamic.as_ref().unwrap().findings.iter().any(|f|f.overlap_m3==dec!(1)));
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);a.switch_module(ModuleId::Features);a.ui_lang=UiLang::EnUs;
        r07_menu(&mut a,&ctx,"Complete delivery package");crate::compact_ui_tests::capture_context(&mut a,&ctx,"R07_en_collision_block");
        crate::compact_ui_tests::full_click(&mut a,&ctx,"Export internal reviewed delivery");assert!(!a.export_dir.exists());
        crate::compact_ui_tests::full_click(&mut a,&ctx,"Export work reference");let dir=r07_package(&a,"work-reference");let m=r07_validate_manifest(&dir,"WORK_REFERENCE");
        assert_eq!(m["assessment"]["source_status"],"CURRENT");assert!(m["assessment"]["release_blockers"].as_array().unwrap().iter().any(|r|r.as_str().unwrap_or("").contains("采样存在碰撞")));
        let json:serde_json::Value=serde_json::from_slice(&std::fs::read(dir.join("imported-motion-source-reference.json")).unwrap()).unwrap();assert!(!json["runtime_evidence"]["dynamic_sample_scan"]["findings"].as_array().unwrap().is_empty());
        std::fs::remove_dir_all(&a.export_dir).unwrap();std::fs::remove_file(p).unwrap();
    }
    fn r07_fill_drawing_number(a:&mut EngCraftDesktopApp){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(400.,1100.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.drawing_palette(ui));});
        let _=run(a,vec![]);let o=run(a,vec![]);
        let pos=o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()=="图号 / 制图人"=>Some(t.pos+egui::vec2(25.,t.galley.size().y+10.)),_=>None}).unwrap();
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
        let _=run(a,vec![egui::Event::Text("R07-GA-001".into())]);
        assert!(!a.audit_sheet_basis().1.iter().any(|v|v.contains("缺少图号")),"{:?}",a.audit_sheet_basis().1);
    }
    #[test]
    fn r07_actual_xml_reviewed_delivery_roundtrip(){
        let mut a=EngCraftDesktopApp::blank();let src=seed::build_seed_project();let mut e=src.entities.iter().find(|e|e.category==EntityCategory::BimWall).unwrap().clone();
        e.id=Uuid::new_v4();e.name="Reviewed synthetic wall".into();e.dims=ExactDimension3D::from_mm(1000,1000,1000);e.origin=FixedPoint3D::ORIGIN;e.cylinder=None;e.openings.clear();e.param_bindings=Default::default();e.property_overrides.clear();
        let mut m=src.property_library.get("mat-concrete-c35").unwrap().clone();m.id="synthetic-delivery".into();m.name="Finnish ready-mix C35/45 concrete only".into();m.physical.density_kg_m3=dec!(2000);m.cost.unit="m3".into();m.cost.currency=Currency::USD;m.cost.labor_rate=Decimal::ZERO;m.cost.material_rate=dec!(100);m.cost.plant_rate=Decimal::ZERO;m.cost.subcontract_rate=Decimal::ZERO;m.cost.wastage_pct=Decimal::ZERO;m.carbon.embodied_carbon_kgco2e_per_unit=dec!(336);eng_props::carbon_source::bind(&mut m,"FI-SYKE-1.01.012-7000001107","Synthetic Finnish project: ready-mix C35/45 concrete only, no reinforcement in this model").unwrap();e.property_id=Some(m.id.clone());a.doc.property_library.profiles.insert(m.id.clone(),m);
        if let TagClassification::Classified{ref mut cbs,..}=e.classification{cbs.unit="m3".into();cbs.composite_recipe=None;}
        a.doc.entities=vec![e];a.doc.costing_config.display_currency=Currency::USD;a.doc.costing_config.fee_items.clear();a.recompute_all();
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);a.switch_module(ModuleId::Drawing2D);crate::compact_ui_tests::full_click(&mut a,&ctx,"标准三视图");
        assert!(a.has_visible_drawing_geometry());r07_fill_drawing_number(&mut a);a.switch_module(ModuleId::Motion4D);let p=r07_imported_fixture(&mut a,true);assert!(a.external_completion_check().is_ok());
        click_surface(&mut a,"完成并继续  ›",EngCraftDesktopApp::flow_bar);assert_eq!(a.doc.workflow.steps[6],eng_bundle::StepStatus::Done);
        a.switch_module(ModuleId::Audit);click_surface(&mut a,"生成审计预览",EngCraftDesktopApp::audit_snapshot_panel);
        click_surface(&mut a,"冻结审计证据",EngCraftDesktopApp::audit_snapshot_panel);assert_eq!(a.doc.audit_snapshots.len(),1);let frozen=a.doc.audit_snapshots[0].clone();
        assert!(a.audit_completion_check().is_ok(),"{:?} · {:?}",a.audit_completion_check(),a.audit_payload()["findings"]);
        click_surface(&mut a,"完成并继续  ›",EngCraftDesktopApp::flow_bar);assert_eq!(a.doc.workflow.steps[9],eng_bundle::StepStatus::Done);
        a.switch_module(ModuleId::Features);a.ui_lang=UiLang::EnUs;r07_menu(&mut a,&ctx,"Complete delivery package");crate::compact_ui_tests::capture_context(&mut a,&ctx,"R07_en_reviewed_ready");
        crate::compact_ui_tests::full_click(&mut a,&ctx,"Export internal reviewed delivery");let dir=r07_package(&a,"internal-reviewed");let m=r07_validate_manifest(&dir,"INTERNAL_REVIEWED");
        assert_eq!(m["assessment"]["source"]["format"],"MS-Project-XML");assert_eq!(m["assessment"]["source"]["unlinked_tasks"],1);assert_eq!(m["frozen_audit_sha256"],frozen["sha256"]);assert!(m["assessment"]["release_blockers"].as_array().unwrap().is_empty());
        let csv=std::fs::read_to_string(dir.join("imported-motion-source-dates.csv")).unwrap();assert!(csv.contains("MS-Project-XML"));assert!(csv.contains("2027-01-04 08:00:00,2027-01-04 12:00:00"));
        let (_,d)=unpack_ecp_bundle(&std::fs::read(dir.join("project.ecp")).unwrap()).unwrap();assert_eq!(d.audit_snapshots[0],frozen);assert_eq!(d.imported_motion,a.doc.imported_motion);
        assert_eq!(a.doc.audit_snapshots[0],frozen);assert_eq!(a.qto.lines.len(),1);assert_eq!(a.cost.grand_total_incl_tax,dec!(100));
        // R15: the same otherwise releasable current imported scene and drawing,
        // now with a lower carbon cap. The pinned source remains 0.336 t;
        // cap 0.3359 t requires REVIEW and isolates the new blocker.
        a.ui_lang=UiLang::ZhCn;
        a.doc.audit_rules.push(eng_constraints::CustomRuleSpec{id:"r15-delivery-carbon-cap".into(),title:"R15 Carbon cap".into(),metric:"total_carbon_tco2e".into(),max_limit:dec!(0.3359),version:1,unit:"tCO2e".into(),evidence:"Synthetic project threshold, not certification".into(),enabled:true});
        a.recompute_all();assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.336));assert_eq!(a.cost.carbon_threshold_tco2e(),Some(dec!(0.336)));assert!(a.external_completion_check().is_ok());
        assert_eq!(a.doc.workflow.steps[9],eng_bundle::StepStatus::Pending);assert_eq!(a.doc.workflow.steps[6],eng_bundle::StepStatus::Done);
        a.switch_module(ModuleId::Audit);click_surface(&mut a,"生成审计预览",EngCraftDesktopApp::audit_snapshot_panel);
        click_surface(&mut a,"冻结审计证据",EngCraftDesktopApp::audit_snapshot_panel);
        let fresh=a.audit_payload();let rows=fresh["findings"].as_array().unwrap();let blockers=rows.iter().filter(|r|matches!(r["status"].as_str(),Some("REVIEW"|"BLOCKED"))).collect::<Vec<_>>();
        assert_eq!(blockers.len(),1,"{blockers:?}");assert_eq!(blockers[0]["code"],"project_rules");assert!(a.audit_completion_check().is_err());assert_eq!(a.doc.audit_snapshots[0],frozen);
        click_surface(&mut a,"完成并继续  ›",EngCraftDesktopApp::flow_bar);assert_eq!(a.doc.workflow.steps[9],eng_bundle::StepStatus::Pending);
        a.switch_module(ModuleId::Features);r07_menu(&mut a,&ctx,"全套工程交付包");crate::compact_ui_tests::capture_context(&mut a,&ctx,"R15_zh_delivery_block");
        crate::compact_ui_tests::full_click(&mut a,&ctx,"导出内部审阅交付包");assert_eq!(r07_packages(&a).len(),1);assert_eq!(a.doc.audit_snapshots[0],frozen);
        crate::compact_ui_tests::full_click(&mut a,&ctx,"取消交付预览");
        // R16A: a loose numeric cap alone and a URL are not authority.
        a.doc.audit_rules[0].max_limit=dec!(0.4);let profile=a.doc.property_library.profiles.get_mut("synthetic-delivery").unwrap();
        profile.custom.remove(eng_props::carbon_source::KEY);profile.custom.insert("engos.source.reference".into(),eng_props::carbon_source::DATA_URL.into());
        a.recompute_all();assert!(!a.cost.carbon_authority_complete());assert_eq!(a.cost.carbon_threshold_tco2e(),Some(dec!(0.336)));assert!(a.external_completion_check().is_ok());
        assert!(a.constraints.checks.iter().find(|c|c.id=="r15-delivery-carbon-cap").unwrap().passed);
        let fresh=a.audit_payload();for code in ["carbon","project_rules"]{assert_eq!(fresh["findings"].as_array().unwrap().iter().find(|f|f["code"]==code).unwrap()["status"],"REVIEW");}
        a.switch_module(ModuleId::Audit);click_surface(&mut a,"生成审计预览",EngCraftDesktopApp::audit_snapshot_panel);
        click_surface(&mut a,"冻结审计证据",EngCraftDesktopApp::audit_snapshot_panel);assert!(a.audit_completion_check().is_err());assert_eq!(a.doc.audit_snapshots[0],frozen);
        a.switch_module(ModuleId::Features);r07_menu(&mut a,&ctx,"全套工程交付包");crate::compact_ui_tests::capture_context(&mut a,&ctx,"R16A_zh_authority_delivery_block");
        crate::compact_ui_tests::full_click(&mut a,&ctx,"导出内部审阅交付包");assert_eq!(r07_packages(&a).len(),1);crate::compact_ui_tests::full_click(&mut a,&ctx,"取消交付预览");
        // New interval invalidates live audit and formal release, never historical bytes.
        a.ui_lang=UiLang::ZhCn;a.switch_module(ModuleId::Motion4D);click(&mut a,"动态");edit_step(&mut a,"3600","7200",1);
        a.switch_module(ModuleId::Features);r07_menu(&mut a,&ctx,"全套工程交付包");crate::compact_ui_tests::capture_context(&mut a,&ctx,"R07_zh_audit_stale_block");
        crate::compact_ui_tests::full_click(&mut a,&ctx,"导出内部审阅交付包");assert_eq!(r07_packages(&a).len(),1);assert_eq!(a.doc.audit_snapshots[0],frozen);
        crate::compact_ui_tests::full_click(&mut a,&ctx,"取消交付预览");std::fs::remove_dir_all(&a.export_dir).unwrap();std::fs::remove_file(p).unwrap();
    }
    impl EngCraftDesktopApp{
        pub(crate) fn r17e_test_import_static_scene(&mut self){
            // Real XER import and actual explicitly supplied synthetic motion path.
            self.switch_module(ModuleId::Motion4D);self.motion4d_state.external.space=MotionSpace::Assembly;
            let p=std::env::temp_dir().join(format!("r17e-{}.xer",Uuid::new_v4()));
            std::fs::write(&p,super::super::imported_schedule::tests::xer()).unwrap();self.motion4d_state.external.path=p.display().to_string();
            click(self,"预览导入计划");click(self,"确认4D场景");
            let id=self.instance_scene_for_motion().unwrap()[0].id;
            let u=&mut self.motion4d_state.external;u.selected_task=Some("101".into());u.target=Some(id);u.waypoints="0,1000,0,0\n100,-3000,0,0".into();u.action_mode=ActionMode::Move;
            click(self,"预览动作与路径");click(self,"确认4D场景");
            click(self,"动态");click(self,"运行动态路径碰撞扫描");
            assert!(self.external_completion_check().is_ok());assert_eq!(self.motion_record().unwrap().scenario.space,MotionSpace::Assembly);
            self.switch_module(ModuleId::Assembly);std::fs::remove_file(p).unwrap();
        }
        pub(crate) fn r17e_test_assert_motion_stale(&mut self){
            self.switch_module(ModuleId::Motion4D);assert!(self.motion_record().is_none());assert!(self.external_completion_check().is_err());
            assert!(self.external_audit_evidence()["dynamic_sample_scan"].is_null());assert_eq!(self.external_audit_evidence()["state"],"stale_or_invalid_import");
            capture(self,"R17E_zh_4d_stale");self.switch_module(ModuleId::Assembly);
        }
    }
    #[test]
    fn r06_actual_ribbon_rebind_add_rotate_delete_and_reopen(){
        let mut a=fixture();a.doc.entities.truncate(1);a.recompute_all();let source=a.doc.entities[0].clone();
        a.switch_module(ModuleId::Assembly);a.selected_id=Some(source.id);actual_pattern(&mut a,"6000");
        let s=a.instance_scene_for_motion().unwrap();assert_eq!(s.len(),2);let ai=s[0].id;let bi=s[1].id;
        assert_eq!(s[0].origin.x.to_decimal_mm(),dec!(0));assert_eq!(s[1].origin.x.to_decimal_mm(),dec!(6000));
        a.switch_module(ModuleId::Motion4D);a.motion4d_state.external.space=MotionSpace::Assembly;
        let p=std::env::temp_dir().join(format!("r06-{}.xer",Uuid::new_v4()));
        let raw=super::super::imported_schedule::tests::xer();
        let data=raw.lines().filter(|l|!l.starts_with("%R\t100\t102\t")).collect::<Vec<_>>().join("\n").replace("2027-01-04 08:00\t2027-01-04 12:00","2027-01-04 08:00:00\t2027-01-04 08:00:10");
        std::fs::write(&p,&data).unwrap();a.motion4d_state.external.path=p.display().to_string();
        click(&mut a,"预览导入计划");click(&mut a,"确认4D场景");
        let u=&mut a.motion4d_state.external;u.selected_task=Some("101".into());u.target=Some(ai);u.waypoints="0,0,0,0\n100,4000,0,0".into();u.action_mode=ActionMode::Move;
        click(&mut a,"预览动作与路径");click(&mut a,"确认4D场景");click(&mut a,"动态");
        edit_step(&mut a,"3600","5",1);click(&mut a,"运行动态路径碰撞扫描");
        assert!(a.external_completion_check().is_ok());let coarse=a.motion4d_state.external.dynamic.as_ref().unwrap();assert_eq!(coarse.frames,3);assert_eq!(coarse.pairs,3);assert!(coarse.findings.is_empty());capture(&mut a,"R06_zh_original_motion");
        let old=a.doc.imported_motion.clone();let original=old.current.as_ref().unwrap().clone();let action=original.scenario.actions[0].clone();assert_eq!(original.scenario.scene_members.len(),2);
        a.switch_module(ModuleId::Audit);click_surface(&mut a,"生成审计预览",EngCraftDesktopApp::audit_snapshot_panel);click_surface(&mut a,"冻结审计证据",EngCraftDesktopApp::audit_snapshot_panel);let frozen=a.doc.audit_snapshots[0].clone();
        a.switch_module(ModuleId::Assembly);a.instance_pick(ai);actual_pattern(&mut a,"2000");
        let new=a.instance_scene_for_motion().unwrap();assert_eq!(new.len(),3);let ci=new.iter().find(|e|e.id!=ai&&e.id!=bi).unwrap().id;assert_eq!(new.iter().find(|e|e.id==ci).unwrap().origin.x.to_decimal_mm(),dec!(2000));
        assert_eq!(a.doc.imported_motion,old);a.switch_module(ModuleId::Motion4D);
        assert!(a.motion_record().is_none());assert!(a.external_scene().unwrap().is_empty());assert!(a.external_completion_check().is_err());assert!(a.external_audit_evidence()["dynamic_sample_scan"].is_null());
        capture(&mut a,"R06_zh_stale_scene");
        // Construct a byte-compatible pre-R06 record, which lacked per-member orientation.
        let mut legacy_doc=a.export_snapshot();let mut legacy=old.clone();
        for r in legacy.history.iter_mut().chain(legacy.current.iter_mut()){r.scenario.scene_members.clear();r.scenario.rebind_review=None;r.sha256=sha(&r.scenario);assert!(serde_json::to_value(&r.scenario).unwrap().get("scene_members").is_none());}
        legacy_doc.imported_motion=legacy.clone();let bytes=pack_ecp_bundle(&legacy_doc).unwrap();
        let mut legacy_app=EngCraftDesktopApp::blank();legacy_app.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);legacy_app.switch_module(ModuleId::Motion4D);assert_eq!(legacy_app.doc.imported_motion,legacy);
        click(&mut legacy_app,"审阅现有场景重绑");click(&mut legacy_app,"预览重绑候选");assert!(legacy_app.motion4d_state.external.preview.is_none());
        capture(&mut legacy_app,"R06_zh_legacy_review");
        click(&mut legacy_app,"复核同UUID及原世界路径");click(&mut legacy_app,"预览重绑候选");assert!(legacy_app.imported_preview_valid());
        click(&mut legacy_app,"确认重绑新场景");let lr=legacy_app.motion_record().unwrap();assert_eq!(lr.scenario.actions,vec![action.clone()]);assert!(!lr.scenario.rebind_review.as_ref().unwrap().prior_membership_known);assert_eq!(legacy_app.doc.imported_motion.history.last(),legacy.current.as_ref());
        click(&mut a,"审阅现有场景重绑");assert!(a.external_pending());assert!(a.motion4d_state.external.preview.is_none());
        capture(&mut a,"R06_zh_rebind_added");a.ui_lang=UiLang::EnUs;capture(&mut a,"R06_en_rebind_added");
        click(&mut a,"Preview rebind proposal");assert!(a.imported_preview_valid());let next=a.motion4d_state.external.preview.as_ref().unwrap().record.scenario.clone();
        assert_eq!(next.import,original.scenario.import);assert_eq!(next.actions,vec![action.clone()]);assert_eq!(next.scene_members.len(),3);assert_eq!(next.rebind_review.as_ref().unwrap().decisions[0].disposition,"retained_unchanged");
        assert!(next.actions.iter().all(|v|v.target_id!=ci));assert!(a.external_completion_check().is_err());assert_eq!(a.doc.imported_motion,old);
        capture(&mut a,"R06_en_rebind_candidate");
        // A subsequent revision makes the already-rendered candidate ineligible.
        a.doc.revision+=1;assert!(!a.imported_preview_valid());click(&mut a,"Confirm rebound scene");assert_eq!(a.doc.imported_motion,old);
        click(&mut a,"Cancel rebind review");assert!(!a.external_pending());assert_eq!(a.doc.imported_motion,old);assert_eq!(a.doc.audit_snapshots[0],frozen);
        click(&mut a,"Review existing scene rebind");click(&mut a,"Preview rebind proposal");click(&mut a,"Confirm rebound scene");
        assert_eq!(a.doc.imported_motion.revision,old.revision+1);assert_eq!(a.doc.imported_motion.history.last(),Some(&original));
        assert!(a.motion_record().is_some());assert!(a.motion4d_state.external.dynamic.is_none());assert!(a.external_completion_check().is_err());
        assert_eq!(a.external_audit_evidence()["rebind_review"]["decisions"][0]["disposition"],"retained_unchanged");
        let mut tampered=a.doc.imported_motion.clone();let r=tampered.current.as_mut().unwrap();r.scenario.rebind_review.as_mut().unwrap().decisions[0].target_id=ci;r.sha256=sha(&r.scenario);assert!(!rebind::book_integrity(&tampered));
        click(&mut a,"Dynamic");click(&mut a,"Run dynamic path scan");let scan=a.motion4d_state.external.dynamic.as_ref().unwrap();
        assert_eq!(scan.frames,3);assert_eq!(scan.pairs,6);assert_eq!(scan.findings.len(),1);assert_eq!(scan.findings[0].overlap_m3,dec!(1));assert!(scan.findings[0].a==ci||scan.findings[0].b==ci);click(&mut a,"Go to collision time");
        capture(&mut a,"R06_en_added_obstacle_collision");assert!(a.external_completion_check().is_err());
        // Actual independent-instance orientation transaction; a symmetric cube's geometry hash remains the same.
        let prior=a.doc.imported_motion.current.clone().unwrap();a.ui_lang=UiLang::ZhCn;a.switch_module(ModuleId::Assembly);a.instance_pick(ai);
        click_surface(&mut a,"实例与位姿",EngCraftDesktopApp::assembly_panel);click_surface(&mut a,"90°",EngCraftDesktopApp::assembly_panel);
        click_surface(&mut a,"预览旋转实例",EngCraftDesktopApp::assembly_panel);click_surface(&mut a,"确认实例事务",EngCraftDesktopApp::assembly_panel);assert!(!a.instance_has_pending_preview());
        let rot=a.instance_scene_for_motion().unwrap();let e=rot.iter().find(|e|e.id==ai).unwrap();assert_eq!(eng_bundle::model_geometry_sha256(e),action.target_geometry_sha256);assert_eq!(e.property_overrides.get("assembly.scene_quarter_turns").map(String::as_str),Some("1"));
        a.switch_module(ModuleId::Motion4D);assert!(a.motion_record().is_none());click(&mut a,"审阅现有场景重绑");
        click(&mut a,"预览重绑候选");assert!(a.motion4d_state.external.preview.is_none());capture(&mut a,"R06_zh_rotation_review");
        click(&mut a,"复核同UUID及原世界路径");click(&mut a,"预览重绑候选");assert!(a.imported_preview_valid());click(&mut a,"确认重绑新场景");
        let current=a.motion_record().unwrap();assert_eq!(current.scenario.actions,vec![action.clone()]);assert_eq!(current.scenario.rebind_review.as_ref().unwrap().decisions[0].disposition,"reviewed_same_uuid_world_path");assert_eq!(current.scenario.rebind_review.as_ref().unwrap().decisions[0].after_quarter_turns.as_deref(),Some("1"));assert_eq!(a.doc.imported_motion.history.last(),Some(&prior));assert!(a.motion4d_state.external.dynamic.is_none());
        click(&mut a,"动态");click(&mut a,"运行动态路径碰撞扫描");assert_eq!(a.motion4d_state.external.dynamic.as_ref().unwrap().findings[0].overlap_m3,dec!(1));assert!(a.external_completion_check().is_err());
        // Preserve the deleted action in historical record, never redirect it by same source/name.
        let prior=a.doc.imported_motion.current.clone().unwrap();a.switch_module(ModuleId::Assembly);a.instance_pick(ai);click_surface(&mut a,"实例与位姿",EngCraftDesktopApp::assembly_panel);click_surface(&mut a,"预览删除实例",EngCraftDesktopApp::assembly_panel);click_surface(&mut a,"确认实例事务",EngCraftDesktopApp::assembly_panel);assert_eq!(a.instance_scene_for_motion().unwrap().len(),2);
        a.switch_module(ModuleId::Motion4D);click(&mut a,"审阅现有场景重绑");capture(&mut a,"R06_zh_deleted_review");click(&mut a,"预览重绑候选");assert!(a.motion4d_state.external.preview.is_none());
        click(&mut a,"移除该动作");click(&mut a,"预览重绑候选");assert!(a.imported_preview_valid());click(&mut a,"确认重绑新场景");
        let current=a.motion_record().unwrap();assert!(current.scenario.actions.is_empty());assert_eq!(current.scenario.import,original.scenario.import);assert_eq!(current.scenario.rebind_review.as_ref().unwrap().decisions[0].disposition,"removed_unavailable");assert_eq!(a.doc.imported_motion.history.last(),Some(&prior));assert!(a.external_completion_check().is_err());assert_eq!(a.doc.audit_snapshots[0],frozen);
        let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let doc=unpack_ecp_bundle(&bytes).unwrap().1;let mut b=EngCraftDesktopApp::blank();b.replace_document(doc);b.switch_module(ModuleId::Motion4D);assert_eq!(b.doc.imported_motion,a.doc.imported_motion);assert!(b.motion_record().is_some());assert!(b.external_completion_check().is_err());assert_eq!(b.doc.audit_snapshots[0],frozen);assert_eq!(b.doc.entities,vec![source]);std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn piecewise_motion_exact_waypoints_and_conservative_candidates(){
        let p=path_parse("0,0,0,0\n25,0,1000,0\n100,3000,1000,2000").unwrap();
        assert_eq!(point_nm(path_at(&p,0,100,25).unwrap()),[0,1_000_000_000,0]);
        let x=path_at(&p,0,100,50).unwrap();assert_eq!(x.x.to_decimal_mm(),dec!(1000));assert_eq!(x.y.to_decimal_mm(),dec!(1000));
        assert!(path_parse("0,0,0,0\n0,1000,0,0\n100,1000,0,0").is_err());assert!(path_at(&p,0,0,0).is_err());
        let a=fixture();let mut es=a.doc.entities.clone();es[1].origin=es[0].origin;es[1].category=eng_bim::EntityCategory::MepEquipment;
        let (f,_,u,_)=collision_at(&es,None,0,false);assert!(u>0);assert_eq!(f[0].basis,eng_constraints::SpatialBasis::BoundsOnly);
    }
    #[test]
    fn independent_assembly_instance_source_is_not_moved_or_counted_twice(){
        use eng_bim::{AssemblyLayout,AssemblyOccurrence,AssemblyAuditRecord,AssemblyInstanceDocument};
        let mut a=fixture();let original=a.doc.entities.clone();let source=&original[0];let id=Uuid::new_v4();
        let mut local=source.clone();local.origin=FixedPoint3D::ORIGIN;
        let layout=AssemblyLayout{groups:vec![],instances:vec![AssemblyOccurrence{id,name:"实例 A".into(),group:None,source_id:source.id,source_revision:a.doc.revision,source_geometry_sha256:eng_bundle::model_geometry_sha256(&local),local_origin:FixedPoint3D::from_mm(1000,0,0),fixed:false,suppressed:false,quarter_turns:0}],mates:vec![],kernel_joints:vec![]};
        let canonical=|l:&AssemblyLayout|eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(l).unwrap()).unwrap());
        a.doc.assembly_instances=AssemblyInstanceDocument{revision:1,layout:layout.clone(),audit:vec![AssemblyAuditRecord{revision:1,action:"synthetic fixture".into(),input_sha256:"0".repeat(64),before_sha256:canonical(&AssemblyLayout::default()),after_sha256:canonical(&layout)}],clearance_records:vec![]};
        let es=a.motion_source(MotionSpace::Assembly).unwrap();assert_eq!(es.len(),1);assert_eq!(es[0].id,id);
        let plan=import("example.xml",super::super::imported_schedule::tests::XML.as_bytes()).unwrap();
        let t=plan.tasks[0].start_second;let end=plan.tasks[0].finish_second;
        let s=MotionScenario{space:MotionSpace::Assembly,scene_sha256:scene_sha(&es),scene_members:vec![],rebind_review:None,plan_revision_review:None,actions:vec![ImportedMotionAction{id:Uuid::new_v4(),plan_id:plan.id,task_key:"101".into(),target_id:id,target_geometry_sha256:eng_bundle::model_geometry_sha256(&es[0]),kind:ImportedMotionKind::TranslatePath{waypoints:path_parse("0,1000,0,0\n100,5000,0,0").unwrap()}}],import:plan};
        a.motion4d_state.external.space=MotionSpace::Assembly;a.make_motion_preview(s).unwrap();a.commit_motion().unwrap();a.motion4d_state.external.instant=Some(t+(end-t)/2);
        let scene=a.external_scene().unwrap();assert_eq!(scene.len(),1);assert_eq!(scene[0].id,id);assert_eq!(scene[0].origin.x.to_decimal_mm(),dec!(3000));assert_eq!(a.doc.entities,original);assert_eq!(a.doc.assembly_instances.layout,layout);
        let mut rotated=layout.clone();rotated.instances[0].quarter_turns=1;
        a.doc.assembly_instances.layout=rotated.clone();a.doc.assembly_instances.revision=2;
        a.doc.assembly_instances.audit.push(AssemblyAuditRecord{revision:2,action:"Synthetic rotation".into(),input_sha256:"1".repeat(64),before_sha256:canonical(&layout),after_sha256:canonical(&rotated)});
        let rotated_scene=a.motion_source(MotionSpace::Assembly).unwrap();
        assert_ne!(scene_sha(&rotated_scene),scene_sha(&es));assert!(a.motion_record().is_none());assert!(a.external_scene().unwrap().is_empty());
        let mut review=a.doc.imported_motion.current.as_ref().unwrap().scenario.clone();review.scene_sha256=scene_sha(&rotated_scene);review.scene_members=rebind::members(&rotated_scene);review.actions[0].target_geometry_sha256=eng_bundle::model_geometry_sha256(&rotated_scene[0]);
        a.make_motion_preview(review).unwrap();a.commit_motion().unwrap();a.motion4d_state.external.instant=Some(t+(end-t)/2);
        let scene=a.external_scene().unwrap();assert_eq!(scene[0].origin.x.to_decimal_mm(),dec!(3000));assert_eq!(scene[0].property_overrides.get("assembly.scene_quarter_turns").map(String::as_str),Some("1"));assert_eq!(a.doc.entities,original);
    }

}
