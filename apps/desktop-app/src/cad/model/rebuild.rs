//! Bounded deterministic replay for a single body: one non-merged extrusion,
//! followed only by same-body cuts / holes. Unsupported branches or changed
//! geometry are rejected atomically; this is not a general B-rep feature solver.
use super::*;
use eng_bundle::{ModelFeatureRecord, ModelFeatureVersionRef, ModelSketchSource};
use serde_json::{json, Value};

#[derive(Clone, PartialEq)]
struct ReplayRequest {
    feature: Uuid,
    parameters: Value,
    latest_sources: bool,
    restore_version:Option<u64>,
}
#[derive(Clone)]
struct ReplayPreview {
    request: ReplayRequest,
    expected_revision: u32,
    old_entity: EngineeringEntity,
    new_entity: EngineeringEntity,
    before_records: Vec<(usize, ModelFeatureRecord)>,
    changed_records: Vec<(usize, ModelFeatureRecord)>,
}
pub(crate) struct RebuildDraft {
    request: ReplayRequest,
    preview: Option<ReplayPreview>,
    error: Option<String>,
}
fn numeric(p: &Value, k: &str) -> Result<f64, String> {
    p.get(k).and_then(Value::as_f64).filter(|v| v.is_finite()).ok_or_else(|| format!("特征参数 {k} 缺失或无效"))
}
fn boolean(p: &Value, k: &str) -> Result<bool, String> {
    p.get(k).and_then(Value::as_bool).ok_or_else(|| format!("特征参数 {k} 缺失或无效"))
}
fn region_index(p: &Value) -> Result<Option<usize>,String>{
    let v=p.get("region_index").ok_or("特征轮廓索引缺失")?;
    if v.is_null(){Ok(None)}else{Ok(Some(v.as_u64().and_then(|n|usize::try_from(n).ok()).ok_or("特征轮廓索引无效")?))}
}
fn replay_cad(record:&ModelFeatureRecord,p:&Value,source:Option<&ModelSketchSource>,target:Option<&EngineeringEntity>)->Result<EngineeringEntity,String>{
    let mut cad=Cad::default();
    if let Some(source)=source {
        let mut d:Drawing=serde_json::from_value(source.snapshot.clone()).map_err(|e|format!("来源草图快照无效：{e}"))?;
        if d.id!=source.sketch_id||d.version!=source.version{return Err("来源草图快照的ID或版本不一致".into());}
        validate_drawing(&mut d).map_err(str::to_string)?;
        cad.drawing=d;
    }
    match record.operation.as_str(){
        "boss"=>{
            if target.is_some()||source.is_none()||boolean(p,"merge")?{return Err("只支持从独立非合并拉伸开始的单体重建链".into());}
            cad.op=Op::Boss;cad.depth=numeric(p,"depth_mm")?;cad.elevation=numeric(p,"elevation_mm")?;
            cad.model.midpoint=boolean(p,"midpoint")?;cad.reverse=boolean(p,"reverse")?&&!cad.model.midpoint;
            cad.region_index=region_index(p)?;
        },
        "cut"=>{
            if source.is_none(){return Err("切除缺少来源草图历史快照".into());}
            cad.op=Op::Cut;cad.through=boolean(p,"through")?;cad.reverse=boolean(p,"from_bottom")?;
            cad.region_index=region_index(p)?;
            let t=target.ok_or("切除缺少前置实体")?;
            if p.get("end_world_z_mm").is_some(){cad.model.end_world_z=Some(numeric(p,"end_world_z_mm")?);if !p.get("depth_mm").is_some_and(Value::is_null){return Err("绝对终止标高不能混入相对切深".into());}}else if !cad.through{cad.depth=numeric(p,"depth_mm")?;}
            let _=t;
        },
        "hole"=>{
            if source.is_some(){return Err("孔向导记录不应包含轮廓草图".into());}
            cad.op=Op::Hole;cad.size=numeric(p,"diameter_mm")?;cad.through=boolean(p,"through")?;cad.reverse=boolean(p,"from_bottom")?;
            let point=p.get("center_local_mm").and_then(Value::as_array).filter(|a|a.len()==2).ok_or("孔中心局部坐标缺失")?;
            cad.hole=super::p(point[0].as_f64().filter(|v|v.is_finite()).ok_or("孔中心X无效")?,point[1].as_f64().filter(|v|v.is_finite()).ok_or("孔中心Y无效")?);
            let t=target.ok_or("孔缺少前置实体")?;
            if p.get("end_world_z_mm").is_some(){cad.model.end_world_z=Some(numeric(p,"end_world_z_mm")?);if !p.get("depth_mm").is_some_and(Value::is_null){return Err("绝对终止标高不能混入相对切深".into());}}else if !cad.through{cad.depth=numeric(p,"depth_mm")?;}
            let _=t;
            cad.model.counterbore=boolean(p,"counterbore")?;
            if cad.model.counterbore {cad.model.bore_d=numeric(p,"counterbore_diameter_mm")?;cad.model.bore_h=numeric(p,"counterbore_depth_mm")?;}
        },
        _=>return Err(format!("当前无法真实重放特征 {}",record.title)),
    }
    cad.operation(target).map_err(str::to_string)
}
fn allowed_parameter_keys(op:&str)->&'static[&'static str]{match op{
    "boss"=>&["depth_mm","elevation_mm","midpoint","reverse"],
    "cut"=>&["through","depth_mm","from_bottom","end_world_z_mm"],
    "hole"=>&["diameter_mm","center_local_mm","through","depth_mm","from_bottom","end_world_z_mm","counterbore","counterbore_diameter_mm","counterbore_depth_mm"],
    _=>&[],
}}
fn validate_request_parameters(record:&ModelFeatureRecord,edited:&Value)->Result<(),String>{
    let orig=record.parameters.as_object().ok_or("原特征参数不是对象")?;
    let edited=edited.as_object().ok_or("编辑的特征参数不是对象")?;
    if orig.len()!=edited.len()||orig.keys().any(|k|!edited.contains_key(k)) {return Err("特征参数键发生不可重放的变化".into());}
    for (key,value) in orig {if edited.get(key)!=Some(value)&&!allowed_parameter_keys(&record.operation).contains(&key.as_str()){return Err(format!("当前重建不支持修改参数 {key}"));}}
    Ok(())
}
fn current_source(doc:&ProjectDocument,old:&ModelSketchSource,latest:bool)->Result<ModelSketchSource,String>{
    if !latest{return Ok(old.clone());}
    let raw=std::iter::once(&doc.cad_sketch).chain(doc.cad_sketch_archive.iter()).find(|v|v.get("id").and_then(Value::as_str).and_then(|s|Uuid::parse_str(s).ok())==Some(old.sketch_id)).ok_or_else(||format!("当前来源草图 {} 缺失",old.sketch_id))?;
    let version=raw.get("version").and_then(Value::as_u64).ok_or("当前草图版本无效")?;
    if version<old.version{return Err("当前来源草图版本倒退，禁止误重放".into());}
    if version==old.version&&raw!=&old.snapshot{return Err("来源草图相同版本的内容不一致，须复核".into());}
    Ok(ModelSketchSource{sketch_id:old.sketch_id,version,snapshot:raw.clone()})
}
fn historical_version(record:&ModelFeatureRecord,version:u64)->Result<&eng_bundle::ModelFeatureVersion,String>{
    let mut found=record.prior_versions.iter().filter(|v|v.version==version);
    let v=found.next().ok_or("历史特征版本不存在")?;
    if v.version>=record.version||found.next().is_some(){return Err("历史版本重复或无效，不能还原".into());}
    Ok(v)
}
fn require_current_historical_source(doc:&ProjectDocument,source:&ModelSketchSource)->Result<(),String>{
    if current_source(doc,source,true)?!=*source{return Err(format!("历史来源草图 {} v{} 已不是当前已应用版本；不允许冒充精确历史还原，请先明确恢复来源或使用普通参数重建",source.sketch_id,source.version));}
    Ok(())
}
fn preserve_business(old:&EngineeringEntity,generated:&EngineeringEntity)->EngineeringEntity{
    let mut e=old.clone();
    e.origin=generated.origin;e.dims=generated.dims;e.cylinder=generated.cylinder.clone();e.openings=generated.openings.clone();
    for key in [KEY,exchange::MESH,"cad.volume_m3","cad.area_m2","cad.surface_m2","cad.source_sketch_id","cad.source_sketch_version","cad.source_sketch_name","cad.source_sketch_elevation_mm","cad.source_sketch_xy_frame","cad.source_sketch_curve_ids","cad.source_sketch_stale","cad.latest_feature_id","cad.feature_dependency_stale"]{
        if let Some(value)=generated.property_overrides.get(key){e.property_overrides.insert(key.into(),value.clone());}else{e.property_overrides.remove(key);}
    }
    e
}
impl EngCraftDesktopApp {
    fn rebuild_chain(&self,feature:Uuid)->Result<(Uuid,Vec<usize>),String>{
        let records=&self.doc.model_features;
        let matches:Vec<_>=records.iter().filter(|f|f.id==feature&&f.applied).collect();
        if matches.len()!=1||matches[0].outputs.len()!=1{return Err("特征不存在、已撤销或不是单体输出".into());}
        let target=matches[0].outputs[0].entity_id;
        let chain:Vec<_>=records.iter().enumerate().filter(|(_,f)|f.applied&&f.outputs.iter().any(|o|o.entity_id==target)).map(|(i,_)|i).collect();
        if chain.is_empty(){return Err("找不到可重建的单体历史".into());}
        let ids:std::collections::HashSet<_>=chain.iter().map(|i|records[*i].id).collect();
        if ids.len()!=chain.len(){return Err("特征身份重复，禁止重建".into());}
        for (n,i) in chain.iter().enumerate(){
            let f=&records[*i];
            if f.outputs.len()!=1||f.outputs[0].entity_id!=target||f.version==0{return Err("多体输出或版本无效，超出单体重建范围".into());}
            if n==0{
                if f.operation!="boss"||!f.inputs.is_empty()||!f.predecessors.is_empty()||boolean(&f.parameters,"merge")?{return Err("重建链必须由独立非合并拉伸开始".into());}
            }else{
                let prev=&records[chain[n-1]];
                if !matches!(f.operation.as_str(),"cut"|"hole")||f.inputs.len()!=1||f.inputs[0].entity_id!=target||f.predecessors!=vec![prev.id]||f.inputs[0].geometry_sha256!=prev.outputs[0].geometry_sha256{
                    return Err(format!("下游 {} 不是可验证的连续同体切除/孔，拒绝整链重建",f.title));
                }
                if !f.predecessor_versions.is_empty()&&f.predecessor_versions!=vec![ModelFeatureVersionRef{id:prev.id,version:prev.version}]{return Err("前置版本不一致，不能重放".into());}
            }
        }
        if records.iter().any(|f|f.applied&&!ids.contains(&f.id)&&(f.predecessors.iter().any(|id|ids.contains(id))||f.inputs.iter().any(|i|i.entity_id==target))){return Err("存在阵列、镜像、分支或其他下游特征；当前只支持无分支同体拉伸→切除/孔，禁止局部重建".into());}
        let entity=self.doc.entities.iter().find(|e|e.id==target).ok_or("目标实体已不存在")?;
        let last=&records[*chain.last().unwrap()];
        if entity.locked_by.is_some(){return Err("目标实体锁定，不能重建".into());}
        if entity.param_bindings!=Default::default(){return Err("目标实体具有外部全局几何参数绑定，当前重建图未包含该依赖，禁止覆盖".into());}
        if entity.property_overrides.get("cad.latest_feature_id").and_then(|v|Uuid::parse_str(v).ok())!=Some(last.id)||eng_bundle::model_geometry_sha256(entity)!=last.outputs[0].geometry_sha256{return Err("目标实体已在特征记录之外变更；禁止覆盖或错误重建".into());}
        Ok((target,chain))
    }
    fn generate_rebuild(&self,request:&ReplayRequest)->Result<ReplayPreview,String>{
        let (target,chain)=self.rebuild_chain(request.feature)?;
        if request.restore_version.is_some()&&request.latest_sources{return Err("历史还原必须固定原历史来源，不可同时采用最新来源".into());}
        let revision=self.doc.revision.checked_add(1).ok_or("工程修订已达上限")?;
        let old=self.doc.entities.iter().find(|e|e.id==target).unwrap().clone();
        let before_records:Vec<_>=chain.iter().map(|i|(*i,self.doc.model_features[*i].clone())).collect();
        let mut changed_records=Vec::new();let mut regenerated:Option<EngineeringEntity>=None;
        let mut previous:Option<(Uuid,u64)>=None;let mut affected=false;
        for (idx,record) in &before_records {
            let historical=if record.id==request.feature {request.restore_version.map(|v|historical_version(record,v)).transpose()?}else{None};
            let (mut parameters,source)=if let Some(v)=historical{
                if request.parameters!=v.parameters{return Err("历史还原参数不可改写；请改用普通参数重建".into());}
                // A historical geometry claim is valid only on the exact historical input geometry.
                let actual:Vec<_>=regenerated.iter().map(feature_geometry).collect();
                if actual.len()!=v.inputs.len()||actual.iter().zip(&v.inputs).any(|(a,b)|a.entity_id!=b.entity_id||a.geometry_sha256!=b.geometry_sha256){return Err(format!("{} v{} 的历史输入几何与当前前置几何不同；请先明确还原前置版本，禁止冒充精确历史还原",record.title,v.version));}
                (v.parameters.clone(),v.sketch.clone())
            }else{
                let params=if record.id==request.feature {validate_request_parameters(record,&request.parameters)?;request.parameters.clone()}else{record.parameters.clone()};
                (params,record.sketch.as_ref().map(|s|current_source(&self.doc,s,request.latest_sources)).transpose()?)
            };
            if request.restore_version.is_some(){
                if let Some(source)=&source{require_current_historical_source(&self.doc,source)?;}
                // Historical restore changes geometry recipe only; never restores old BIM business metadata.
                if let Some(bim)=record.parameters.get("output_bim"){parameters["output_bim"]=bim.clone();}
            }
            affected|=parameters!=record.parameters||source!=record.sketch;
            let mut out=replay_cad(record,&parameters,source.as_ref(),regenerated.as_ref()).map_err(|e|format!("{} v{} 重建失败：{e}",record.title,record.version))?;
            out.id=target;out.property_overrides.insert("cad.latest_feature_id".into(),record.id.to_string());
            let geometry=feature_geometry(&out);
            if let Some(v)=historical{
                if v.outputs.len()!=1||v.outputs[0].entity_id!=geometry.entity_id||v.outputs[0].geometry_sha256!=geometry.geometry_sha256||v.outputs[0].net_volume_m3!=geometry.net_volume_m3{return Err(format!("{} v{} 未能逐位重现原历史几何及净量；拒绝还原",record.title,v.version));}
            }
            if !affected {
                if geometry.geometry_sha256!=record.outputs[0].geometry_sha256{return Err(format!("{} v{} 无法逐位复现原几何；拒绝重建下游",record.title,record.version));}
                previous=Some((record.id,record.version));
            }else{
                let mut next=record.clone();
                next.version=record.version.checked_add(1).ok_or("特征版本已达上限")?;
                if record.prior_versions.len()>=128{return Err("历史版本已达128项，不能在不保留历史的情况下重建".into());}
                next.prior_versions.push(record.version_snapshot());
                next.replay_audit=Some(eng_bundle::ModelFeatureReplayAudit{action:if request.restore_version.is_some(){if record.id==request.feature{"restore_historical_version".into()}else{"dependency_replay_after_restore".into()}}else{"parameter_or_source_rebuild".into()},trigger_feature_id:request.feature,restored_from_version:request.restore_version});
                next.parameters=parameters;
                next.parameters["output_bim"]=json!([{"entity_id":old.id,"name":old.name,"storey":old.storey,"group":old.assembly_group,"category":old.category,"material_id":old.property_id,"classification":old.classification}]);
                next.sketch=source;
                next.predecessor_versions=previous.into_iter().map(|(id,version)|ModelFeatureVersionRef{id,version}).collect();
                next.inputs=regenerated.iter().map(feature_geometry).collect();next.outputs=vec![geometry];
                next.committed_revision=revision;next.committed_at=Utc::now();next.review_reason=None;
                previous=Some((next.id,next.version));changed_records.push((*idx,next));
            }
            regenerated=Some(out);
        }
        if changed_records.is_empty(){return Err("没有参数或来源版本变化，不产生重复重建版本".into());}
        let new_entity=preserve_business(&old,&regenerated.ok_or("没有生成实体")?);
        if Some(eng_bundle::model_geometry_sha256(&new_entity))!=changed_records.last().map(|(_,r)|r.outputs[0].geometry_sha256.clone()){return Err("重建结果与记录签名不一致".into());}
        Ok(ReplayPreview{request:request.clone(),expected_revision:self.doc.revision,old_entity:old,new_entity,before_records,changed_records})
    }
    pub(super) fn start_model_rebuild(&mut self,feature:Uuid){
        if !self.can_leave_cad(){return;}
        if let Err(e)=self.rebuild_chain(feature){self.notify(e,true);return;}
        let Some(f)=self.doc.model_features.iter().find(|f|f.id==feature&&f.applied)else{return;};
        let request=ReplayRequest{feature,parameters:f.parameters.clone(),latest_sources:false,restore_version:None};
        if self.active_module!=ModuleId::Features{self.switch_module(ModuleId::Features);}
        self.cad.model.rebuild=Some(RebuildDraft{request,preview:None,error:None});
        self.cad.model.copies.clear();self.cad.preview=None;self.cad.preview_key=None;
        self.left(LeftTab::PropertyMgr);self.notify("编辑已记录的特征参数；生成全链预览后才可提交",false);
    }
    pub(super) fn start_historical_restore(&mut self,feature:Uuid,version:u64){
        if !self.can_leave_cad(){return;}
        if let Err(e)=self.rebuild_chain(feature){self.notify(e,true);return;}
        let Some(f)=self.doc.model_features.iter().find(|f|f.id==feature&&f.applied)else{return;};
        let v=match historical_version(f,version){Ok(v)=>v,Err(e)=>{self.notify(e,true);return;}};
        let request=ReplayRequest{feature,parameters:v.parameters.clone(),latest_sources:false,restore_version:Some(version)};
        if self.active_module!=ModuleId::Features{self.switch_module(ModuleId::Features);}
        self.cad.model.rebuild=Some(RebuildDraft{request,preview:None,error:None});
        self.cad.model.copies.clear();self.cad.preview=None;self.cad.preview_key=None;
        self.left(LeftTab::PropertyMgr);self.notify(format!("历史 v{version} 还原将创建新版本，不覆盖历史。必须验证历史输入、输出与下游。"),false);
    }
    fn preview_model_rebuild(&mut self){
        let Some(request)=self.cad.model.rebuild.as_ref().map(|d|d.request.clone())else{return;};
        let result=self.generate_rebuild(&request);let draft=self.cad.model.rebuild.as_mut().unwrap();
        match result{Ok(p)=>{draft.preview=Some(p);draft.error=None;self.vp.fit_next=true;},Err(e)=>{draft.preview=None;draft.error=Some(e);}}
    }
    fn confirm_model_rebuild(&mut self)->Result<(),String>{
        let d=self.cad.model.rebuild.as_ref().ok_or("无重建草稿")?;let p=d.preview.as_ref().ok_or("先生成有效重建预览")?.clone();
        if d.request!=p.request||self.doc.revision!=p.expected_revision||p.before_records.iter().any(|(i,r)|self.doc.model_features.get(*i)!=Some(r)){return Err("预览输入或工程修订已变，请重新预览".into());}
        let i=self.doc.entities.iter().position(|e|e.id==p.old_entity.id&&e==&p.old_entity).ok_or("目标实体已变，请重新预览")?;
        self.doc.entities[i]=p.new_entity;
        for (idx,record) in p.changed_records{self.doc.model_features[idx]=record;}
        self.selected_id=Some(p.old_entity.id);self.cad.model.rebuild=None;
        // Ordinary create/edit undo stacks predate these new feature versions;
        // retaining them would permit overwriting the replayed chain. Keep
        // previous persistent revisions, clear only obsolete session history.
        self.cad.model.undo.clear();self.cad.model.redo.clear();
        self.invalidate_model_reports();self.recompute_all();self.vp.fit_next=true;self.left_tab=LeftTab::FeaturePbs;
        let msg=if p.request.restore_version.is_some(){"历史版本已还原为新的工程修订；旧版本完整保留，旧会话撤销栈已清除"}else{"整链重建已提交一次工程修订；旧特征版本保留，旧会话撤销栈已清除"};self.notify(msg,false);
        Ok(())
    }
    pub(crate) fn model_rebuild_preview_entity(&self)->Option<&EngineeringEntity>{
        let d=self.cad.model.rebuild.as_ref()?;let p=d.preview.as_ref()?;
        (p.expected_revision==self.doc.revision&&p.request==d.request).then_some(&p.new_entity)
    }
    pub(crate) fn model_rebuild_panel(&mut self,ui:&mut Ui){
        let Some(d)=self.cad.model.rebuild.as_mut()else{return;};
        let op=self.doc.model_features.iter().find(|f|f.id==d.request.feature).map(|f|f.operation.as_str()).unwrap_or("");
        ui.heading(crate::localize::tr(ui.ctx(),if d.request.restore_version.is_some(){"受控历史版本还原"}else{"受控特征链重建"}));ui.label(crate::localize::tr_message(ui.ctx(),format!("特征 {} · {}",d.request.feature,op)));
        ui.small(crate::localize::tr(ui.ctx(),"只允许独立拉伸→同体切除/孔的无分支链。预览失败不改工程。提交保留旧特征版本、清除过期会话撤销栈。"));
        let original=d.request.clone();
        fn field(ui:&mut Ui,p:&mut Value,key:&str,label:&str,min:f64,default:f64){let mut v=p.get(key).and_then(Value::as_f64).unwrap_or(default);if number(ui,label,&mut v,min){p[key]=json!(v);}}
        fn flag(ui:&mut Ui,p:&mut Value,key:&str,label:&str)->bool{let mut v=p.get(key).and_then(Value::as_bool).unwrap_or(false);if ui.checkbox(&mut v,crate::localize::tr(ui.ctx(),label)).changed(){p[key]=json!(v);}v}
        if let Some(version)=d.request.restore_version{
            ui.label(crate::localize::tr_message(ui.ctx(),format!("还原历史 v{version} 的几何参数与确切来源；当前下游参数保持不变并重新计算。为真值校验，来源版本、前置几何及还原结果须与历史一致。")));
            ui.small(d.request.parameters.to_string());
        }else{
        let p=&mut d.request.parameters;
        match op{
            "boss"=>{field(ui,p,"depth_mm","拉伸深度 mm",0.01,100.);field(ui,p,"elevation_mm","起始标高 mm",-1e7,0.);let mid=flag(ui,p,"midpoint","中面拉伸");if !mid{flag(ui,p,"reverse","反向拉伸");}else{p["reverse"]=json!(false);}},
            "cut"|"hole"=>{
                if op=="hole"{
                    field(ui,p,"diameter_mm","孔径 mm",0.01,10.);
                    let mut x=p["center_local_mm"][0].as_f64().unwrap_or(0.);let mut y=p["center_local_mm"][1].as_f64().unwrap_or(0.);
                    let cx=number(ui,"目标局部X mm",&mut x,-1e7);let cy=number(ui,"目标局部Y mm",&mut y,-1e7);if cx||cy{p["center_local_mm"]=json!([x,y]);}
                    if flag(ui,p,"counterbore","柱形沉孔"){if p["counterbore_diameter_mm"].is_null(){p["counterbore_diameter_mm"]=json!(20.);}if p["counterbore_depth_mm"].is_null(){p["counterbore_depth_mm"]=json!(5.);}field(ui,p,"counterbore_diameter_mm","沉孔直径 mm",0.01,20.);field(ui,p,"counterbore_depth_mm","沉孔深度 mm",0.01,5.);}else{p["counterbore_diameter_mm"]=Value::Null;p["counterbore_depth_mm"]=Value::Null;}
                }
                flag(ui,p,"from_bottom","从底部切除/钻孔");if p.get("end_world_z_mm").is_some(){field(ui,p,"end_world_z_mm","终止世界 Z mm",-1e7,0.);ui.small(crate::localize::tr(ui.ctx(),"固定世界标高终止；重建采用前置实体实际端面，不更改终止方式。"));}else if flag(ui,p,"through","贯穿"){p["depth_mm"]=Value::Null;}else{if p["depth_mm"].is_null(){p["depth_mm"]=json!(10.);}field(ui,p,"depth_mm","盲切/孔深 mm",0.01,10.);}
            },_=>{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"不支持的特征"));}
        }
        ui.checkbox(&mut d.request.latest_sources,crate::localize::tr(ui.ctx(),"同时采用此链全部来源草图的最新已应用版本"));ui.small(crate::localize::tr(ui.ctx(),"不勾选则使用历史草图快照；显式拉伸起始标高不自动随草图标高变化。"));
        }
        if d.request!=original{d.preview=None;d.error=None;}
        if let Some(error)=&d.error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),error));}
        if let Some(preview)=&d.preview{
            ui.colored_label(SW_OK,crate::localize::tr_message(ui.ctx(),format!("可提交：{} 项受影响特征",preview.changed_records.len())));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("净体积 {} → {} m³",eng_qto::measure_entity_exact(&preview.old_entity).net_volume_m3,eng_qto::measure_entity_exact(&preview.new_entity).net_volume_m3)));
            for (_,r) in &preview.changed_records{ui.small(crate::localize::tr_message(ui.ctx(),format!("{} v{} → v{} / 来源 v{}",crate::localize::tr(ui.ctx(),&r.title),r.version-1,r.version,r.sketch.as_ref().map(|s|s.version).unwrap_or(0))));}
        }
        let generate=crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"生成重建预览",true,false).clicked();
        let confirm=crate::icons::action_button(ui,SwIcon::CheckOk,if d.request.restore_version.is_some(){"应用还原（新版本，一次提交）"}else{"应用重建（一次提交）"},d.preview.is_some(),false).clicked();
        let cancel=crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消重建",true,false).clicked()||(!ui.ctx().wants_keyboard_input()&&ui.input(|i|i.key_pressed(egui::Key::Escape)));
        if cancel{self.discard_feature();self.left_tab=LeftTab::FeaturePbs;return;}
        if generate{self.preview_model_rebuild();}
        if confirm{if let Err(e)=self.confirm_model_rebuild(){if let Some(d)=&mut self.cad.model.rebuild{d.preview=None;d.error=Some(e);}}}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(app:&mut EngCraftDesktopApp,ctx:&egui::Context,key:Option<egui::Key>){
        let mut input=egui::RawInput::default();if let Some(key)=key{for pressed in [true,false]{input.events.push(egui::Event::Key{key,physical_key:None,pressed,repeat:false,modifiers:Default::default()});}}
        let _=ctx.run(input,|ctx|{egui::SidePanel::left("model-02B").show(ctx,|ui|app.cad_panel(ui));});
    }
    fn confirm_feature(app:&mut EngCraftDesktopApp,ctx:&egui::Context){frame(app,ctx,None);assert!(app.cad.preview.is_some(),"{:?}",app.cad.preview_error);frame(app,ctx,Some(egui::Key::Enter));}
    fn model_chain()->(EngCraftDesktopApp,egui::Context,Uuid,Uuid,Uuid,Uuid){
        let mut app=EngCraftDesktopApp::initial();let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        app.cad_open(Rect);app.cad.place(p(0.,0.)).unwrap();app.cad.place(p(100.,60.)).unwrap();app.apply_sketch();app.cad_feature(Op::Boss);app.cad.depth=100.;confirm_feature(&mut app,&ctx);
        let target=app.doc.entities.last().unwrap().id;let boss=app.doc.model_features[0].id;
        let mut invalid=Cad::default();invalid.op=Op::Cut;invalid.through=false;invalid.depth=100.;invalid.drawing.curves=vec![Curve::new(Rect,vec![p(20.,10.),p(40.,30.)])];assert!(invalid.operation(app.doc.entities.last()).is_err());
        app.new_working_sketch();app.cad.start(Rect);app.cad.place(p(20.,10.)).unwrap();app.cad.place(p(40.,30.)).unwrap();app.apply_sketch();
        app.selected_id=Some(target);app.cad_feature(Op::Cut);app.cad.through=false;app.cad.depth=30.;confirm_feature(&mut app,&ctx);let cut=app.doc.model_features[1].id;
        app.selected_id=Some(target);app.cad_feature(Op::Hole);app.cad.hole=p(70.,40.);app.cad.size=10.;app.cad.through=false;app.cad.depth=40.;confirm_feature(&mut app,&ctx);let hole=app.doc.model_features[2].id;
        (app,ctx,target,boss,cut,hole)
    }
    fn volume(app:&EngCraftDesktopApp,id:Uuid)->Decimal{eng_qto::measure_entity_exact(app.doc.entities.iter().find(|e|e.id==id).unwrap()).net_volume_m3}
    fn render_click(app:&mut EngCraftDesktopApp,ctx:&egui::Context,label:&str){
        let render=|app:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1800.,1000.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|app.cad_panel(ui));});
        let _=render(app,vec![]);let out=render(app,vec![]);let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing rebuild button {label}"));let _=render(app,vec![egui::Event::PointerMoved(pos)]);for pressed in [true,false]{let _=render(app,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    fn history_click(app:&mut EngCraftDesktopApp,ctx:&egui::Context,label:&str){
        let render=|app:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1800.,1000.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|app.model_feature_history_ui(ui,None));});
        let _=render(app,vec![]);let out=render(app,vec![]);let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing history control {label}"));let _=render(app,vec![egui::Event::PointerMoved(pos)]);for pressed in [true,false]{let _=render(app,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    #[test]
    fn rebuild_i18n_actual_click_preserves_chain_and_geometry(){
        let (mut a,ctx,target,boss,_,_)=model_chain();
        a.ui_lang=UiLang::EnUs;crate::localize::set_context(&ctx,a.ui_lang);
        let before=volume(&a,target);let rev=a.doc.revision;
        a.start_model_rebuild(boss);
        a.cad.model.rebuild.as_mut().unwrap().request.parameters["depth_mm"]=json!(120.);
        render_click(&mut a,&ctx,"Generate rebuild preview");
        assert_eq!(a.doc.revision,rev);assert_eq!(volume(&a,target),before);
        assert_eq!(eng_qto::measure_entity_exact(a.model_rebuild_preview_entity().unwrap()).net_volume_m3-before,dec!(0.00012));
        a.cad.model.context=false;a.vp.fit_next=true;crate::compact_ui_tests::capture(&mut a,"UI02A_02_en_rebuild");
        render_click(&mut a,&ctx,"Apply rebuild (one commit)");
        assert_eq!(a.doc.revision,rev+1);assert_eq!(volume(&a,target)-before,dec!(0.00012));
        assert!(a.doc.model_features.iter().all(|f|f.version==2));
    }
    #[test]
    fn rebuild_boss_cut_hole_versions_qto_preview_and_atomic_rejection(){
        let (mut app,ctx,target,boss,cut,hole)=model_chain();
        // Emulate accepted 02A ECP records without version fields; migration is
        // implicit v1 without falsifying predecessor history.
        let mut raw=serde_json::to_value(app.export_snapshot()).unwrap();
        for f in raw["model_features"].as_array_mut().unwrap(){let f=f.as_object_mut().unwrap();f.remove("version");f.remove("prior_versions");f.remove("predecessor_versions");}
        let old_doc:ProjectDocument=serde_json::from_value(raw).unwrap();app.replace_document(old_doc);
        assert!(app.doc.model_features.iter().all(|f|f.version==1&&f.prior_versions.is_empty()));
        let business=app.doc.entities.iter_mut().find(|e|e.id==target).unwrap();business.name="Reviewed component".into();business.storey="L02".into();business.assembly_group="Field review".into();business.property_overrides.insert("custom.reference".into(),"KEPT".into());app.recompute_all();
        let before_volume=volume(&app,target);let before_rev=app.doc.revision;let old_features=app.doc.model_features.clone();let old_entities=app.doc.entities.clone();
        let expected=dec!(0.000588)-Decimal::try_from(std::f64::consts::PI*25.*40./1e9).unwrap();assert!((before_volume-expected).abs()<dec!(0.00000001));
        // Actual rebuild history entry opens the bounded dialog. Invalid early
        // depth invalidates downstream blind cut; no partial change is allowed.
        let first=app.doc.model_features[0].clone();history_click(&mut app,&ctx,&format!("{} · v1 · R{} · 已提交",first.title,first.committed_revision));
        history_click(&mut app,&ctx,"编辑参数 / 重建特征链");assert!(app.cad.model.rebuild.is_some());
        app.cad.model.rebuild.as_mut().unwrap().request.parameters["depth_mm"]=json!(20.);
        render_click(&mut app,&ctx,"生成重建预览");assert!(app.cad.model.rebuild.as_ref().unwrap().error.as_ref().unwrap().contains("盲切"));
        assert_eq!(app.doc.revision,before_rev);assert_eq!(app.doc.model_features,old_features);assert_eq!(app.doc.entities,old_entities);
        app.cad.model.rebuild.as_mut().unwrap().request.parameters["depth_mm"]=json!(120.);
        render_click(&mut app,&ctx,"生成重建预览");
        let preview=app.model_rebuild_preview_entity().unwrap();assert_eq!(preview.id,target);
        assert_eq!(eng_qto::measure_entity_exact(preview).net_volume_m3-before_volume,dec!(0.00012));
        assert_eq!(app.doc.revision,before_rev);assert_eq!(app.doc.entities,old_entities);assert_eq!(app.doc.model_features,old_features);
        // A changed request cannot confirm the old preview.
        app.cad.model.rebuild.as_mut().unwrap().request.parameters["depth_mm"]=json!(125.);assert!(app.confirm_model_rebuild().is_err());
        assert_eq!(app.doc.revision,before_rev);app.cad.model.rebuild.as_mut().unwrap().request.parameters["depth_mm"]=json!(120.);render_click(&mut app,&ctx,"生成重建预览");
        render_click(&mut app,&ctx,"应用重建（一次提交）");assert_eq!(app.doc.revision,before_rev+1);assert_eq!(volume(&app,target)-before_volume,dec!(0.00012));
        assert!(app.doc.model_features.iter().all(|f|f.version==2&&f.prior_versions.len()==1&&f.review_reason.is_none()));
        let entity=app.doc.entities.iter().find(|e|e.id==target).unwrap();assert_eq!(entity.name,"Reviewed component");assert_eq!(entity.storey,"L02");assert_eq!(entity.assembly_group,"Field review");assert_eq!(entity.property_overrides["custom.reference"],"KEPT");
        assert_eq!(app.doc.model_features[0].id,boss);assert_eq!(app.doc.model_features[1].id,cut);assert_eq!(app.doc.model_features[2].id,hole);
        assert_eq!(app.doc.model_features[0].prior_versions[0].parameters["depth_mm"],100.);assert_eq!(app.doc.model_features[0].parameters["depth_mm"],120.);
        assert_eq!(app.doc.model_features[2].predecessor_versions,vec![ModelFeatureVersionRef{id:cut,version:2}]);
        // Cut-only change starts affected versions at the cut, not root boss.
        let v=volume(&app,target);app.start_model_rebuild(cut);app.cad.model.rebuild.as_mut().unwrap().request.parameters["depth_mm"]=json!(50.);app.preview_model_rebuild();app.confirm_model_rebuild().unwrap();
        assert_eq!(v-volume(&app,target),dec!(0.000008));assert_eq!(app.doc.model_features.iter().map(|f|f.version).collect::<Vec<_>>(),vec![2,3,3]);
        // Hole-only change has no effect on the two upstream versions.
        let v=volume(&app,target);app.start_model_rebuild(hole);app.cad.model.rebuild.as_mut().unwrap().request.parameters["diameter_mm"]=json!(20.);app.preview_model_rebuild();app.confirm_model_rebuild().unwrap();
        let expected_delta=Decimal::try_from(std::f64::consts::PI*75.*40./1e9).unwrap();assert!((v-volume(&app,target)-expected_delta).abs()<dec!(0.00000002));
        assert_eq!(app.doc.model_features.iter().map(|f|f.version).collect::<Vec<_>>(),vec![2,3,4]);
        // History and latest versions survive actual ECP encoding, including old measured output hashes.
        let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&app.export_snapshot()).unwrap()).unwrap();assert_eq!(doc.model_features,app.doc.model_features);assert_eq!(doc.entities,app.doc.entities);
        app.replace_document(doc);assert_eq!(app.doc.model_features[2].prior_versions.len(),3);
    }
    #[test]
    fn audited_historical_restore_replays_exact_geometry_as_new_version(){
        let (mut app,ctx,target,boss,cut,hole)=model_chain();
        let original=app.doc.entities.iter().find(|e|e.id==target).unwrap().clone();let original_hash=eng_bundle::model_geometry_sha256(&original);let original_v=volume(&app,target);let first=app.doc.model_features.clone();
        app.start_model_rebuild(boss);app.cad.model.rebuild.as_mut().unwrap().request.parameters["depth_mm"]=json!(120.);app.preview_model_rebuild();app.confirm_model_rebuild().unwrap();
        let current=app.doc.model_features.clone();let current_rev=app.doc.revision;let current_vol=volume(&app,target);
        assert_eq!(current_vol-original_v,dec!(0.00012));
        // A cut's historical result is only exact on its historical input body;
        // restoring cut v1 on boss v2 must refuse, rather than mislabel volume.
        app.start_historical_restore(cut,1);app.preview_model_rebuild();assert!(app.cad.model.rebuild.as_ref().unwrap().error.as_ref().unwrap().contains("历史输入几何"));
        assert_eq!(app.doc.model_features,current);assert_eq!(app.doc.revision,current_rev);assert_eq!(volume(&app,target),current_vol);app.discard_feature();
        // Real UI history-v1 restore entry, then preview and explicit confirmation.
        let boss_now=&app.doc.model_features[0];let label=format!("{} · v{} · R{} · 已提交",boss_now.title,boss_now.version,boss_now.committed_revision);
        history_click(&mut app,&ctx,&label);history_click(&mut app,&ctx,"历史版本（保留，受控还原）");history_click(&mut app,&ctx,"预览还原 v1");
        assert_eq!(app.cad.model.rebuild.as_ref().unwrap().request.restore_version,Some(1));render_click(&mut app,&ctx,"生成重建预览");
        let preview=app.model_rebuild_preview_entity().unwrap();assert_eq!(eng_bundle::model_geometry_sha256(preview),original_hash);assert_eq!(eng_qto::measure_entity_exact(preview).net_volume_m3,original_v);
        assert_eq!(app.doc.model_features,current);assert_eq!(app.doc.revision,current_rev);assert_eq!(volume(&app,target),current_vol);
        app.doc.revision+=1;assert!(app.confirm_model_rebuild().is_err());app.doc.revision=current_rev;
        render_click(&mut app,&ctx,"生成重建预览");render_click(&mut app,&ctx,"应用还原（新版本，一次提交）");
        assert_eq!(app.doc.revision,current_rev+1);assert_eq!(volume(&app,target),original_v);assert_eq!(eng_bundle::model_geometry_sha256(app.doc.entities.iter().find(|e|e.id==target).unwrap()),original_hash);
        assert_eq!(app.doc.model_features.iter().map(|r|r.id).collect::<Vec<_>>(),vec![boss,cut,hole]);
        assert!(app.doc.model_features.iter().all(|f|f.version==3&&f.prior_versions.len()==2&&f.review_reason.is_none()));
        for (f,old) in app.doc.model_features.iter().zip(&first){assert_eq!(f.prior_versions[0],old.version_snapshot());assert_eq!(f.replay_audit.as_ref().unwrap().restored_from_version,Some(1));assert_eq!(f.replay_audit.as_ref().unwrap().trigger_feature_id,boss);}
        assert_eq!(app.doc.model_features[0].replay_audit.as_ref().unwrap().action,"restore_historical_version");assert_eq!(app.doc.model_features[1].replay_audit.as_ref().unwrap().action,"dependency_replay_after_restore");
        assert_eq!(app.doc.model_features[1].predecessor_versions,vec![ModelFeatureVersionRef{id:boss,version:3}]);
        let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&app.export_snapshot()).unwrap()).unwrap();assert_eq!(doc.model_features,app.doc.model_features);app.replace_document(doc);
        assert_eq!(app.doc.model_features[0].prior_versions[1].parameters["depth_mm"],120.);assert_eq!(app.doc.model_features[0].parameters["depth_mm"],100.);
        let audit=app.audit_html();assert!(audit.contains("特征重建与历史还原记录")&&audit.contains("restore_historical_version")&&audit.contains("dependency_replay_after_restore")&&audit.contains("parameter_or_source_rebuild"));
    }
    #[test]
    fn historical_restore_rejects_downstream_failure_and_stale_sketch_without_partial_revision(){
        let (mut app,_ctx,target,boss,cut,_)=model_chain();
        app.start_model_rebuild(boss);app.cad.model.rebuild.as_mut().unwrap().request.parameters["depth_mm"]=json!(120.);app.preview_model_rebuild();app.confirm_model_rebuild().unwrap();
        app.start_model_rebuild(cut);app.cad.model.rebuild.as_mut().unwrap().request.parameters["depth_mm"]=json!(110.);app.preview_model_rebuild();app.confirm_model_rebuild().unwrap();
        let records=app.doc.model_features.clone();let entities=app.doc.entities.clone();let rev=app.doc.revision;let v=volume(&app,target);
        app.start_historical_restore(boss,1);app.preview_model_rebuild();assert!(app.cad.model.rebuild.as_ref().unwrap().error.as_ref().unwrap().contains("盲切"));
        assert_eq!(app.doc.model_features,records);assert_eq!(app.doc.entities,entities);assert_eq!(app.doc.revision,rev);assert_eq!(volume(&app,target),v);app.discard_feature();
        // Historical geometry must not masquerade as current after source changes.
        app.locate_feature_source(boss);let mut d=app.cad.drawing.clone();d.curves[0].resize(120.);app.cad.change(d).unwrap();app.apply_sketch();
        let records=app.doc.model_features.clone();let entities=app.doc.entities.clone();let rev=app.doc.revision;
        app.start_historical_restore(boss,1);app.preview_model_rebuild();assert!(app.cad.model.rebuild.as_ref().unwrap().error.as_ref().unwrap().contains("历史来源草图"));
        assert_eq!(app.doc.model_features,records);assert_eq!(app.doc.entities,entities);assert_eq!(app.doc.revision,rev);
    }
    #[test]
    fn midplane_and_bottom_through_counterbore_rebuild_and_exact_restore(){
        let mut app=EngCraftDesktopApp::initial();let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        app.cad_open(Rect);app.cad.place(p(0.,0.)).unwrap();app.cad.place(p(100.,60.)).unwrap();let mut d=app.cad.drawing.clone();d.z=500.;app.cad.change(d).unwrap();app.apply_sketch();
        app.cad_feature(Op::Boss);app.cad.depth=100.;app.cad.elevation=500.;app.cad.model.midpoint=true;confirm_feature(&mut app,&ctx);
        let target=app.doc.entities.last().unwrap().id;let boss=app.doc.model_features[0].id;assert_eq!(mm(app.doc.entities.last().unwrap().origin.z),450.);
        app.cad_feature(Op::Hole);app.cad.hole=p(70.,40.);app.cad.size=10.;app.cad.through=true;app.cad.reverse=true;app.cad.model.counterbore=true;app.cad.model.bore_d=20.;app.cad.model.bore_h=5.;confirm_feature(&mut app,&ctx);
        let hole=app.doc.model_features[1].id;let original=app.doc.entities.last().unwrap().clone();let original_v=volume(&app,target);let original_hash=eng_bundle::model_geometry_sha256(&original);
        let expected=dec!(0.0006)-Decimal::try_from(std::f64::consts::PI*(25.*100.+75.*5.)/1e9).unwrap();assert!((original_v-expected).abs()<dec!(0.00000001));
        assert_eq!(Body::load(&original).unwrap().0[0].hi,5.);
        // Actual bottom counterbore depth change; bore remains through.
        app.start_model_rebuild(hole);app.cad.model.rebuild.as_mut().unwrap().request.parameters["counterbore_depth_mm"]=json!(10.);app.preview_model_rebuild();app.confirm_model_rebuild().unwrap();
        let after=volume(&app,target);let delta=Decimal::try_from(std::f64::consts::PI*75.*5./1e9).unwrap();assert!((original_v-after-delta).abs()<dec!(0.00000001));
        assert_eq!(Body::load(app.doc.entities.last().unwrap()).unwrap().0[0].hi,10.);
        let rev=app.doc.revision;let entities=app.doc.entities.clone();let records=app.doc.model_features.clone();
        app.start_model_rebuild(hole);app.cad.model.rebuild.as_mut().unwrap().request.parameters["counterbore_diameter_mm"]=json!(8.);app.preview_model_rebuild();assert!(app.cad.model.rebuild.as_ref().unwrap().error.is_some());assert_eq!(app.doc.entities,entities);assert_eq!(app.doc.model_features,records);assert_eq!(app.doc.revision,rev);app.discard_feature();
        app.start_historical_restore(hole,1);app.preview_model_rebuild();assert_eq!(eng_bundle::model_geometry_sha256(app.model_rebuild_preview_entity().unwrap()),original_hash);app.confirm_model_rebuild().unwrap();assert_eq!(volume(&app,target),original_v);assert_eq!(app.doc.model_features[0].version,1);assert_eq!(app.doc.model_features[1].version,3);
        // Convert through bore to 40 mm blind; bottom recess remains 5 mm.
        app.start_model_rebuild(hole);{let p=&mut app.cad.model.rebuild.as_mut().unwrap().request.parameters;p["through"]=json!(false);p["depth_mm"]=json!(40.);}
        app.preview_model_rebuild();app.confirm_model_rebuild().unwrap();let blind=dec!(0.0006)-Decimal::try_from(std::f64::consts::PI*(25.*40.+75.*5.)/1e9).unwrap();assert!((volume(&app,target)-blind).abs()<dec!(0.00000001));
        let rev=app.doc.revision;app.start_model_rebuild(hole);app.cad.model.rebuild.as_mut().unwrap().request.parameters["counterbore_depth_mm"]=json!(40.);app.preview_model_rebuild();assert!(app.cad.model.rebuild.as_ref().unwrap().error.is_some());assert_eq!(app.doc.revision,rev);app.discard_feature();
        app.start_historical_restore(hole,1);app.preview_model_rebuild();app.confirm_model_rebuild().unwrap();assert_eq!(volume(&app,target),original_v);
        // Change centred extrusion depth without moving its midplane, then
        // restore v1 with the current through-hole recipe.
        app.start_model_rebuild(boss);app.cad.model.rebuild.as_mut().unwrap().request.parameters["depth_mm"]=json!(120.);app.preview_model_rebuild();app.confirm_model_rebuild().unwrap();
        let e=app.doc.entities.last().unwrap();assert_eq!(mm(e.origin.z),440.);assert_eq!(mm(e.dims.height),120.);
        let v=dec!(0.00072)-Decimal::try_from(std::f64::consts::PI*(25.*120.+75.*5.)/1e9).unwrap();assert!((volume(&app,target)-v).abs()<dec!(0.00000001));
        app.start_historical_restore(boss,1);app.preview_model_rebuild();app.confirm_model_rebuild().unwrap();assert_eq!(volume(&app,target),original_v);assert_eq!(mm(app.doc.entities.last().unwrap().origin.z),450.);
        // Reverse extrusion with the same depth preserves volume but changes start.
        app.start_model_rebuild(boss);{let p=&mut app.cad.model.rebuild.as_mut().unwrap().request.parameters;p["midpoint"]=json!(false);p["reverse"]=json!(true);}
        app.preview_model_rebuild();app.confirm_model_rebuild().unwrap();assert_eq!(mm(app.doc.entities.last().unwrap().origin.z),400.);assert_eq!(volume(&app,target),original_v);
    }
    #[test]
    fn latest_source_rebuild_clears_review_and_rejects_branch_or_stale_preview(){
        let (mut app,ctx,target,boss,cut,_)=model_chain();let old=volume(&app,target);
        app.locate_feature_source(cut);let mut sk=app.cad.drawing.clone();sk.curves[0].resize(30.);app.cad.change(sk).unwrap();app.apply_sketch();
        assert!(app.doc.model_features[0].review_reason.is_none());assert!(app.doc.model_features[1].review_reason.is_some());assert!(app.doc.model_features[2].review_reason.is_some());
        app.start_model_rebuild(cut);app.cad.model.rebuild.as_mut().unwrap().request.latest_sources=true;app.preview_model_rebuild();
        assert_eq!(old-eng_qto::measure_entity_exact(app.model_rebuild_preview_entity().unwrap()).net_volume_m3,dec!(0.000006));
        let rev=app.doc.revision;app.doc.revision+=1;assert!(app.confirm_model_rebuild().is_err());assert_eq!(volume(&app,target),old);app.doc.revision=rev;
        app.preview_model_rebuild();app.confirm_model_rebuild().unwrap();assert_eq!(old-volume(&app,target),dec!(0.000006));assert!(app.doc.model_features.iter().all(|f|f.review_reason.is_none()));
        assert_eq!(app.doc.model_features[1].sketch.as_ref().unwrap().version,2);assert_eq!(app.doc.model_features[0].version,1);
        assert_eq!(app.doc.model_features[1].version,2);assert_eq!(app.doc.model_features[2].version,2);
        // New latest footprint is too narrow for the existing hole location.
        // The cut itself fits, but the subsequent HOLE rejects: entire chain stays unchanged.
        app.locate_feature_source(boss);let mut narrow=app.cad.drawing.clone();narrow.curves[0].resize(60.);app.cad.change(narrow).unwrap();app.apply_sketch();
        let entities=app.doc.entities.clone();let records=app.doc.model_features.clone();let rev=app.doc.revision;
        app.start_model_rebuild(boss);app.cad.model.rebuild.as_mut().unwrap().request.latest_sources=true;app.preview_model_rebuild();
        assert!(app.cad.model.rebuild.as_ref().unwrap().error.as_ref().unwrap().contains("孔"));assert_eq!(app.doc.entities,entities);assert_eq!(app.doc.model_features,records);assert_eq!(app.doc.revision,rev);app.discard_feature();
        app.locate_feature_source(boss);let mut restored=app.cad.drawing.clone();restored.curves[0].resize(100.);app.cad.change(restored).unwrap();app.apply_sketch();
        app.start_model_rebuild(boss);app.cad.model.rebuild.as_mut().unwrap().request.latest_sources=true;app.preview_model_rebuild();app.confirm_model_rebuild().unwrap();
        // A genuine downstream pattern is out of this safe linear-chain scope.
        app.selected_id=Some(target);app.cad_feature(Op::Pattern);app.cad.count=2;confirm_feature(&mut app,&ctx);let entities=app.doc.entities.clone();let records=app.doc.model_features.clone();
        app.start_model_rebuild(boss);assert!(app.cad.model.rebuild.is_none());assert_eq!(app.doc.entities,entities);assert_eq!(app.doc.model_features,records);
    }
}

#[cfg(test)]
#[test]
fn r18f_actual_absolute_cut_plane_rebuild_fixed_world_elevation(){
    use crate::compact_ui_tests::{full_click,capture_context,click};
    let mut a=EngCraftDesktopApp::blank();a.cad_open(Rect);a.cad.place(p(0.,0.)).unwrap();a.cad.place(p(4000.,3000.)).unwrap();click(&mut a,"应用草图");click(&mut a,"拉伸");a.cad.depth=2000.;a.cad.elevation=100.;a.cad.model.name="R18F STOCK".into();crate::compact_ui_tests::capture(&mut a,"R18F_zh_stock");click(&mut a,"✓ 确认特征  Enter");let id=a.doc.entities[0].id;let boss=a.doc.model_features[0].id;
    a.new_working_sketch();a.cad.start(Rect);a.cad.place(p(1000.,1000.)).unwrap();a.cad.place(p(2000.,2000.)).unwrap();click(&mut a,"应用草图");a.selected_id=Some(id);a.switch_module(ModuleId::Features);
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"拉伸切除");if a.cad.through{full_click(&mut a,&ctx,"完全贯穿");}full_click(&mut a,&ctx,"到明确世界Z标高");assert_eq!(a.cad.model.end_world_z,Some(1100.));
    let q=|e:&EngineeringEntity|eng_qto::measure_entity_exact(e).net_volume_m3;
    capture_context(&mut a,&ctx,"R18F_zh_preview");assert_eq!(q(a.cad.preview.as_ref().unwrap()),dec!(23));assert_eq!(q(&a.doc.entities[0]),dec!(24));
    // Candidate controls actually select termination mode. Invalid boundary and cancellation leave old geometry intact.
    a.cad.model.end_world_z=Some(100.);capture_context(&mut a,&ctx,"R18F_zh_invalid_boundary");assert!(a.cad.preview.is_none());assert_eq!(q(&a.doc.entities[0]),dec!(24));click(&mut a,"取消  Esc");assert_eq!(a.doc.entities.len(),1);
    a.ui_lang=UiLang::EnUs;let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"Extrude cut");if a.cad.through{full_click(&mut a,&ctx,"Through all");}full_click(&mut a,&ctx,"Terminate at explicit world Z");capture_context(&mut a,&ctx,"R18F_en_preview");assert_eq!(q(a.cad.preview.as_ref().unwrap()),dec!(23));full_click(&mut a,&ctx,"✓ Confirm feature  Enter");assert_eq!(q(&a.doc.entities[0]),dec!(23));
    let cut=a.doc.model_features[1].clone();assert_eq!(cut.parameters["end_world_z_mm"],json!(1100.));assert!(cut.parameters["depth_mm"].is_null());assert_eq!(cut.outputs[0].entity_id,id);
    // Rebuild increases the top elevation, not the fixed termination elevation.
    a.ui_lang=UiLang::ZhCn; a.start_model_rebuild(boss);a.cad.model.rebuild.as_mut().unwrap().request.parameters["depth_mm"]=json!(2600.);a.preview_model_rebuild();assert!(a.model_rebuild_preview_entity().is_some(),"{:?}",a.cad.model.rebuild.as_ref().unwrap().error);assert_eq!(q(a.model_rebuild_preview_entity().unwrap()),dec!(29.6));crate::compact_ui_tests::capture(&mut a,"R18F_zh_rebuild");a.confirm_model_rebuild().unwrap();assert_eq!(q(&a.doc.entities[0]),dec!(29.6));assert_eq!(a.doc.model_features[1].parameters["end_world_z_mm"],json!(1100.));assert_eq!(a.doc.model_features[1].prior_versions[0].parameters["end_world_z_mm"],json!(1100.));
    let body=Body::load(&a.doc.entities[0]).unwrap();assert_eq!(body.0.len(),2);assert_eq!(body.0[0].hi,1000.);assert_eq!(body.0[1].lo,1000.);assert_eq!(body.0[1].hi,2600.);
    a.start_model_rebuild(boss);a.cad.model.rebuild.as_mut().unwrap().request.parameters["depth_mm"]=json!(1000.);a.preview_model_rebuild();assert!(a.model_rebuild_preview_entity().is_none());assert_eq!(q(&a.doc.entities[0]),dec!(29.6));a.discard_feature();
    let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.doc).unwrap()).unwrap();assert_eq!(q(&doc.entities[0]),dec!(29.6));assert_eq!(doc.model_features[1].parameters["end_world_z_mm"],json!(1100.));
    let mut hole=Cad::default();hole.op=Op::Hole;hole.through=false;hole.size=100.;hole.hole=p(500.,500.);hole.model.end_world_z=Some(600.);hole.reverse=true;let out=hole.operation(Some(&doc.entities[0])).unwrap();let b=Body::load(&out).unwrap();assert_eq!(b.0[0].hi,500.);assert!(q(&out)<dec!(29.6));hole.through=true;assert!(hole.operation(Some(&doc.entities[0])).is_err());
    println!("R18F fixed end worldZ1100, stock bottom100 top2100: 24-1=23m3; rebuilt top2700: 31.2-1.6=29.6m3, same Z1100; invalid endpoint rejected; ECP and bottom hole mode verified");
}
