//! Scope-bound, previewed atomic property assignment. No geometry mutation.
use super::*;

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,serde::Serialize)]
pub(super) enum Scope{#[default] Current,Category,Group,All}
impl Scope{
    const ALL:[Self;4]=[Self::Current,Self::Category,Self::Group,Self::All];
    fn label(self)->&'static str{match self{Self::Current=>"当前构件",Self::Category=>"相同类别",Self::Group=>"相同分组",Self::All=>"全工程"}}
}
#[derive(Clone,Debug,PartialEq,Eq,serde::Serialize)]
pub(super) enum BatchKind{Rules,Material(String),Classify{index:usize,stage:RibaStage,replace:bool},Clear}
impl BatchKind{fn label(&self)->&'static str{match self{Self::Rules=>"规则批配",Self::Material(_)=>"材料范围赋值",Self::Classify{..}=>"PBS/CBS 成对赋码",Self::Clear=>"清空成对标签"}}}
#[derive(Clone,Debug,PartialEq,Eq,serde::Serialize)]
pub(super) struct Request{pub scope:Scope,pub anchor:Option<Uuid>,pub kind:BatchKind,pub priority_conflicts:bool}
#[derive(Clone,Debug,PartialEq,Eq,serde::Serialize)]
struct Change{entity_id:Uuid,before_material:Option<String>,after_material:Option<String>,before_classification:TagClassification,after_classification:TagClassification,rule:Option<(String,u64,usize)>}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct Plan{
    request:Request,revision:u32,rule_set_revision:u64,fingerprint:String,scope_count:usize,
    changes:Vec<Change>,rows:Vec<(String,String)>,pub(super) locked:usize,pub(super) conflicts:usize,pub(super) missing:usize,
    errors:Vec<String>,pub(super) projected:Option<(Decimal,Decimal,Decimal)>,projected_direct:Option<Decimal>,pricing_issues:Vec<String>,carbon_issues:Vec<String>,
    known_before:Option<(Decimal,Decimal,Decimal,Decimal)>,counts:Option<([usize;3],[usize;3])>,before_quantity:Vec<eng_qto::QtoLineItem>,after_quantity:Vec<eng_qto::QtoLineItem>,before_boq:Vec<serde_json::Value>,after_boq:Vec<serde_json::Value>,before_carbon:Vec<serde_json::Value>,after_carbon:Vec<serde_json::Value>,
}
fn text_label(c:&TagClassification)->String{match c{TagClassification::Draft=>"Draft".into(),TagClassification::Classified{pbs,cbs}=>format!("{} / {} ({})",pbs.full_code(),cbs.cbs_code,cbs.unit)}}
impl EngCraftDesktopApp{
    fn batch_request(&self,kind:BatchKind,scope:Scope)->Request{
        Request{kind,scope,anchor:self.selected_id,priority_conflicts:self.props_state.batch_priority_conflicts}
    }
    #[cfg(test)]
    pub(super) fn rule_plan(&self)->Plan{self.make_batch_plan(self.batch_request(BatchKind::Rules,self.props_state.batch_scope))}
    fn batch_guard(&self,own:bool)->Result<(),String>{
        if self.doc.revision==u32::MAX||self.doc.material_audit.len()>=4096{return Err("材料审计或工程修订已达上限，旧记录保留".into());}
        if self.manager.component_edit_pending()||(!own&&self.manager.rules.is_some())||self.collaboration_pending().iter().any(|r|!own||*r!="构件或赋码事务"){
            return Err("请先确认或取消其他工作候选".into());
        }
        Ok(())
    }
    fn stage_batch(&mut self,request:Request){
        if let Err(e)=self.batch_guard(false){self.notify(e,true);return;}
        self.manager.rules=Some(self.make_batch_plan(request));
    }
    fn batch_fingerprint(&self)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value((&self.doc.project_id,&self.doc.project_code,&self.doc.entities,&self.doc.property_library,&self.doc.costing_config,&self.fx)).unwrap()).unwrap())}
    fn batch_current(&self,p:&Plan)->bool{
        p.revision==self.doc.revision&&p.rule_set_revision==self.doc.property_library.rule_set_revision&&p.fingerprint==self.batch_fingerprint()&&(p.request.scope==Scope::All||p.request.anchor==self.selected_id)&&self.batch_guard(true).is_ok()
    }
    pub(crate) fn preview_rules(&mut self){let r=self.batch_request(BatchKind::Rules,self.props_state.batch_scope);self.stage_batch(r);}
    pub(crate) fn preview_current_classification(&mut self){self.preview_classify(Scope::Current,true);}
    pub(super) fn preview_classify(&mut self,scope:Scope,replace:bool){
        let Some(index)=self.selected_tpl_idx else{self.notify("请选择赋码模板",true);return;};
        let request=self.batch_request(BatchKind::Classify{index,stage:self.props_state.riba_stage,replace},scope);
        self.stage_batch(request);
    }
    pub(super) fn preview_clear_tags(&mut self){
        let request=self.batch_request(BatchKind::Clear,Scope::Current);
        self.stage_batch(request);
    }
    pub(super) fn preview_current_material(&mut self,id:Uuid,pid:String){
        if Some(id)!=self.selected_id{self.notify("基准构件已变化，请重新选择范围并预览",true);return;}
        if self.doc.property_library.get(&pid).is_none(){self.notify("目标材料不存在",true);return;}
        let request=self.batch_request(BatchKind::Material(pid),Scope::Current);
        self.stage_batch(request);
    }
    pub(super) fn make_batch_plan(&self,request:Request)->Plan{
        let fingerprint=self.batch_fingerprint();
        let mut p=Plan{request:request.clone(),revision:self.doc.revision,rule_set_revision:self.doc.property_library.rule_set_revision,fingerprint,scope_count:0,changes:vec![],rows:vec![],locked:0,conflicts:0,missing:0,errors:vec![],projected:None,projected_direct:None,pricing_issues:vec![],carbon_issues:vec![],known_before:None,counts:None,before_quantity:vec![],after_quantity:vec![],before_boq:vec![],after_boq:vec![],before_carbon:vec![],after_carbon:vec![]};
        let anchor=request.anchor.and_then(|id|self.doc.entities.iter().find(|e|e.id==id));
        if request.scope!=Scope::All&&anchor.is_none(){p.errors.push("该作用范围须选定一个仍存在的基准构件".into());return p;}
        if request.scope==Scope::Group&&anchor.is_some_and(|e|e.assembly_group.trim().is_empty()){p.errors.push("所选构件分组为空，不能按分组批配".into());return p;}
        if self.cad_active(){p.errors.push("请先结束草图或特征编辑".into());return p;}
        let mut ids=HashSet::new();
        if self.doc.entities.iter().any(|e|!ids.insert(e.id)){p.errors.push("工程存在重复构件ID，不能批配".into());return p;}
        if matches!(request.kind,BatchKind::Rules){
            let mut ids=HashSet::new();
            if self.doc.property_library.rules.iter().any(|r|r.id.trim().is_empty()||!ids.insert(&r.id)||r.version==0){p.errors.push("规则ID重复/缺失或版本无效，不能批配".into());return p;}
        }
        let templates=default_paired_templates();
        let mut seq=self.doc.entities.iter().filter_map(|e|e.classification.pbs().map(|x|x.sequence)).max().unwrap_or(0);
        let mut entities=self.doc.entities.clone();
        let mut classified_categories=HashSet::new();
        let mut order:Vec<usize>=(0..entities.len()).collect();
        order.sort_by_key(|i|entities[*i].id);
        for i in order{
            let e=&mut entities[i];
            let scoped=match request.scope{Scope::All=>true,Scope::Current=>Some(e.id)==request.anchor,Scope::Category=>anchor.is_some_and(|a|a.category==e.category),Scope::Group=>anchor.is_some_and(|a|a.assembly_group==e.assembly_group)};
            if !scoped{continue;}p.scope_count+=1;
            if e.is_reference_geometry()&&!matches!(request.kind,BatchKind::Clear){p.rows.push((format!("{} · 参照跳过",e.name),format!("{} · Reference; skipped",e.name)));continue;}
            let mut desired=e.property_id.clone();let mut classification=e.classification.clone();let mut source=None;
            let mut reason=String::new();let mut reason_en=String::new();
            match &request.kind{
                BatchKind::Rules=>{
                    let matches=self.doc.property_library.matching_rules(e.category.as_str(),e.classification.pbs().map(|p|p.uniclass_code.as_str()),e.classification.cbs().map(|c|c.cbs_code.as_str()));
                    let Some((priority,rule))=matches.first().copied() else{p.rows.push((format!("{} · 无命中规则",e.name),format!("{} · No matching rule",e.name)));continue;};
                    let conflict=matches.iter().any(|(_,r)|r.assign_property_id!=rule.assign_property_id);
                    if conflict{p.conflicts+=1;let details=matches.iter().map(|(i,r)|format!("#{} {} v{} → {}",i+1,r.name,r.version,r.assign_property_id)).collect::<Vec<_>>().join(" / ");reason=format!(" · 冲突：{details}");reason_en=format!(" · Conflict: {details}");}
                    if e.locked_by.is_some(){p.locked+=1;p.rows.push((format!("{} · 锁定跳过{reason}",e.name),format!("{} · Locked; skipped{reason_en}",e.name)));continue;}
                    if conflict&&!request.priority_conflicts{p.errors.push(format!("{}：冲突未解决",e.name));p.rows.push((format!("{} · 拒绝自动决定{reason}",e.name),format!("{} · Automatic resolution rejected{reason_en}",e.name)));continue;}
                    desired=Some(rule.assign_property_id.clone());source=Some((rule.id.clone(),rule.version,priority+1));
                    reason=format!(" · #{} {} v{}{}{}",priority+1,rule.name,rule.version,reason,if conflict{" · 已选择列表最高优先"}else{""});reason_en=format!(" · #{} {} v{}{}{}",priority+1,rule.name,rule.version,reason_en,if conflict{" · Highest list priority selected"}else{""});
                }
                BatchKind::Material(pid)=>desired=Some(pid.clone()),
                BatchKind::Classify{index,stage,replace}=>{
                    if !*replace&&!matches!(e.classification,TagClassification::Draft){p.rows.push((format!("{} · 已赋码，保留",e.name),format!("{} · Classified; retained",e.name)));continue;}
                    if e.locked_by.is_some(){p.locked+=1;p.rows.push((format!("{} · 锁定跳过",e.name),format!("{} · Locked; skipped",e.name)));continue;}
                    classified_categories.insert(e.category);
                    let Some(t)=templates.get(*index)else{p.errors.push("无效赋码模板".into());break;};
                    if (t.id=="tpl-nrm2-ws11-slab"&&e.category!=EntityCategory::BimSlab)||(t.id=="tpl-nrm2-ws11-wall"&&e.category!=EntityCategory::BimWall)||(t.id=="tpl-nrm2-ws11-beam"&&e.category!=EntityCategory::BimBeam)||(t.id=="tpl-nrm2-ws11-column"&&e.category!=EntityCategory::BimColumn)||(t.id=="tpl-nrm2-ws15-beam"&&e.category!=EntityCategory::BimBeam)||(t.id=="tpl-nrm2-ws15-column"&&e.category!=EntityCategory::BimColumn){p.errors.push("NRM2首批设计模板与构件类别不符".into());continue;}
                    let n=if let Some(tag)=e.classification.pbs(){tag.sequence}else{let Some(n)=seq.checked_add(1)else{p.errors.push("PBS编号已用尽，本批次拒绝".into());break;};seq=n;n};
                    let a=PbsTag::new(&self.doc.project_code,*stage,&e.storey,&t.uniclass_code,&t.role,n,&e.name);
                    let b=CbsTag::new(&self.doc.costing_config.standard_pack_id,&t.cbs_code,&t.nrm_work_section,&t.boq_description,&t.unit,t.composite_recipe.as_deref());
                    match (a,b){(Ok(a),Ok(b))=>classification=TagClassification::Classified{pbs:a,cbs:b},(Err(e),_)|(_,Err(e))=>{p.errors.push(e.to_string());continue;}}
                }
                BatchKind::Clear=>classification=TagClassification::Draft,
            }
            if e.locked_by.is_some(){p.locked+=1;p.rows.push((format!("{} · 锁定跳过",e.name),format!("{} · Locked; skipped",e.name)));continue;}
            if matches!(request.kind,BatchKind::Rules|BatchKind::Material(_)){
                if let Some(pid)=&desired{if self.doc.property_library.get(pid).is_none_or(|m|m.validate().is_err()){
                    p.missing+=1;p.errors.push(format!("{}：目标材料 {} 不存在或无效",e.name,pid));p.rows.push((format!("{} · 无效材料{reason}",e.name),format!("{} · Invalid material{reason_en}",e.name)));continue;
                }}
            }
            let changed=e.property_id!=desired||e.classification!=classification;
            let summary=match request.kind{
                BatchKind::Rules|BatchKind::Material(_)=>format!("材料 {} → {}",e.property_id.as_deref().unwrap_or("未分配"),desired.as_deref().unwrap_or("未分配")),
                _=>format!("{} → {}",text_label(&e.classification),text_label(&classification)),
            };
            let summary_en=match request.kind{
                BatchKind::Rules|BatchKind::Material(_)=>format!("Material {} → {}",e.property_id.as_deref().unwrap_or("Unassigned"),desired.as_deref().unwrap_or("Unassigned")),
                _=>summary.clone(),
            };
            p.rows.push((format!("{} · {summary} · {}{reason}",e.name,if changed{"待更新"}else{"不变"}),format!("{} · {summary_en} · {}{reason_en}",e.name,if changed{"Pending update"}else{"Unchanged"})));
            if changed{
                p.changes.push(Change{entity_id:e.id,before_material:e.property_id.clone(),after_material:desired.clone(),before_classification:e.classification.clone(),after_classification:classification.clone(),rule:source});
                e.property_id=desired;e.classification=classification;
            }
        }
        if classified_categories.len()>1{p.errors.push("多种构件类别不可用同一模板一键赋码；请先缩小到同类构件范围".into());}
        let mut pbs_codes=HashSet::new();
        if entities.iter().filter_map(|e|e.classification.pbs()).any(|x|!pbs_codes.insert(x.full_code())){p.errors.push("候选存在重复完整PBS编号，本批次拒绝".into());}
        if p.errors.is_empty()&&!p.changes.is_empty(){
            let q0=eng_qto::run_qto_with_policy(&self.doc.entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());let c0=evaluate_costing(&q0,&self.doc.property_library,&self.doc.costing_config,&self.fx);
            let q=eng_qto::run_qto_with_policy(&entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());let c=evaluate_costing(&q,&self.doc.property_library,&self.doc.costing_config,&self.fx);
            p.projected=Some((q.total_mass_kg,c.grand_total_incl_tax,c.total_embodied_carbon_tco2e));p.projected_direct=Some(c.direct_cost_total);
            p.known_before=Some((q0.total_mass_kg,c0.grand_total_incl_tax,c0.total_embodied_carbon_tco2e,c0.direct_cost_total));
            p.counts=Some(([q0.lines.len(),c0.boq_lines.len(),q0.unclassified_draft_ids.len()],[q.lines.len(),c.boq_lines.len(),q.unclassified_draft_ids.len()]));
            p.pricing_issues=c.pricing_issues.clone();p.carbon_issues=c.carbon_issues.clone();
            let ids=p.changes.iter().map(|x|x.entity_id).collect::<HashSet<_>>();
            p.before_quantity=q0.lines.into_iter().filter(|l|ids.contains(&l.entity_id)).collect();
            p.after_quantity=q.lines.into_iter().filter(|l|ids.contains(&l.entity_id)).collect();
            p.before_boq=c0.boq_lines.iter().filter(|l|ids.contains(&l.entity_id)).map(|l|serde_json::to_value(l).unwrap()).collect();
            p.after_boq=c.boq_lines.iter().filter(|l|ids.contains(&l.entity_id)).map(|l|serde_json::to_value(l).unwrap()).collect();
            p.before_carbon=c0.carbon_lines.iter().filter(|l|ids.contains(&l.entity_id)).map(|l|serde_json::to_value(l).unwrap()).collect();
            p.after_carbon=c.carbon_lines.iter().filter(|l|ids.contains(&l.entity_id)).map(|l|serde_json::to_value(l).unwrap()).collect();
        }
        p
    }
    pub(super) fn commit_batch(&mut self,p:&Plan)->Result<usize,String>{
        self.batch_guard(true)?;
        if p.request.scope!=Scope::All&&p.request.anchor!=self.selected_id{return Err("基准构件已变化，请重新选择范围并预览".into());}
        if !self.batch_current(p)||*p!=self.make_batch_plan(p.request.clone()){return Err("工程、材料、规则或锁定状态已变化，请重新预览".into());}
        if !p.errors.is_empty(){return Err(p.errors.join("；"));}
        if p.changes.is_empty(){return Ok(0);}
        let map:BTreeMap<_,_>=p.changes.iter().map(|c|(c.entity_id,c)).collect();
        let geometry=self.doc.entities.iter().filter(|e|map.contains_key(&e.id)).map(|e|(e.id,eng_bundle::model_geometry_sha256(e))).collect::<BTreeMap<_,_>>();
        let snapshots=|before:bool|p.changes.iter().filter_map(|c|{
            let pid=if before{c.before_material.as_ref()}else{c.after_material.as_ref()}?;
            self.doc.property_library.get(pid).map(|p|(pid.clone(),p.clone()))
        }).collect::<BTreeMap<_,_>>();
        let op=match p.request.kind{BatchKind::Rules=>"rule_assignment",BatchKind::Material(_)=>"scoped_material_assignment",BatchKind::Classify{..}=>"classification_batch",BatchKind::Clear=>"classification_clear"};
        let before=serde_json::json!({"entries":p.changes.iter().map(|c|serde_json::json!({"entity_id":c.entity_id,"material":c.before_material,"classification":c.before_classification})).collect::<Vec<_>>(),"profiles":snapshots(true),"quantity_rows":p.before_quantity,"priced_rows":p.before_boq,"carbon_rows":p.before_carbon,"geometry_sha256":geometry});
        let input_sha=eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value((&p.fingerprint,&p.request,&p.changes)).unwrap()).unwrap());
        let after=serde_json::json!({"entries":p.changes,"scope":p.request.scope.label(),"anchor":p.request.anchor,"rule_set_revision":p.rule_set_revision,"priority_conflicts":p.request.priority_conflicts,"profiles":snapshots(false),"quantity_rows":p.after_quantity,"priced_rows":p.after_boq,"carbon_rows":p.after_carbon,"geometry_sha256":geometry,"pricing_issues":p.pricing_issues,"carbon_issues":p.carbon_issues,"input_sha256":input_sha,"source_sha256":p.fingerprint,"request":p.request});
        if serde_json::to_vec(&(&before,&after)).map_err(|e|e.to_string())?.len()>8*1024*1024{return Err("材料审计证据超过8MiB；请缩小作用范围".into());}
        // Refresh the committed before-cache from the actual source, never a stale UI cache.
        self.qto=eng_qto::run_qto_with_policy(&self.doc.entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());
        self.cost=evaluate_costing(&self.qto,&self.doc.property_library,&self.doc.costing_config,&self.fx);
        for e in &mut self.doc.entities{
            if let Some(c)=map.get(&e.id){e.property_id=c.after_material.clone();e.classification=c.after_classification.clone();}
        }
        let targets=p.changes.iter().map(|x|x.entity_id).collect();
        self.material_changed(op,before,after,targets);
        self.props_sync_selected_profile();
        Ok(p.changes.len())
    }
    fn update_rule_set(&mut self,mut rules:Vec<BatchAssignmentRule>)->Result<(),String>{
        let old=self.doc.property_library.rules.clone();
        if rules==old{return Ok(());}
        let next=self.doc.property_library.rule_set_revision.checked_add(1).ok_or("规则库版本已用尽")?;
        let mut ids=HashSet::new();
        for (i,r) in rules.iter_mut().enumerate(){
            if r.id.trim().is_empty()||r.name.trim().is_empty()||!ids.insert(r.id.clone()){return Err("规则ID重复/空名称".into());}
            if r.enabled&&self.doc.property_library.get(&r.assign_property_id).is_none_or(|p|p.validate().is_err())&&!old.iter().any(|b|b==r){return Err(format!("{}：新增/修改的启用规则材料无效",r.name));}
            if let Some((old_i,before))=old.iter().enumerate().find(|(_,x)|x.id==r.id){
                if old_i!=i||*before!=*r{r.version=before.version.checked_add(1).ok_or("规则版本已用尽")?;}
            }else{r.version=1;}
        }
        let old_rev=self.doc.revision;
        let doc_revision=old_rev.checked_add(1).ok_or("工程修订已用尽")?;
        self.doc.property_library.rules=rules.clone();self.doc.property_library.rule_set_revision=next;
        self.doc.revision=doc_revision;self.doc.updated_at=Utc::now();
        self.doc.material_audit.push(serde_json::json!({"id":Uuid::new_v4(),"operation":"rule_set_update","at":Utc::now(),"revision_before":old_rev,"revision_after":self.doc.revision,"rule_set_revision":next,"before":old,"after":rules,"targets":[]}));
        Ok(())
    }
    pub(super) fn batch_editor(&mut self,ui:&mut Ui){
        Self::group_box(ui,crate::localize::tr(ui.ctx(),"作用范围与事务预览"),|ui|{
            ui.horizontal_wrapped(|ui|{for s in Scope::ALL{ui.selectable_value(&mut self.props_state.batch_scope,s,crate::localize::tr(ui.ctx(),s.label()));}});
            let scope=self.props_state.batch_scope;
            if let Some(a)=self.selected_id.and_then(|id|self.doc.entities.iter().find(|e|e.id==id)){ui.small(crate::localize::tr_message(ui.ctx(),format!("基准构件：{} · {} / {}",a.name,a.category.as_str(),a.assembly_group)));}
            else if scope!=Scope::All{ui.small(crate::localize::tr(ui.ctx(),"选择构件作为范围基准。"));}
            let current=self.props_state.batch_material_id.clone();
            egui::ComboBox::from_id_salt("batch-material").selected_text(self.doc.property_library.get(&current).map_or(crate::localize::tr(ui.ctx(),"选择目标材料"),|p|p.name.as_str())).show_ui(ui,|ui|{
                for p in self.doc.property_library.profiles.values(){ui.selectable_value(&mut self.props_state.batch_material_id,p.id.clone(),&p.name);}
            });
            if crate::icons::action_button(ui,crate::icons::SwIcon::TreeMaterial,"预览范围材料赋值",true,false).clicked(){let r=self.batch_request(BatchKind::Material(self.props_state.batch_material_id.clone()),scope);self.stage_batch(r);}
            ui.separator();let templates=default_paired_templates();let t=self.selected_tpl_idx.and_then(|i|templates.get(i));
            egui::ComboBox::from_id_salt("batch-template").selected_text(t.map_or(crate::localize::tr(ui.ctx(),"选择赋码模板"),|t|t.label.as_str())).show_ui(ui,|ui|{
                for (i,t) in templates.iter().enumerate(){ui.selectable_value(&mut self.selected_tpl_idx,Some(i),format!("{} · {}",t.label,t.unit));}
            });
            egui::ComboBox::from_id_salt("batch-riba-stage").selected_text(format!("RIBA {}",self.props_state.riba_stage.code())).show_ui(ui,|ui|{
                for (i,s) in [RibaStage::S0StrategicDefinition,RibaStage::S1PreparationAndBrief,RibaStage::S2ConceptDesign,RibaStage::S3SpatialCoordination,RibaStage::S4TechnicalDesign,RibaStage::S5ManufacturingAndConstruction,RibaStage::S6Handover,RibaStage::S7Use].iter().enumerate(){ui.selectable_value(&mut self.props_state.riba_stage,*s,format!("RIBA {i}"));}
            });
            ui.checkbox(&mut self.props_state.batch_replace_tags,crate::localize::tr(ui.ctx(),"允许替换已有成对标签（保留PBS序号）"));
            if crate::icons::action_button(ui,crate::icons::SwIcon::DualTags,"预览范围成对赋码",true,false).clicked(){self.preview_classify(scope,self.props_state.batch_replace_tags);}
            ui.small(crate::localize::tr(ui.ctx(),"同类模板 · 锁定项跳过"));
            ui.checkbox(&mut self.props_state.batch_priority_conflicts,crate::localize::tr(ui.ctx(),"明确采用最高列表优先级解决冲突"));
            if crate::icons::action_button(ui,crate::icons::SwIcon::RuleBolt,"预览规则批配",true,false).clicked(){self.preview_rules();}

        });
        ui.collapsing(crate::localize::tr(ui.ctx(),"规则库 · 优先级"),|ui|{
            ui.label(crate::localize::tr_message(ui.ctx(),format!("规则库版本 V{}",self.doc.property_library.rule_set_revision)));
            let mut rules=self.doc.property_library.rules.clone();let mut move_op=None;
            for (i,r) in rules.iter_mut().enumerate(){
                ui.horizontal(|ui|{
                    ui.checkbox(&mut r.enabled,"");
                    if i>0&&crate::icons::action_button_target(ui,SwIcon::RebuildTrafficLight,"规则优先级上移",&r.name,"↑",true,false).clicked(){move_op=Some((i,i-1));}
                    let title=if r.name.chars().count()>37{format!("{}…",r.name.chars().take(37).collect::<String>())}else{r.name.clone()};
                    ui.label(format!("#{} {} v{}",i+1,title,r.version)).on_hover_text(&r.name);
                });
                ui.small(crate::localize::tr_message(ui.ctx(),format!("目标：{}",r.assign_property_id)));
                ui.small(crate::localize::tr_message(ui.ctx(),format!("类别：{} · Uniclass：{} · CBS：{}",r.match_category.as_deref().unwrap_or("*"),r.match_uniclass_prefix.as_deref().unwrap_or("*"),r.match_cbs_prefix.as_deref().unwrap_or("*"))));
            }
            if let Some((a,b))=move_op{rules.swap(a,b);}
            if rules!=self.doc.property_library.rules{match self.update_rule_set(rules){Ok(())=>self.notify("规则库已更新版本，未应用到任何构件",false),Err(e)=>self.notify(e,true)}}
            Self::prop_row(ui,"名称:",&mut self.props_state.new_rule_name);
            egui::ComboBox::from_id_salt("rule-category").selected_text(if self.props_state.new_rule_cat.is_empty(){crate::localize::tr(ui.ctx(),"类别（不限）")}else{self.props_state.new_rule_cat.as_str()}).show_ui(ui,|ui|{
                ui.selectable_value(&mut self.props_state.new_rule_cat,String::new(),crate::localize::tr(ui.ctx(),"不限类别"));
                for cat in [EntityCategory::MepSkidFrame,EntityCategory::MepPipe,EntityCategory::MepDuct,EntityCategory::MepCableTray,EntityCategory::MepEquipment,EntityCategory::BimColumn,EntityCategory::BimBeam,EntityCategory::BimSlab,EntityCategory::BimWall,EntityCategory::BimCurtainWall,EntityCategory::SiteEarthworks,EntityCategory::SketchExtrusion]{ui.selectable_value(&mut self.props_state.new_rule_cat,cat.as_str().into(),cat.as_str());}
            });
            Self::prop_row(ui,"CBS 前缀:",&mut self.props_state.new_rule_cbs);
            Self::prop_row(ui,"Uniclass 前缀:",&mut self.props_state.new_rule_uniclass);
            egui::ComboBox::from_id_salt("rule-material").selected_text(self.doc.property_library.get(&self.props_state.new_rule_prop_id).map_or(crate::localize::tr(ui.ctx(),"选择目标材料"),|p|p.name.as_str())).show_ui(ui,|ui|{
                for p in self.doc.property_library.profiles.values(){ui.selectable_value(&mut self.props_state.new_rule_prop_id,p.id.clone(),&p.name);}
            });
            ui.checkbox(&mut self.props_state.allow_global_rule,crate::localize::tr(ui.ctx(),"明确允许空条件规则匹配所有范围内构件"));
            if crate::icons::action_button(ui,SwIcon::InsertComponent,"+ 添加规则",true,false).clicked(){
                fn opt(s:&str)->Option<String>{(!s.trim().is_empty()).then(||s.trim().to_owned())}
                let rule=BatchAssignmentRule{id:format!("rule-custom-{}",Uuid::new_v4()),version:1,name:self.props_state.new_rule_name.trim().into(),match_category:opt(&self.props_state.new_rule_cat),match_uniclass_prefix:opt(&self.props_state.new_rule_uniclass),match_cbs_prefix:opt(&self.props_state.new_rule_cbs),assign_property_id:self.props_state.new_rule_prop_id.clone(),enabled:true};
                if rule.match_category.is_none()&&rule.match_uniclass_prefix.is_none()&&rule.match_cbs_prefix.is_none()&&!self.props_state.allow_global_rule{self.notify("空条件须明确允许全匹配",true);}
                else{let mut rules=self.doc.property_library.rules.clone();rules.push(rule);match self.update_rule_set(rules){Ok(())=>self.notify("已添加新规则，尚未应用",false),Err(e)=>self.notify(e,true)}}
            }
        });
    }
    pub(crate) fn rule_window(&mut self,ctx:&egui::Context){
        let Some(p)=self.manager.rules.take() else{return};
        let current=self.batch_current(&p);
        let same_target=p.request.scope==Scope::All||p.request.anchor==self.selected_id;
        let (mut open,mut apply,mut refresh,mut cancel)=(true,false,false,false);
        egui::Window::new(crate::localize::tr_message(ctx,format!("{} · 事务预览",crate::localize::tr(ctx,p.request.kind.label())))).id(egui::Id::new("property-batch-preview")).open(&mut open).default_width(670.).show(ctx,|ui|{
            ui.strong(crate::localize::tr_message(ui.ctx(),format!("{} · 构件范围 {} · 更新 {} · 锁定 {} · 冲突 {} · 无效材料 {}",crate::localize::tr(ui.ctx(),p.request.scope.label()),p.scope_count,p.changes.len(),p.locked,p.conflicts,p.missing)));
            ui.small(crate::localize::tr_message(ui.ctx(),format!("工程 R{} · 规则库 V{} · {}",p.revision,p.rule_set_revision,crate::localize::tr(ui.ctx(),if p.request.priority_conflicts{"优先级冲突已明确授权"}else{"冲突默认拒绝"}))));
            ui.small(crate::localize::tr(ui.ctx(),"仅改材料或成对标签；物理几何不变。草稿不计入正式QTO/BOQ。"));
            if let (Some((mass,total,carbon)),Some((om,ot,oc,od)))=(p.projected,p.known_before){
                ui.label(crate::localize::tr_message(ui.ctx(),format!("已分类计量质量 {} → {} kg",om,mass)));
                ui.label(crate::localize::tr_message(ui.ctx(),format!("已计含税金额 {} → {} {}",ot,total,self.cost.currency.code())));
                ui.label(crate::localize::tr_message(ui.ctx(),format!("已计隐含碳 {} → {} tCO₂e",oc,carbon)));
                if let Some(direct)=p.projected_direct{ui.label(crate::localize::tr_message(ui.ctx(),format!("已计直接费 {} → {} {}",od,direct,self.cost.currency.code())));}
            }
            if let Some((old,new))=p.counts{ui.label(crate::localize::tr_message(ui.ctx(),format!("QTO行 {} → {}；BOQ行 {} → {}；草稿 {} → {}",old[0],new[0],old[1],new[1],old[2],new[2])));}
            if !p.pricing_issues.is_empty(){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("候选仍有 {} 项未计量/计价，不代表完整预算",p.pricing_issues.len())));}
            if !p.carbon_issues.is_empty(){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("候选碳量待核 {} 项；仅显示已知碳量",p.carbon_issues.len())));}
            if !current{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"候选已失效或其他工作待确认；取消或刷新同一范围。"));}
            if p.changes.is_empty(){ui.small(crate::localize::tr(ui.ctx(),"本候选无可确认变更。"));}
            for error in &p.errors{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),error));}
            ui.horizontal(|ui|{
                apply=crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"确认批配",p.errors.is_empty()&&!p.changes.is_empty()&&current,false).clicked();
                refresh=crate::icons::action_button(ui,crate::icons::SwIcon::RebuildTrafficLight,"刷新预览",same_target&&self.batch_guard(true).is_ok(),false).clicked();
                if crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消批配",true,false).clicked(){cancel=true;}
            });
            egui::ScrollArea::vertical().max_height(430.).show(ui,|ui|{
                for (zh,en) in &p.rows{ui.label(if crate::localize::english(ui.ctx()){en}else{zh});ui.separator();}
                let keys=p.before_quantity.iter().chain(p.after_quantity.iter()).map(|r|r.line_id.clone()).collect::<std::collections::BTreeSet<_>>();
                for key in keys.iter().take(24){
                    let a=p.before_quantity.iter().find(|r|&r.line_id==key);let b=p.after_quantity.iter().find(|r|&r.line_id==key);
                    let show=|r:Option<&eng_qto::QtoLineItem>|r.map(|r|format!("{} {}",r.billable_quantity,r.unit)).unwrap_or_else(||crate::localize::tr(ui.ctx(),"无正式清单行").into());
                    ui.small(format!("{} · {} → {}",key,show(a),show(b)));
                }
                if keys.len()>24{ui.small(crate::localize::tr(ui.ctx(),"其余行保存在完整审计证据中。"));}
            });
        });
        if apply{match self.commit_batch(&p){Ok(n)=>self.notify(format!("已原子更新 {n} 个构件；审计及下游已重算"),false),Err(e)=>{self.notify(e,true);self.manager.rules=Some(p);}}}
        else if refresh{self.manager.rules=Some(self.make_batch_plan(p.request.clone()));}
        else if open&&!cancel{self.manager.rules=Some(p);}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn fixture()->EngCraftDesktopApp{
        let mut a=EngCraftDesktopApp::blank();
        for (id,rho) in [("test-04b-a",dec!(1000)),("test-04b-b",dec!(2000))]{
            let mut p=a.doc.property_library.get("mat-steel-s355").unwrap().clone();
            p.id=id.into();p.name=format!("合成材料 {id}");p.physical.density_kg_m3=rho;p.cost.unit="kg".into();
            p.cost.currency=Currency::USD;p.cost.material_rate=dec!(2);p.cost.labor_rate=Decimal::ZERO;p.cost.plant_rate=Decimal::ZERO;p.cost.subcontract_rate=Decimal::ZERO;p.cost.wastage_pct=Decimal::ZERO;
            p.carbon.embodied_carbon_kgco2e_per_unit=dec!(0.5);p.custom.insert("engos.source.reference".into(),"合成验收算例（非产品数据）".into());
            a.doc.property_library.upsert(p);
        }
        let source=seed::build_seed_project().entities[1].clone();
        for i in 0..4{
            let mut e=source.clone();e.id=Uuid::from_u128(101+i as u128);e.name=format!("测试构件 {}",['A','B','C','D'][i]);
            e.origin=FixedPoint3D::from_mm(i as i128*1300,0,0);e.dims=ExactDimension3D::from_mm(1000,1000,1000);
            e.category=EntityCategory::SketchExtrusion;e.assembly_group=if i<3{"G1".into()}else{"G2".into()};
            e.property_id=Some("test-04b-a".into());e.param_bindings=Default::default();e.property_overrides.clear();e.openings.clear();e.cylinder=None;
            e.classification=if i==3{
                TagClassification::Classified{pbs:PbsTag::new(&a.doc.project_code,RibaStage::S4TechnicalDesign,&e.storey,"Ss_20_10_75_85","STR",99,&e.name).unwrap(),cbs:CbsTag::new("rics-nrm-intl","CBS-TEST-D","TEST","Synthetic","kg",None).unwrap()}
            }else{TagClassification::Draft};
            e.locked_by=(i==2).then(||"审图锁定".to_string());a.doc.entities.push(e);
        }
        a.selected_id=Some(a.doc.entities[0].id);a.selected_tpl_idx=Some(3);
        a.recompute_all();a.switch_module(ModuleId::Props);a.props_sync_selected_profile();
        a.props_state.active_tab=PropDimTab::BatchRules;a.props_state.batch_scope=Scope::Group;a
    }
    fn rule(id:&str,pid:&str)->BatchAssignmentRule{BatchAssignmentRule{id:id.into(),version:1,name:format!("合成规则 {id}"),match_category:Some("SketchExtrusion".into()),match_uniclass_prefix:None,match_cbs_prefix:None,assign_property_id:pid.into(),enabled:true}}
    fn click(a:&mut EngCraftDesktopApp,label:&str,modal:bool){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1500.,1000.))),events,..Default::default()},|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|{if !modal{a.props_dimension_editor(ui);}});if modal{a.rule_window(ctx);}
        });
        let _=run(a,vec![]);let out=run(a,vec![]);
        let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing control {label}"));
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    fn capture(a:&mut EngCraftDesktopApp,name:&str){
        let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE")else{return};
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);ctx.set_pixels_per_point(1.);
        let render=|a:&mut EngCraftDesktopApp|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1920.,1200.))),..Default::default()},|ctx|{
            a.top_bar(ctx);
            egui::SidePanel::left("property-batch-capture").exact_width(480.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|a.props_dimension_editor(ui));});
            egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx,|ui|{
                show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,&a.doc.entities,&a.hidden_ids,&a.transparent_ids,a.rollback_limit,a.selected_id,None,None,None,None,true);
            });
            a.rule_window(ctx);
        });
        for _ in 0..18{let _=render(a);}let out=render(a);
        let mesh=ctx.tessellate(out.shapes,out.pixels_per_point);let font=ctx.fonts(|f|f.image());
        let pixels:Vec<u8>=font.srgba_pixels(None).flat_map(|c|c.to_array()).collect();
        let meshes:Vec<_>=mesh.into_iter().map(|m|{
            let egui::epaint::Primitive::Mesh(v)=m.primitive else{panic!("capture requires vector mesh");};
            assert_eq!(v.texture_id,egui::TextureId::Managed(0));
            let vertices:Vec<_>=v.vertices.iter().map(|v|serde_json::json!([v.pos.x,v.pos.y,v.uv.x,v.uv.y,v.color.to_array()])).collect();
            serde_json::json!({"clip":[m.clip_rect.min.x,m.clip_rect.min.y,m.clip_rect.max.x,m.clip_rect.max.y],"vertices":vertices,"indices":v.indices})
        }).collect();let dir=std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.rgba")),pixels).unwrap();
        std::fs::write(dir.join(format!("{name}.json")),serde_json::to_vec(&serde_json::json!({"size":[1920,1200],"atlas_size":font.size,"meshes":meshes})).unwrap()).unwrap();
    }
    #[test]
    fn properties_i18n_actual_batch_dialog(){
        let mut a=fixture();let rev=a.doc.revision;let old=a.doc.entities.clone();
        a.ui_lang=UiLang::EnUs;click(&mut a,"Preview paired classification",false);
        let p=a.manager.rules.as_ref().unwrap();
        assert_eq!((p.scope_count,p.changes.len(),p.locked),(3,2,1));assert!(p.errors.is_empty());
        assert_eq!(a.doc.entities,old);assert_eq!(a.doc.revision,rev);
        assert!(p.rows.iter().any(|(_,en)|en.contains("Pending update")));
        assert!(p.rows.iter().any(|(_,en)|en.contains("Locked; skipped")));
        capture(&mut a,"UI02B_04_en_batch");
        click(&mut a,"Confirm assignment",true);
        assert_eq!(a.doc.revision,rev+1);assert_eq!(a.qto.total_mass_kg,dec!(3000));assert_eq!(a.doc.entities[2],old[2]);assert_eq!(a.doc.entities[3],old[3]);
    }
    #[test]
    fn scoped_classification_rule_priority_atomicity_and_roundtrip_actual_clicks(){
        let mut a=fixture();let c=a.doc.entities[2].clone();let d=a.doc.entities[3].clone();let rev=a.doc.revision;
        assert_eq!(a.qto.total_mass_kg,dec!(1000));assert_eq!(a.cost.direct_cost_total,dec!(2000));
        click(&mut a,"预览范围成对赋码",false);
        let p=a.manager.rules.as_ref().unwrap();
        assert_eq!((p.scope_count,p.changes.len(),p.locked),(3,2,1));assert!(p.errors.is_empty(),"{:?}",p.errors);
        assert_eq!(p.projected.unwrap().0,dec!(3000));assert_eq!(p.projected_direct,Some(dec!(6000)));assert_eq!(a.doc.revision,rev);
        capture(&mut a,"04B_classification_preview");
        click(&mut a,"取消批配",true);assert!(a.manager.rules.is_none());assert_eq!(a.doc.revision,rev);
        click(&mut a,"预览范围成对赋码",false);
        click(&mut a,"确认批配",true);assert_eq!(a.doc.revision,rev+1);
        assert_eq!(a.doc.entities[0].classification.pbs().unwrap().sequence,100);
        assert_eq!(a.doc.entities[1].classification.pbs().unwrap().sequence,101);
        assert_eq!(a.doc.entities[2],c);assert_eq!(a.doc.entities[3],d);
        assert_eq!(a.qto.total_mass_kg,dec!(3000));assert_eq!(a.cost.direct_cost_total,dec!(6000));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(1.5));
        assert_eq!(a.doc.material_audit.last().unwrap()["operation"],"classification_batch");
        a.update_rule_set(vec![rule("RB","test-04b-b"),rule("RA","test-04b-a")]).unwrap();
        assert_eq!(a.doc.property_library.rule_set_revision,1);
        click(&mut a,"预览规则批配",false);let p=a.manager.rules.as_ref().unwrap();
        assert_eq!(p.conflicts,3);assert_eq!(p.locked,1);assert!(!p.errors.is_empty());assert!(p.projected.is_none());
        capture(&mut a,"04B_rule_conflict_blocked");click(&mut a,"取消批配",true);
        click(&mut a,"明确采用最高列表优先级解决冲突",false);assert!(a.props_state.batch_priority_conflicts);
        click(&mut a,"预览规则批配",false);let p=a.manager.rules.as_ref().unwrap().clone();
        assert!(p.errors.is_empty());assert_eq!(p.changes.len(),2);assert_eq!(p.projected.unwrap().0,dec!(5000));assert_eq!(p.projected_direct,Some(dec!(10000)));
        a.doc.entities[1].locked_by=Some("新锁定".into());assert!(a.commit_batch(&p).is_err());a.doc.entities[1].locked_by=None;
        let mut rules=a.doc.property_library.rules.clone();rules.swap(0,1);a.update_rule_set(rules).unwrap();assert_eq!(a.doc.property_library.rule_set_revision,2);
        assert!(a.commit_batch(&p).is_err());
        let mut rules=a.doc.property_library.rules.clone();rules.swap(0,1);a.update_rule_set(rules).unwrap();
        assert_eq!(a.doc.property_library.rule_set_revision,3);assert_eq!(a.doc.property_library.rules[0].version,3);
        click(&mut a,"刷新预览",true);
        capture(&mut a,"04B_priority_preview");click(&mut a,"确认批配",true);
        assert_eq!(a.doc.entities[0].property_id.as_deref(),Some("test-04b-b"));assert_eq!(a.doc.entities[1].property_id.as_deref(),Some("test-04b-b"));assert_eq!(a.doc.entities[2],c);assert_eq!(a.doc.entities[3],d);
        assert_eq!(a.qto.total_mass_kg,dec!(5000));assert_eq!(a.cost.direct_cost_total,dec!(10000));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(2.5));
        let audit=a.doc.material_audit.last().unwrap();assert_eq!(audit["operation"],"rule_assignment");assert_eq!(audit["after"]["entries"][0]["rule"][0],"RB");assert_eq!(audit["after"]["entries"][0]["rule"][1],3);
        // Missing target blocks every eligible change, category scope expands beyond group.
        let missing=a.make_batch_plan(a.batch_request(BatchKind::Material("missing".into()),Scope::Category));
        assert_eq!(missing.scope_count,4);assert_eq!(missing.locked,1);assert_eq!(missing.missing,3);assert!(a.commit_batch(&missing).is_err());
        let scoped=a.make_batch_plan(a.batch_request(BatchKind::Material("test-04b-a".into()),Scope::Category));assert_eq!(scoped.scope_count,4);
        let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();a.replace_document(doc);
        assert_eq!(a.doc.property_library.rule_set_revision,3);assert_eq!(a.doc.property_library.rules[0].version,3);
        assert_eq!(a.doc.material_audit.last().unwrap()["operation"],"rule_assignment");assert_eq!(a.qto.total_mass_kg,dec!(5000));assert_eq!(a.cost.direct_cost_total,dec!(10000));
        a.selected_id=Some(a.doc.entities[0].id);a.props_state.active_tab=PropDimTab::Overview;
        capture(&mut a,"04B_committed");
    }
    #[test]
    fn direct_current_and_group_assignment_classification_replace_and_clear(){
        let mut a=fixture();
        a.preview_classify(Scope::Group,false);click(&mut a,"确认批配",true);
        let id=a.doc.entities[0].id;let seq=a.doc.entities[0].classification.pbs().unwrap().sequence;
        a.props_state.batch_material_id="test-04b-b".into();
        click(&mut a,"预览范围材料赋值",false);
        assert_eq!(a.manager.rules.as_ref().unwrap().changes.len(),2);
        click(&mut a,"确认批配",true);assert_eq!(a.cost.direct_cost_total,dec!(10000));
        click(&mut a,"当前构件",false);assert_eq!(a.props_state.batch_scope,Scope::Current);
        a.props_state.batch_material_id="test-04b-a".into();
        click(&mut a,"预览范围材料赋值",false);
        assert_eq!(a.manager.rules.as_ref().unwrap().changes.len(),1);
        click(&mut a,"确认批配",true);
        assert_eq!(a.cost.direct_cost_total,dec!(8000));assert_eq!(a.doc.entities[1].property_id.as_deref(),Some("test-04b-b"));
        // Reassign a new paired template at same identity and sequence.
        a.selected_tpl_idx=Some(0);a.preview_classify(Scope::Current,true);
        click(&mut a,"确认批配",true);
        assert_eq!(a.doc.entities[0].id,id);assert_eq!(a.doc.entities[0].classification.pbs().unwrap().sequence,seq);
        assert_eq!(a.doc.entities[0].classification.cbs().unwrap().unit,"m3");
        a.preview_clear_tags();click(&mut a,"确认批配",true);
        assert!(matches!(a.doc.entities[0].classification,TagClassification::Draft));assert_eq!(a.doc.entities[0].id,id);
        assert_eq!(a.qto.total_mass_kg,dec!(3000));assert_eq!(a.cost.direct_cost_total,dec!(6000));
        assert_eq!(a.doc.material_audit.last().unwrap()["operation"],"classification_clear");
    }

    #[test]
    fn reject_mixed_classification_and_missing_scope_preserve_every_entity(){
        let mut a=fixture();a.doc.entities[1].category=EntityCategory::BimColumn;
        let p=a.make_batch_plan(a.batch_request(BatchKind::Classify{index:3,stage:RibaStage::S4TechnicalDesign,replace:false},Scope::Group));
        let old=a.doc.entities.clone();assert!(p.errors.iter().any(|e|e.contains("多种构件类别")));assert!(a.commit_batch(&p).is_err());assert_eq!(a.doc.entities,old);
        a.selected_id=None;let p=a.make_batch_plan(a.batch_request(BatchKind::Material("test-04b-b".into()),Scope::Group));assert!(!p.errors.is_empty());assert!(a.commit_batch(&p).is_err());
        assert_eq!(a.doc.entities,old);
    }
    fn select_d(a:&mut EngCraftDesktopApp){a.selected_id=Some(a.doc.entities[3].id);a.props_sync_selected_profile();}
    #[test]
    fn r04_legacy_clear_and_classify_real_buttons_preserve_geometry_and_history(){
        use crate::compact_ui_tests::{full_click,capture};
        let mut a=fixture();select_d(&mut a);let d=a.doc.entities[3].clone();let rev=a.doc.revision;let old=a.doc.entities.clone();
        let geometry=eng_bundle::model_geometry_sha256(&d);assert_eq!(a.cost.direct_cost_total,dec!(2000));assert_eq!(a.qto.total_mass_kg,dec!(1000));
        a.preview_vo_baseline();a.confirm_test_vo_baseline();a.calculate_vo_preview();a.freeze_vo_estimate().unwrap();let vo=a.doc.vo_records.clone();
        a.switch_module(ModuleId::Props);select_d(&mut a);
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);a.ui_lang=UiLang::EnUs;
        click(&mut a,"Assign paired codes",false); // actual tree control in the same property panel
        full_click(&mut a,&ctx,"× Clear to draft");
        let p=a.manager.rules.as_ref().unwrap();
        assert_eq!(p.request.scope,Scope::Current);assert_eq!(p.request.anchor,Some(d.id));assert_eq!(p.changes.len(),1);assert_eq!(p.before_quantity[0].billable_quantity,dec!(1000));assert!(p.after_quantity.is_empty());assert_eq!(p.projected_direct,Some(Decimal::ZERO));assert_eq!(p.projected.unwrap(),(Decimal::ZERO,Decimal::ZERO,Decimal::ZERO));assert_eq!(a.doc.entities,old);assert_eq!(a.doc.revision,rev);assert!(a.doc.material_audit.is_empty());
        capture(&mut a,"R04_en_clear_preview");
        click(&mut a,"Cancel assignment",true);assert!(a.manager.rules.is_none());assert_eq!(a.doc.entities,old);assert_eq!(a.doc.revision,rev);
        full_click(&mut a,&ctx,"× Clear to draft");click(&mut a,"Confirm assignment",true);assert_eq!(a.doc.revision,rev+1);
        assert!(matches!(a.doc.entities[3].classification,TagClassification::Draft));assert_eq!(a.doc.entities[3].id,d.id);assert_eq!(eng_bundle::model_geometry_sha256(&a.doc.entities[3]),geometry);assert_eq!(a.doc.entities[..3],old[..3]);assert!(a.qto.lines.is_empty());assert_eq!(a.cost.direct_cost_total,Decimal::ZERO);assert_eq!(a.cost.total_embodied_carbon_tco2e,Decimal::ZERO);
        assert_eq!(a.doc.material_audit[0]["operation"],"classification_clear");assert_eq!(a.doc.material_audit[0]["before"]["entries"][0]["classification"],serde_json::to_value(&d.classification).unwrap());assert_eq!(a.doc.material_audit[0]["before"]["geometry_sha256"],a.doc.material_audit[0]["after"]["geometry_sha256"]);assert_eq!(a.doc.vo_records,vo);
        a.ui_lang=UiLang::ZhCn;capture(&mut a,"R04_zh_after_clear");
        // The existing legacy paired-code button also uses the exact scope plan.
        full_click(&mut a,&ctx,"◆ 成对赋码");assert!(a.manager.rules.is_some());assert_eq!(a.doc.entities[3].classification,TagClassification::Draft);
        click(&mut a,"确认批配",true);assert!(a.doc.entities[3].classification.is_classified());assert_eq!(a.doc.entities[3].id,d.id);assert_eq!(eng_bundle::model_geometry_sha256(&a.doc.entities[3]),geometry);
        assert_eq!(a.doc.material_audit.len(),2);assert_eq!(a.doc.material_audit[1]["operation"],"classification_batch");assert_eq!(a.doc.vo_records,vo);
    }
    #[test]
    fn r04_locked_legacy_clear_stale_selection_and_pending_are_nonmutating(){
        use crate::compact_ui_tests::{full_click,capture};
        let mut a=fixture();select_d(&mut a);let ctx=egui::Context::default();install_solidworks_theme(&ctx);a.ui_lang=UiLang::ZhCn;click(&mut a,"成对赋码",false);
        a.doc.entities[3].locked_by=Some("Reviewer".into());a.refresh_document();let old=a.doc.entities.clone();let rev=a.doc.revision;
        full_click(&mut a,&ctx,"× 清空为草稿");let p=a.manager.rules.as_ref().unwrap().clone();assert_eq!(p.locked,1);assert!(p.changes.is_empty());capture(&mut a,"R04_zh_locked_clear");
        assert_eq!(a.commit_batch(&p).unwrap(),0);assert_eq!(a.doc.entities,old);assert!(a.doc.material_audit.is_empty());click(&mut a,"取消批配",true);a.doc.entities[3].locked_by=None;
        full_click(&mut a,&ctx,"× 清空为草稿");let p=a.manager.rules.as_ref().unwrap().clone();
        a.assign_material(a.doc.entities[3].id,"test-04b-b".into());assert_eq!(a.manager.rules.as_ref(),Some(&p));
        a.doc.entities[3].locked_by=Some("New lock".into());assert!(!a.batch_current(&p));assert!(a.commit_batch(&p).is_err());capture(&mut a,"R04_zh_stale_lock");
        a.doc.entities[3].locked_by=None;a.selected_id=Some(a.doc.entities[0].id);assert!(!a.batch_current(&p));assert!(a.commit_batch(&p).is_err());assert!(a.doc.material_audit.is_empty());assert_eq!(a.doc.revision,rev);
        click(&mut a,"取消批配",true);assert!(a.manager.rules.is_none());select_d(&mut a);
        a.props_state.density="1100".into();assert!(a.material_has_pending());full_click(&mut a,&ctx,"× 清空为草稿");assert!(a.manager.rules.is_none());assert_eq!(a.props_state.density,"1100");a.props_cancel_material_edits();
    }
    #[test]
    fn r04_legacy_material_dropdown_and_library_real_routes_freeze_quantity_price_carbon(){
        use crate::compact_ui_tests::{full_click,capture};
        let mut a=fixture();a.doc.property_library.profiles.retain(|id,_|id.starts_with("test-04b-"));a.refresh_document();select_d(&mut a);let d=a.doc.entities[3].clone();let old=a.doc.entities.clone();let rev=a.doc.revision;let geometry=eng_bundle::model_geometry_sha256(&d);
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);a.ui_lang=UiLang::EnUs;click(&mut a,"Assign material",false);
        full_click(&mut a,&ctx,"合成材料 test-04b-a");full_click(&mut a,&ctx,"合成材料 test-04b-b");
        let p=a.manager.rules.as_ref().unwrap();assert_eq!(p.request.kind,BatchKind::Material("test-04b-b".into()));assert_eq!(p.request.anchor,Some(d.id));assert_eq!(p.before_quantity[0].billable_quantity,dec!(1000));assert_eq!(p.after_quantity[0].billable_quantity,dec!(2000));assert_eq!(p.projected.unwrap().0,dec!(2000));assert_eq!(p.projected_direct,Some(dec!(4000)));assert_eq!(p.projected.unwrap().2,dec!(1));assert_eq!(a.doc.entities,old);assert_eq!(a.doc.revision,rev);
        capture(&mut a,"R04_en_material_preview");click(&mut a,"Cancel assignment",true);assert_eq!(a.doc.entities,old);assert!(a.doc.material_audit.is_empty());
        full_click(&mut a,&ctx,"合成材料 test-04b-a");full_click(&mut a,&ctx,"合成材料 test-04b-b");click(&mut a,"Confirm assignment",true);
        assert_eq!(a.doc.entities[3].property_id.as_deref(),Some("test-04b-b"));assert_eq!(a.doc.entities[3].classification,d.classification);assert_eq!(eng_bundle::model_geometry_sha256(&a.doc.entities[3]),geometry);assert_eq!(a.doc.entities[..3],old[..3]);assert_eq!(a.qto.total_mass_kg,dec!(2000));assert_eq!(a.cost.direct_cost_total,dec!(4000));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(1));
        let hist=a.doc.material_audit[0].clone();assert_eq!(hist["operation"],"scoped_material_assignment");assert_eq!(Decimal::from_str_exact(hist["after"]["profiles"]["test-04b-b"]["physical"]["density_kg_m3"].as_str().unwrap()).unwrap(),dec!(2000));assert_eq!(Decimal::from_str_exact(hist["after"]["quantity_rows"][0]["billable_quantity"].as_str().unwrap()).unwrap(),dec!(2000));assert!(!hist["after"]["priced_rows"].as_array().unwrap().is_empty());assert!(!hist["after"]["carbon_rows"].as_array().unwrap().is_empty());
        a.ui_lang=UiLang::ZhCn;capture(&mut a,"R04_zh_material_committed");
        // Real library panel Assign button targets the selected entity, not the library profile globally.
        a.catalog.query="test-04b-a".into();let c=egui::Context::default();install_solidworks_theme(&c);crate::localize::set_context(&c,a.ui_lang);
        let render=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|c.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,1500.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.props_library_panel(ui));});
        for _ in 0..4{let _=render(&mut a,vec![]);}let o=render(&mut a,vec![]);
        let pos=o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()=="赋予"=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&c,"赋予")).expect("actual library assignment button");
        let _=render(&mut a,vec![egui::Event::PointerMoved(pos)]);for pressed in [true,false]{let _=render(&mut a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
        assert_eq!(a.manager.rules.as_ref().unwrap().request.kind,BatchKind::Material("test-04b-a".into()));assert_eq!(a.doc.entities[3].property_id.as_deref(),Some("test-04b-b"));click(&mut a,"取消批配",true);
        // Later shared-profile editing must not rewrite earlier audit-rate/quantity snapshots.
        a.sidebar.pages[3]=0;a.props_state.active_tab=PropDimTab::Physical;a.props_state.density="2500".into();
        click(&mut a,"预览材料修改",false);click(&mut a,"✓ 应用六维属性修改",false);
        assert_eq!(a.cost.direct_cost_total,dec!(5000));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(1.25));assert_eq!(a.doc.material_audit[0],hist);
        let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);
        assert_eq!(b.doc.material_audit,a.doc.material_audit);assert_eq!(b.qto.total_mass_kg,dec!(2500));assert_eq!(b.cost.direct_cost_total,dec!(5000));assert_eq!(b.doc.entities[3].id,d.id);assert_eq!(eng_bundle::model_geometry_sha256(&b.doc.entities[3]),geometry);
    }
    #[test]
    fn r04_dirty_material_draft_preserved_across_selection_and_reference_rejected(){
        let mut a=fixture();select_d(&mut a);a.doc.entities[3].property_id=Some("test-04b-b".into());a.refresh_document();a.props_sync_selected_profile();
        a.props_state.density="2300".into();assert!(a.material_has_pending());a.selected_id=Some(a.doc.entities[0].id);a.props_sync_selected_profile();assert_eq!(a.props_state.loaded_profile_id.as_deref(),Some("test-04b-b"));assert_eq!(a.props_state.density,"2300");assert!(a.material_preview().is_err());
        a.assign_material(a.doc.entities[0].id,"test-04b-b".into());assert!(a.manager.rules.is_none());click(&mut a,"丢弃材料修改",false);assert!(!a.material_has_pending());assert_eq!(a.props_state.loaded_profile_id.as_deref(),Some("test-04b-a"));
        let id=a.doc.entities[0].id;a.doc.entities[0].assembly_group="OBJ".into();a.refresh_document();a.assign_material(id,"test-04b-b".into());let p=a.manager.rules.as_ref().unwrap().clone();assert!(p.changes.is_empty());assert!(p.rows[0].0.contains("参照"));assert_eq!(a.commit_batch(&p).unwrap(),0);assert!(a.doc.material_audit.is_empty());
    }

    #[test]
    fn r04_material_unit_mismatch_keeps_geometry_and_known_cost_carbon_separate(){
        let mut a=fixture();select_d(&mut a);let id=a.doc.entities[3].id;let geo=eng_bundle::model_geometry_sha256(&a.doc.entities[3]);
        a.doc.property_library.profiles.get_mut("test-04b-b").unwrap().cost.unit="m3".into();a.refresh_document();
        a.assign_material(id,"test-04b-b".into());let p=a.manager.rules.as_ref().unwrap();
        assert_eq!(p.changes.len(),1);assert!(!p.pricing_issues.is_empty());assert!(!p.carbon_issues.is_empty());assert!(p.after_boq.is_empty());assert!(p.after_carbon.is_empty());
        assert_eq!(p.projected.unwrap().0,dec!(2000));assert_eq!(p.after_quantity[0].mass_kg,dec!(2000));assert_eq!(p.projected_direct,Some(Decimal::ZERO));assert_eq!(p.projected.unwrap().2,Decimal::ZERO);
        crate::compact_ui_tests::capture(&mut a,"R04_zh_unit_mismatch");click(&mut a,"确认批配",true);
        assert_eq!(eng_bundle::model_geometry_sha256(&a.doc.entities[3]),geo);assert!(!a.cost.pricing_issues.is_empty());assert!(!a.cost.carbon_issues.is_empty());assert_eq!(a.qto.total_mass_kg,dec!(2000));assert!(a.cost.boq_lines.is_empty());
        let h=a.doc.material_audit.last().unwrap();assert!(!h["after"]["pricing_issues"].as_array().unwrap().is_empty());assert!(!h["after"]["carbon_issues"].as_array().unwrap().is_empty());
    }

}
