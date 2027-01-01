//! Explicit project threshold rules and immutable evidence snapshots.
//! An internal bounded audit never constitutes external professional approval.
use super::*;
use eng_constraints::CustomRuleSpec;
use std::collections::{BTreeMap,BTreeSet};

#[derive(Debug,Clone,serde::Serialize)]
struct RuleDraft{rules:Vec<CustomRuleSpec>,values:BTreeMap<String,String>,reason:String}
#[derive(Debug,Clone)]
struct RulePreview{source:String,candidate:Vec<CustomRuleSpec>,checks:Vec<eng_constraints::ConstraintCheckResult>}
#[derive(Debug,Clone)]
struct AuditPreview{source:String,payload:serde_json::Value}
#[derive(Default)]
pub(crate) struct AuditUi{pub(super) issues:super::issue_register::IssueUi,draft:Option<RuleDraft>,selected_rule:Option<String>,rule_preview:Option<RulePreview>,snapshot:Option<AuditPreview>,selected_snapshot:Option<String>,error:Option<String>}
fn sha<T:serde::Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).unwrap()).unwrap())}
fn finding(code:&str,module:usize,status:&str,label:&str,details:serde_json::Value)->serde_json::Value{serde_json::json!({"code":code,"module":module,"status":status,"label":label,"details":details})}
fn count(payload:&serde_json::Value,status:&str)->usize{payload["findings"].as_array().map(|rows|rows.iter().filter(|r|r["status"]==status).count()).unwrap_or(0)}
fn localized(ctx:&egui::Context,s:&str)->String{let a=crate::localize::tr_message(ctx,s);if a!=s{a}else{crate::localize::tr_engine(ctx,s)}}

impl EngCraftDesktopApp{
 pub(crate) fn audit_rule_pending(&self)->bool{self.audit_state.draft.is_some()}
 fn rule_source(&self)->String{sha(&(&self.doc.project_id,self.doc.revision,&self.doc.entities,&self.doc.property_library,&self.doc.costing_config,&self.doc.audit_rules,&self.fx,&self.audit_state.draft))}
 fn rule_current(&self)->bool{self.audit_state.rule_preview.as_ref().is_some_and(|p|p.source==self.rule_source())}
 fn begin_rules(&mut self){
  if self.audit_rule_pending(){return}
  let rules=self.doc.audit_rules.clone();let values=rules.iter().map(|r|(r.id.clone(),r.max_limit.to_string())).collect();
  self.audit_state.selected_rule=rules.first().map(|r|r.id.clone());self.audit_state.draft=Some(RuleDraft{rules,values,reason:String::new()});self.audit_state.rule_preview=None;self.audit_state.error=None;
 }
 fn checked_rules(&self)->Result<Vec<CustomRuleSpec>,String>{
  let d=self.audit_state.draft.as_ref().ok_or("没有项目规则草稿")?;
  if d.reason.trim().is_empty()||d.reason.chars().count()>500{return Err("请填写1–500字项目规则变更原因".into());}
  if d.rules.len()>256{return Err("最多256条项目规则".into());}
  let mut out=Vec::new();let mut ids=BTreeSet::new();
  for raw in &d.rules{
   let mut r=raw.clone();r.max_limit=Decimal::from_str_exact(d.values.get(&r.id).ok_or("项目限值缺失")?.trim()).map_err(|_|format!("规则 {} 的限值必须是精确十进制",r.id))?;
   if !ids.insert(r.id.clone()){return Err("项目规则ID重复".into());}
   if let Some(old)=self.doc.audit_rules.iter().find(|old|old.id==r.id){
    r.version=old.version;if *old!=r{r.version=old.version.checked_add(1).ok_or("项目规则版本已达上限")?;}
   }else{r.version=1;}
   r.validate()?;out.push(r);
  }
  if out==self.doc.audit_rules{return Err("项目规则没有变化".into());}Ok(out)
 }
 fn preview_audit_rules(&mut self)->Result<(),String>{
  if self.fee_pending()||self.price_basis_pending()||self.qto_rule_pending()||self.sketch_has_draft()||self.unconfirmed_feature(){return Err("先确认或取消当前模型/计价候选".into());}
  let candidate=self.checked_rules()?;let q=eng_qto::run_qto_with_policy(&self.doc.entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());let cost=eng_costing::evaluate_costing(&q,&self.doc.property_library,&self.doc.costing_config,&self.fx);let r=evaluate_constraints(&self.doc.entities,&cost,&candidate);
  self.audit_state.rule_preview=Some(RulePreview{source:self.rule_source(),candidate,checks:r.checks.into_iter().filter(|c|c.kind.starts_with("CUSTOM")).collect()});Ok(())
 }
 fn commit_rules(&mut self)->Result<(),String>{
  if self.fee_pending()||self.price_basis_pending()||self.qto_rule_pending()||self.sketch_has_draft()||self.pending_sketch_edit()||self.unconfirmed_feature(){return Err("先确认或取消当前模型/计价候选".into());}
  if !self.rule_current(){return Err("项目规则候选已过期；重新预览".into());}
  if self.doc.audit_rule_events.len()>=4096||self.doc.revision==u32::MAX{return Err("审计规则版本达到容量上限，旧记录保留".into());}
  let p=self.audit_state.rule_preview.clone().unwrap();let reason=self.audit_state.draft.as_ref().unwrap().reason.trim().to_owned();let old=self.doc.audit_rules.clone();let rev=self.doc.revision;
  self.doc.audit_rules=p.candidate.clone();self.recompute_all();if self.doc.workflow.steps[9]==eng_bundle::StepStatus::Done{self.doc.workflow.steps[9]=eng_bundle::StepStatus::Pending;self.doc.workflow.needs_review[9]=true;}
  self.doc.audit_rule_events.push(serde_json::json!({"id":Uuid::new_v4(),"revision_before":rev,"revision_after":self.doc.revision,"input_sha256":p.source,"reason":reason,"before":old,"after":p.candidate,"preview_project_checks":p.checks}));
  self.audit_state.draft=None;self.audit_state.rule_preview=None;self.audit_state.snapshot=None;self.notify("项目规则已确认并记录审计",false);Ok(())
 }
 pub(crate) fn audit_source_digest(&self)->String{
  let mut snapshot=self.export_snapshot();snapshot.audit_snapshots.clear();snapshot.audit_issue_events.clear();let mut v=serde_json::to_value(snapshot).unwrap();
  if let Some(m)=v.as_object_mut(){m.remove("audit_snapshots");m.remove("updated_at");m.remove("workflow");if let Some(book)=self.canonical_drawing_book(){m.insert("drawing".into(),book);}if let Some(book)=self.canonical_analysis_book(){m.insert("simulation_casebook".into(),book);}}
  sha(&v)
 }
 pub(crate) fn audit_snapshot_pending(&self)->bool{self.audit_state.snapshot.is_some()}
 pub(crate) fn audit_pending_edits(&self)->bool{
  self.collaboration_pending().iter().any(|r|!matches!(*r,"审计证据候选"|"整改记录候选"))
 }
 pub(crate) fn audit_payload(&self)->serde_json::Value{
  let source=self.audit_source_digest();
  let q=eng_qto::run_qto_with_policy(&self.doc.entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());let cost=eng_costing::evaluate_costing(&q,&self.doc.property_library,&self.doc.costing_config,&self.fx);let check=evaluate_constraints(&self.doc.entities,&cost,&self.doc.audit_rules);
  let mut fs=Vec::new();
  let pending=self.audit_pending_edits();
  if pending{fs.push(finding("pending",0,"BLOCKED","存在未确认工作草稿",serde_json::json!({"committed_only":true})));}
  let stale=self.doc.model_features.iter().filter(|f|f.applied&&f.review_reason.is_some()).map(|f|serde_json::json!({"id":f.id,"version":f.version,"reason":f.review_reason})).collect::<Vec<_>>();
  fs.push(finding("model",1,if self.doc.entities.is_empty()||!stale.is_empty(){"BLOCKED"}else{"PASS"},"提交模型及来源复核",serde_json::json!({"entities":self.doc.entities.len(),"stale_features":stale,"scope":"Current committed model, not verification of all engineering design"})));
  let (has_view,sheet_issues)=self.audit_sheet_basis();let mut sheet_evidence=serde_json::json!({"has_model_view":has_view,"issues":sheet_issues});if let Some(book)=self.drawing_book_evidence(){sheet_evidence["drawing_book"]=book;}
  fs.push(finding("drawing",2,if !has_view||!sheet_issues.is_empty(){"REVIEW"}else{"PASS"},"工程图关联与可见视图",sheet_evidence));
  fs.push(finding("material",3,if !q.material_issues.is_empty()||!q.unclassified_draft_ids.is_empty(){"BLOCKED"}else if q.lines.is_empty(){"NOT_CHECKED"}else{"PASS"},"材料及PBS/CBS分类",serde_json::json!({"material_issues":q.material_issues,"draft_ids":q.unclassified_draft_ids})));
  let (analysis_status,analysis_evidence)=self.analysis_evidence();
  fs.push(finding("analysis",4,analysis_status,if self.doc.fem_records.is_empty()&&!self.fem_pending(){"当前工作算例解析筛查（算例册逐项）"}else{"当前解析/实际FEM算例筛查（非认证）"},analysis_evidence));
  let spatial=check.checks.iter().find(|c|c.id=="chk-spatial-clash");
  let instance_issues=self.instance_review_issues();
  fs.push(finding("spatial",5,if !instance_issues.is_empty(){"REVIEW"}else if self.doc.entities.len()<2{"NOT_CHECKED"}else if spatial.is_none_or(|c|!c.passed){"REVIEW"}else{"PASS"},"旧构件时段干涉与实例候选",serde_json::json!({"legacy_component_check":spatial,"instance_issues":instance_issues,"scope":"Legacy time overlap and supported geometry/candidates; separate from imported motion scan"})));
  if let Some(clearance)=self.clearance_audit_evidence(){let status=clearance["status"].as_str().unwrap_or("REVIEW").to_owned();fs.push(finding("instance_clearance",5,&status,"独立实例最小净空复核",clearance));}
  let external=self.external_audit_evidence();
  let dynamic=&external["dynamic_sample_scan"];
  let motion_status=if external["state"]=="stale_or_invalid_import"{"REVIEW"}else if external["state"]!="imported_scenario"{"NOT_CHECKED"}else if dynamic.is_null()||self.external_completion_check().is_err(){"REVIEW"}else{"PASS"};
  fs.push(finding("imported_motion",6,motion_status,"导入施工场景动态采样与连续分段",external));
  let sum:Decimal=cost.boq_lines.iter().map(|l|l.line_total).sum();
  let mismatches=cost.boq_lines.iter().filter(|l|!q.lines.iter().any(|r|r.line_id==l.line_id&&r.entity_id==l.entity_id&&r.unit==l.unit&&r.billable_quantity==l.billable_quantity)||l.billable_quantity.checked_mul(l.composite_unit_rate).map(|v|v.round_dp_with_strategy(2,rust_decimal::RoundingStrategy::MidpointAwayFromZero))!=Some(l.line_total)).map(|l|l.line_id.clone()).collect::<Vec<_>>();
  let mut qto_evidence=serde_json::json!({"row_count":q.lines.len(),"known_mass_kg":q.total_mass_kg,"geometry_issues":q.geometry_issues,"manual_review_history":self.doc.qto_audit.len(),"external_composite_items":q.lines.iter().filter(|l|l.composite_trace.is_some()).map(|l|serde_json::json!({"line_id":l.line_id,"quantity":l.raw_quantity,"billable":l.billable_quantity,"unit":l.unit,"trace":l.composite_trace})).collect::<Vec<_>>(),"pricing_basis_issues":q.pricing_basis_issues,"carbon_basis_issues":q.carbon_basis_issues});
  if let Some(precision)=&q.precision{qto_evidence["quantity_precision"]=serde_json::to_value(precision).expect("serializable precision evidence");}
  fs.push(finding("qto",7,if q.lines.is_empty()||!q.geometry_issues.is_empty()||!q.material_issues.is_empty()||!q.unclassified_draft_ids.is_empty(){"BLOCKED"}else{"PASS"},"工程量及来源依据",qto_evidence));
  if self.nrm2_active(){let r=self.nrm2_schedule();let status=if r.measurement.pending.is_empty()&&!r.measurement.groups.is_empty(){"PASS"}else{"REVIEW"};let extra_status=if r.extra.pending.is_empty(){"PASS"}else{"REVIEW"};fs.push(finding("nrm2_ws11_extra",7,extra_status,"NRM2钢筋模板工作项复核",serde_json::to_value(&r.extra).unwrap()));fs.push(finding("nrm2_ws11_pricing",8,if r.unpriced==0&&status=="PASS"&&extra_status=="PASS"{"PASS"}else{"REVIEW"},"NRM2局部清单独立报价",serde_json::to_value(&r).unwrap()));fs.push(finding("nrm2_ws11",7,status,"NRM2局部清单工作项目复核",serde_json::to_value(r).unwrap()));}
  if self.doc.entities.iter().any(eng_qto::nrm2_steel::active){let r=self.steel_report();fs.push(finding("nrm2_ws15_fabrication",7,if r.pending.is_empty()&&!r.groups.is_empty(){"PASS"}else{"REVIEW"},"NRM2 WS15 局部钢结构加工复核，非正式项目报价",serde_json::json!({"scope":eng_qto::nrm2_steel::SCOPE,"report":r})));}
  if self.doc.entities.iter().any(eng_qto::nrm2_steel::active){let r=self.steel_price_report();fs.push(finding("nrm2_ws15_pricing",8,if r.complete_scope{"PASS"}else{"REVIEW"},"NRM2 WS15 局部加工直接工作项报价复核，非正式项目报价",serde_json::to_value(&r).unwrap()));}
  fs.push(finding("pricing",8,if !cost.pricing_issues.is_empty()||!mismatches.is_empty()||sum!=cost.direct_cost_total||cost.boq_lines.is_empty()||!q.unclassified_draft_ids.is_empty(){"BLOCKED"}else{"PASS"},if self.nrm2_active(){"旧逐构件估算核对，非NRM2报价"}else{"BOQ计价与直接费核对"},serde_json::json!({"priced_sum":sum,"direct_total":cost.direct_cost_total,"difference":sum-cost.direct_cost_total,"row_mismatches":mismatches,"pricing_issues":cost.pricing_issues,"currency":cost.currency.code(),"fee_audit_count":self.doc.cost_audit.len()})));
  let carbon_sum:Decimal=cost.carbon_lines.iter().map(|l|l.carbon_kgco2e).sum();
  fs.push(finding("carbon",8,if !cost.carbon_authority_complete()||!q.unclassified_draft_ids.is_empty(){"REVIEW"}else{"PASS"},"独立碳估算依据",serde_json::json!({"known_estimate_kg":carbon_sum,"issues":cost.carbon_issues,"authority_issues":cost.carbon_authority_issues(),"source_rows":cost.carbon_lines,"scope":"Verified generic installed material A1-A3 source only where pinned and applicability confirmed; other rows estimate only; not a product EPD or building LCA"})));
  let rules=check.checks.iter().filter(|c|c.kind.starts_with("CUSTOM")).collect::<Vec<_>>();
  let mut rule_evidence=serde_json::json!({"checks":rules,"rules":self.doc.audit_rules,"scope":"Project-defined thresholds, not statutory/RIBA compliance"});
  if self.doc.audit_rules.iter().any(|r|r.enabled&&r.metric=="total_carbon_tco2e"){
    rule_evidence["carbon_threshold_basis"]=serde_json::json!({"algorithm":"CARBON_SOURCE_PRODUCT_SUM_V1","threshold_tco2e":cost.carbon_threshold_tco2e(),"report_display_tco2e":cost.total_embodied_carbon_tco2e,"source_lines_sha256":sha(&cost.carbon_lines),"source_rows":cost.carbon_lines.iter().map(|l|serde_json::json!({"line_id":l.line_id,"entity_id":l.entity_id,"quantity":l.original_quantity_with_allowance,"unit":l.unit,"factor_kg_per_unit":l.factor_kgco2e_per_unit,"product_kg":l.original_quantity_with_allowance.checked_mul(l.factor_kgco2e_per_unit)})).collect::<Vec<_>>(),"scope":"Current carbon estimate inputs; sum products before display rounding; prior quantity policy preserved; not verified EPD"});
  }
  let unverified_carbon_cap=self.doc.audit_rules.iter().any(|r|r.enabled&&r.metric=="total_carbon_tco2e")&&!cost.carbon_authority_complete();
  if unverified_carbon_cap{rule_evidence["carbon_authority_pending"]=serde_json::json!(true);}
  fs.push(finding("project_rules",9,if rules.is_empty(){"NOT_CHECKED"}else if rules.iter().any(|r|!r.passed)||unverified_carbon_cap{"REVIEW"}else{"PASS"},"项目自定义阈值",rule_evidence));
  if self.nrm2_active()||self.nrm_vo_started(){fs.push(finding("nrm2_vo",10,if self.nrm_vo_record_current().is_ok(){"PASS"}else if self.nrm_vo_started(){"REVIEW"}else{"NOT_CHECKED"},"NRM2局部清单变更估价",self.nrm_vo_audit()));}
  if self.steel_change_started(){let r=self.steel_change_audit();fs.push(finding("nrm2_ws15_change_review",10,if r["ready"]==true{"PASS"}else{"REVIEW"},"WS15变更内部审核台账，非合同审批",r));}
  if self.steel_vo_started(){fs.push(finding("nrm2_ws15_vo_scope",10,if self.steel_vo_current(){"PASS"}else{"REVIEW"},"WS15局部加工变更估价，非合同审批",self.steel_vo_audit()));}
  if self.steel_delivery_started(){fs.push(finding("nrm2_ws15_delivery_scope",9,if self.steel_delivery_current(){"PASS"}else{"REVIEW"},"WS15局部加工商业审阅，非正式项目交付",self.steel_delivery_audit()));}
  if self.nrm_delivery_started(){fs.push(finding("nrm2_delivery_scope",9,if self.nrm_delivery_record_current(){"PASS"}else{"REVIEW"},"NRM2局部商业审阅交付",self.nrm_delivery_audit()));}
  fs.push(finding("vo",10,if self.baseline.formal_for(&self.doc.project_id)&&self.vo_report_current()&&self.vo_report.as_ref().is_some_and(|r|r.reconciliation.pricing_complete&&r.reconciliation.carbon_complete&&r.revised_revision==self.doc.revision&&r.baseline_revision==self.baseline.revision&&r.pricing_issues.is_empty()&&r.carbon_issues.is_empty()){"PASS"}else{"NOT_CHECKED"},"当前修订变更核算",serde_json::json!({"baseline_revision":self.baseline.revision,"current_result":self.vo_report.as_ref().map(|r|r.revised_revision)})));
  serde_json::json!({"project_id":self.doc.project_id,"project_code":self.doc.project_code,"revision":self.doc.revision,"source_sha256":source,"findings":fs,"constraint_checks":check.checks,"scope":"Internal bounded evidence review; not a legal or professional compliance certificate"})
 }
 fn snapshot_current(&self)->bool{
  self.audit_state.snapshot.as_ref().is_some_and(|p|p.source==self.audit_source_digest()&&sha(&p.payload)==sha(&self.audit_payload()))
 }
 fn preview_snapshot(&mut self){
  let payload=self.audit_payload();self.audit_state.snapshot=Some(AuditPreview{source:self.audit_source_digest(),payload});self.audit_state.error=None;
 }
 fn freeze_snapshot(&mut self)->Result<(),String>{
  if self.audit_pending_edits()||self.audit_issue_pending(){return Err("先确认或取消草稿，再冻结已提交工程证据".into());}
  if !self.snapshot_current(){return Err("审计候选的来源或运行证据已变；重新预览".into());}
  if self.doc.audit_snapshots.len()>=128{return Err("审计快照已达128份上限，未覆盖旧记录".into());}
  let p=self.audit_state.snapshot.clone().unwrap();
  let body=serde_json::json!({"id":Uuid::new_v4(),"recorded_at":Utc::now().to_rfc3339(),"payload":p.payload});
  if serde_json::to_vec(&body).map_err(|e|e.to_string())?.len()>4*1024*1024{return Err("审计快照超过4MiB；缩小审查范围".into());}
  let id=body["id"].as_str().unwrap_or("").to_owned();
  self.doc.audit_snapshots.push(serde_json::json!({"sha256":sha(&body),"body":body}));self.doc.updated_at=Utc::now();self.audit_state.selected_snapshot=Some(id);self.audit_state.snapshot=None;self.notify("审计证据已冻结；不代表专业签章",false);Ok(())
 }
 pub(crate) fn audit_completion_check(&self)->Result<(),String>{
  if self.audit_issue_pending(){return Err("先确认或取消整改记录候选".into());}
  self.audit_issue_completion()?;
  let last=self.doc.audit_snapshots.last().ok_or("先冻结当前工程审计证据")?;
  if last["sha256"].as_str()!=Some(sha(&last["body"]).as_str()){return Err("审计证据档案摘要异常".into());}
  let payload=&last["body"]["payload"];
  if sha(payload)!=sha(&self.audit_payload()){return Err("历史审计证据不是当前项目状态；重新检查".into());}
  if count(payload,"BLOCKED")>0||count(payload,"REVIEW")>0{return Err("审计证据仍有阻断/待复核项".into());}
  Ok(())
 }
}

fn label(ui:&egui::Ui,s:&str)->String{crate::localize::tr(ui.ctx(),s).to_string()}
fn metric_label(m:&str)->&str{match m{"grand_total_incl_tax"=>"含税预算上限","total_carbon_tco2e"=>"隐含碳估算上限","max_duration_days"=>"旧构件时段天数上限","clash_count"=>"旧时段干涉/候选数上限",_=>"未知指标"}}
fn status_label(s:&str)->&str{match s{"PASS"=>"通过","REVIEW"=>"复核","BLOCKED"=>"阻断",_=>"未检查"}}
impl EngCraftDesktopApp{
 pub(crate) fn audit_rule_panel(&mut self,ui:&mut egui::Ui){
  let active=self.doc.audit_rules.iter().filter(|r|r.enabled).count();
  ui.label(format!("{}: {active}/{}",label(ui,"已确认启用"),self.doc.audit_rules.len()));
  if active==0{ui.small(label(ui,"未设置项目阈值"));}
  if !self.audit_rule_pending(){if crate::icons::action_button(ui,SwIcon::NoteAnnotation,"编辑项目规则",true,false).clicked(){self.begin_rules();}for r in &self.doc.audit_rules{ui.label(format!("{} · v{} · {} {}",r.title,r.version,r.max_limit,r.unit));}return;}
  if crate::icons::action_button(ui,SwIcon::NewDoc,"新增项目规则",true,false).clicked(){
   let id=Uuid::new_v4().to_string();let d=self.audit_state.draft.as_mut().unwrap();d.rules.push(CustomRuleSpec{id:id.clone(),title:"Project budget cap".into(),metric:"grand_total_incl_tax".into(),max_limit:Decimal::ZERO,version:1,unit:self.cost.currency.code().into(),evidence:String::new(),enabled:false});d.values.insert(id.clone(),"0".into());self.audit_state.selected_rule=Some(id);self.audit_state.rule_preview=None;
  }
  let d=self.audit_state.draft.as_mut().unwrap();
  for r in &d.rules{if ui.selectable_label(self.audit_state.selected_rule.as_ref()==Some(&r.id),format!("{} · v{}",r.title,r.version)).clicked(){self.audit_state.selected_rule=Some(r.id.clone());}}
  if let Some(id)=self.audit_state.selected_rule.clone(){if let Some(r)=d.rules.iter_mut().find(|r|r.id==id){
   ui.checkbox(&mut r.enabled,label(ui,"启用规则"));
   ui.label(label(ui,"规则名称"));ui.text_edit_singleline(&mut r.title);
   egui::ComboBox::from_id_salt("audit-metric").selected_text(label(ui,metric_label(&r.metric))).show_ui(ui,|ui|{
    for metric in ["grand_total_incl_tax","total_carbon_tco2e","max_duration_days","clash_count"]{
     if ui.selectable_label(r.metric==metric,label(ui,metric_label(metric))).clicked(){r.metric=metric.into();r.unit=match metric{"grand_total_incl_tax"=>self.cost.currency.code(),"total_carbon_tco2e"=>"tCO2e","max_duration_days"=>"day",_=>"pair"}.into();}
    }
   });
   ui.horizontal(|ui|{ui.label(label(ui,"项目限值"));ui.add(egui::TextEdit::singleline(d.values.entry(id.clone()).or_default()).desired_width(80.0));if r.metric=="grand_total_incl_tax"{egui::ComboBox::from_id_salt("audit-unit").selected_text(&r.unit).show_ui(ui,|ui|{for u in ["USD","EUR","GBP","CNY","SAR","AED"]{ui.selectable_value(&mut r.unit,u.into(),u);}});}else{ui.label(&r.unit);}});
   if r.metric=="total_carbon_tco2e"{ui.small(label(ui,"碳阈值按当前估算源量×因子之和判断，不按显示舍入值；非认证。"));if !self.cost.carbon_authority_complete(){ui.colored_label(SW_ERR,label(ui,"碳来源待核：仅试算，不得作为权威审计通过。"));}}
   ui.label(label(ui,"阈值依据"));ui.text_edit_multiline(&mut r.evidence);
   if crate::icons::action_button(ui,SwIcon::Trash,"删除候选规则",true,false).clicked(){d.rules.retain(|r|r.id!=id);d.values.remove(&id);self.audit_state.selected_rule=None;self.audit_state.rule_preview=None;}
  }}
  ui.label(label(ui,"变更原因"));ui.text_edit_multiline(&mut d.reason);
  if crate::icons::action_button(ui,SwIcon::SearchGlass,"预览项目规则",true,false).clicked(){self.audit_state.rule_preview=None;self.audit_state.error=self.preview_audit_rules().err();}
  let current=self.rule_current();
  if crate::icons::action_button(ui,SwIcon::CheckOk,"确认项目规则",current,false).clicked(){self.audit_state.error=self.commit_rules().err();}
  if crate::icons::action_button(ui,SwIcon::ClearX,"取消规则编辑",true,false).clicked(){self.audit_state.draft=None;self.audit_state.rule_preview=None;self.audit_state.error=None;return;}
  if let Some(p)=&self.audit_state.rule_preview{
   if !current{ui.colored_label(Color32::DARK_RED,label(ui,"候选已过期"));}
   for c in &p.checks{ui.colored_label(if c.passed{SW_OK}else{Color32::DARK_RED},format!("{} · {}",label(ui,if c.passed{"通过"}else{"复核"}),c.title));ui.label(format!("{} / {}",localized(ui.ctx(),&c.actual_value),c.threshold)).on_hover_text(localized(ui.ctx(),&c.message));}
  }
  if let Some(e)=&self.audit_state.error{ui.colored_label(Color32::DARK_RED,localized(ui.ctx(),e));}
 }
 pub(crate) fn audit_snapshot_panel(&mut self,ui:&mut egui::Ui){
  ui.small(label(ui,"限定范围证据，非专业签章"));
  if crate::icons::action_button(ui,SwIcon::ProbeSensor,"生成审计预览",true,false).clicked(){self.preview_snapshot();}
  if self.audit_snapshot_pending()&&crate::icons::action_button(ui,SwIcon::ClearX,"取消审计预览",true,false).clicked(){self.audit_state.snapshot=None;self.audit_state.error=None;}
  let current=self.snapshot_current();
  if crate::icons::action_button(ui,SwIcon::Lock,"冻结审计证据",current&&!self.audit_pending_edits(),false).clicked(){self.audit_state.error=self.freeze_snapshot().err();}
  if let Some(p)=self.audit_state.snapshot.clone(){
   let v=p.payload;ui.label(format!("{} {} · {} {} · {} {}",label(ui,"通过"),count(&v,"PASS"),label(ui,"复核"),count(&v,"REVIEW"),label(ui,"阻断"),count(&v,"BLOCKED")));
   if let Some(fs)=v["findings"].as_array(){for f in fs{
    let status=f["status"].as_str().unwrap_or("");let module=f["module"].as_u64().unwrap_or(0) as usize;
    ui.push_id(f["code"].as_str().unwrap_or("unknown"),|ui|{ui.horizontal_wrapped(|ui|{ui.colored_label(if status=="PASS"{SW_OK}else if status=="NOT_CHECKED"{Color32::GRAY}else{Color32::DARK_RED},label(ui,status_label(status)));ui.label(label(ui,f["label"].as_str().unwrap_or("")));let target=label(ui,f["label"].as_str().unwrap_or(""));if crate::icons::action_button_target(ui,SwIcon::ZoomFit,"定位审计发现项",&target,"定位",module<12,false).clicked()&&module<12{self.switch_module(ModuleId::ALL[module]);}});
    ui.collapsing(label(ui,"证据明细"),|ui|{ui.label(serde_json::to_string_pretty(&f["details"]).unwrap_or_default());});});
   }}
  }
  ui.separator();ui.label(format!("{}: {}",label(ui,"冻结证据"),self.doc.audit_snapshots.len()));
  let rows=self.doc.audit_snapshots.iter().map(|r|(r["body"]["id"].as_str().unwrap_or("").to_owned(),r["body"]["payload"]["revision"].as_u64().unwrap_or(0),r["body"]["recorded_at"].as_str().unwrap_or("").to_owned())).collect::<Vec<_>>();
  for (id,rev,date) in rows.iter().rev(){
   if ui.selectable_label(Some(id)==self.audit_state.selected_snapshot.as_ref(),format!("r{rev} · {date}")).clicked(){self.audit_state.selected_snapshot=Some(id.clone());}
  }
  if let Some(r)=self.doc.audit_snapshots.iter().find(|r|r["body"]["id"].as_str()==self.audit_state.selected_snapshot.as_deref()){
    let valid=r["sha256"].as_str()==Some(sha(&r["body"]).as_str());
    ui.colored_label(if valid{SW_OK}else{Color32::DARK_RED},label(ui,if valid{"档案摘要一致"}else{"档案摘要异常"}));
    let source_match=r["body"]["payload"]["source_sha256"].as_str()==Some(self.audit_source_digest().as_str());
    let current_match=source_match&&sha(&r["body"]["payload"])==sha(&self.audit_payload());
    ui.small(label(ui,if current_match{"当前证据一致"}else if source_match{"来源一致；运行证据为历史快照"}else{"历史版本；来源已变更"}));
    ui.label(r["sha256"].as_str().unwrap_or(""));
    if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出冻结证据 JSON",valid,false).clicked(){if let Ok(id)=Uuid::parse_str(r["body"]["id"].as_str().unwrap_or("")){let bytes=serde_json::to_vec_pretty(r).unwrap();self.save_export_file(&format!("audit-{id}.json"),&bytes);}}
  }
  if let Some(e)=&self.audit_state.error{ui.colored_label(Color32::DARK_RED,localized(ui.ctx(),e));}
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::compact_ui_tests::{capture,click};
 use rust_decimal_macros::dec;
 fn fixture()->EngCraftDesktopApp{
  let mut a=EngCraftDesktopApp::blank();let src=seed::build_seed_project();let mut e=src.entities.iter().find(|e|e.category==EntityCategory::BimWall).unwrap().clone();
  e.id=Uuid::new_v4();e.name="客户原名 A".into();e.dims=ExactDimension3D::from_mm(1000,1000,1000);e.origin=FixedPoint3D::ORIGIN;e.cylinder=None;e.openings.clear();e.param_bindings=Default::default();e.property_overrides.clear();
  let mut m=src.property_library.get("mat-concrete-c35").unwrap().clone();m.id="synthetic-audit".into();m.physical.density_kg_m3=dec!(2000);m.cost.unit="m3".into();m.cost.currency=Currency::USD;m.cost.labor_rate=Decimal::ZERO;m.cost.material_rate=dec!(100);m.cost.plant_rate=Decimal::ZERO;m.cost.subcontract_rate=Decimal::ZERO;m.cost.wastage_pct=Decimal::ZERO;m.carbon.embodied_carbon_kgco2e_per_unit=dec!(50);e.property_id=Some(m.id.clone());a.doc.property_library.profiles.insert(m.id.clone(),m);
  if let TagClassification::Classified{ref mut cbs,..}=e.classification{cbs.unit="m3".into();cbs.composite_recipe=None;}
  a.doc.entities=vec![e];a.doc.costing_config.display_currency=Currency::USD;a.doc.costing_config.fee_items.clear();a.recompute_all();a.switch_module(ModuleId::Audit);a
 }
 fn input(a:&mut EngCraftDesktopApp,metric:&str,unit:&str,limit:&str,title:&str){
  let id=a.audit_state.selected_rule.clone().unwrap();let d=a.audit_state.draft.as_mut().unwrap();let r=d.rules.iter_mut().find(|r|r.id==id).unwrap();r.title=title.into();r.metric=metric.into();r.unit=unit.into();r.enabled=true;r.evidence="Synthetic acceptance, not statutory".into();d.values.insert(id,limit.into());d.reason="Synthetic project rule".into();
 }
 #[test]
 fn actual_project_limits_preview_freeze_and_historical_integrity(){
  let mut a=fixture();assert!(a.doc.audit_rules.is_empty());assert_eq!(a.cost.grand_total_incl_tax,dec!(100));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.050));
  let src=a.doc.entities.clone();let rev=a.doc.revision;
  click(&mut a,"项目阈值");capture(&mut a,"10A_zh_no_limits");
  click(&mut a,"编辑项目规则");click(&mut a,"新增项目规则");input(&mut a,"grand_total_incl_tax","USD","120","Budget 120");let budget=a.audit_state.selected_rule.clone().unwrap();
  click(&mut a,"预览项目规则");let p=a.audit_state.rule_preview.as_ref().unwrap();assert!(p.checks.iter().any(|c|c.id==budget&&c.passed&&c.actual_value.split_whitespace().next().and_then(|v|Decimal::from_str_exact(v).ok())==Some(dec!(100))));
  assert_eq!(a.doc.revision,rev);assert!(a.doc.audit_rules.is_empty());a.ui_lang=UiLang::EnUs;capture(&mut a,"10A_en_budget_preview");a.ui_lang=UiLang::ZhCn;capture(&mut a,"10A_zh_budget_preview");
  a.audit_state.draft.as_mut().unwrap().values.insert(budget.clone(),"121".into());assert!(a.commit_rules().is_err());assert!(a.doc.audit_rules.is_empty());
  a.audit_state.draft.as_mut().unwrap().values.insert(budget.clone(),"120".into());click(&mut a,"预览项目规则");click(&mut a,"确认项目规则");assert_eq!(a.doc.revision,rev+1);assert!(a.doc.audit_rules[0].enabled);assert_eq!(a.doc.audit_rule_events.len(),1);assert_eq!(a.doc.entities,src);
  click(&mut a,"编辑项目规则");click(&mut a,"新增项目规则");input(&mut a,"total_carbon_tco2e","tCO2e","0.04","Carbon 0.04");let carbon=a.audit_state.selected_rule.clone().unwrap();
  click(&mut a,"新增项目规则");input(&mut a,"grand_total_incl_tax","EUR","120","EUR cap");let wrong=a.audit_state.selected_rule.clone().unwrap();
  click(&mut a,"预览项目规则");let p=a.audit_state.rule_preview.as_ref().unwrap();assert!(p.checks.iter().any(|c|c.id==budget&&c.passed));assert!(p.checks.iter().any(|c|c.id==carbon&&!c.passed));assert!(p.checks.iter().any(|c|c.id==wrong&&c.kind=="CUSTOM_INVALID"&&c.actual_value=="Not evaluated"));
  capture(&mut a,"10A_zh_rules_mixed");click(&mut a,"确认项目规则");assert_eq!(a.doc.audit_rules.len(),3);
  click(&mut a,"审计快照");click(&mut a,"生成审计预览");assert!(a.audit_state.snapshot.is_some());capture(&mut a,"10A_zh_snapshot_preview");let rev=a.doc.revision;
  click(&mut a,"冻结审计证据");assert_eq!(a.doc.audit_snapshots.len(),1);assert_eq!(a.doc.revision,rev);assert!(a.audit_completion_check().is_err());
  let old=a.doc.audit_snapshots[0].clone();assert_eq!(old["sha256"].as_str(),Some(sha(&old["body"]).as_str()));assert_eq!(old["body"]["payload"]["source_sha256"].as_str(),Some(a.audit_source_digest().as_str()));
  a.doc.entities[0].dims.length=FixedLength::from_mm(2000);a.recompute_all();assert_ne!(old["body"]["payload"]["source_sha256"].as_str(),Some(a.audit_source_digest().as_str()));assert_eq!(a.doc.audit_snapshots[0],old);capture(&mut a,"10A_zh_historical");
  let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);assert_eq!(b.doc.audit_snapshots[0],old);assert_eq!(b.doc.audit_rule_events.len(),2);assert_eq!(b.doc.audit_rules,a.doc.audit_rules);assert_eq!(b.cost.grand_total_incl_tax,dec!(200));assert!(b.audit_completion_check().is_err());
  b.doc.audit_snapshots[0]["body"]["payload"]["revision"]=serde_json::json!(999);assert!(b.audit_completion_check().unwrap_err().contains("摘要"));
 }
 #[test]
 fn r15_actual_carbon_threshold_exact_evidence_not_rounded_display(){
  let mut a=fixture();
  a.doc.property_library.profiles.get_mut("synthetic-audit").unwrap().carbon.embodied_carbon_kgco2e_per_unit=dec!(50.49);
  a.recompute_all();assert_eq!(a.cost.grand_total_incl_tax,dec!(100));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.050));
  assert_eq!(a.cost.carbon_lines[0].original_quantity_with_allowance,dec!(1));assert_eq!(a.cost.carbon_lines[0].factor_kgco2e_per_unit,dec!(50.49));
  click(&mut a,"项目阈值");click(&mut a,"编辑项目规则");click(&mut a,"新增项目规则");
  input(&mut a,"total_carbon_tco2e","tCO2e","0.050","Carbon cap 0.050");let rule=a.audit_state.selected_rule.clone().unwrap();
  click(&mut a,"预览项目规则");
  let c=a.audit_state.rule_preview.as_ref().unwrap().checks.iter().find(|c|c.id==rule).unwrap();
  eprintln!("R15 actual preview: passed={} actual={} message={}",c.passed,c.actual_value,c.message);
  assert!(!c.passed,"Carbon factor 50.49 kg at 1 m3 exceeds 0.050 t cap, even if display rounds to 0.050");
  assert!(c.actual_value.starts_with("0.05049 "));
  capture(&mut a,"R15_zh_cap_fail");a.ui_lang=UiLang::EnUs;capture(&mut a,"R15_en_cap_fail");a.ui_lang=UiLang::ZhCn;
  click(&mut a,"确认项目规则");assert_eq!(a.doc.audit_rules[0].version,1);
  click(&mut a,"审计快照");click(&mut a,"生成审计预览");
  let evidence=a.audit_payload();let finding=evidence["findings"].as_array().unwrap().iter().find(|f|f["code"]=="project_rules").unwrap();
  assert_eq!(finding["status"],"REVIEW");let basis=&finding["details"]["carbon_threshold_basis"];
  assert_eq!(basis["algorithm"],"CARBON_SOURCE_PRODUCT_SUM_V1");assert_eq!(basis["threshold_tco2e"].as_str().and_then(|v|Decimal::from_str_exact(v).ok()),Some(dec!(0.05049)));assert_eq!(basis["source_rows"][0]["product_kg"].as_str().and_then(|v|Decimal::from_str_exact(v).ok()),Some(dec!(50.49)));
  capture(&mut a,"R15_zh_audit_review");click(&mut a,"冻结审计证据");let old=a.doc.audit_snapshots[0].clone();
  assert!(a.audit_completion_check().is_err());
  // A legacy Done flag may survive from the display-rounded check; reopening
  // with the failed current cap must never carry that completion claim forward.
  a.doc.workflow.steps[9]=eng_bundle::StepStatus::Done;
  let bytes=pack_ecp_bundle(&a.doc).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);
  assert_eq!(b.doc.workflow.steps[9],eng_bundle::StepStatus::Pending);assert!(b.doc.workflow.needs_review[9]);assert_eq!(b.doc.audit_snapshots[0],old);
  assert!(b.audit_completion_check().is_err());
  // Explicit revised threshold; equality passes without changing the model,
  // source carbon estimate, commercial quantities or the old snapshot.
  let model=b.doc.entities.clone();b.switch_module(ModuleId::Audit);click(&mut b,"项目阈值");click(&mut b,"编辑项目规则");
  b.audit_state.selected_rule=Some(rule.clone());b.audit_state.draft.as_mut().unwrap().values.insert(rule.clone(),"0.05049".into());b.audit_state.draft.as_mut().unwrap().reason="Synthetic equality boundary".into();
  click(&mut b,"预览项目规则");assert!(b.audit_state.rule_preview.as_ref().unwrap().checks[0].passed);
  b.ui_lang=UiLang::EnUs;capture(&mut b,"R15_en_cap_equal");b.ui_lang=UiLang::ZhCn;capture(&mut b,"R15_zh_cap_equal");
  click(&mut b,"确认项目规则");assert_eq!(b.doc.audit_rules[0].version,2);assert_eq!(b.doc.entities,model);assert_eq!(b.doc.audit_snapshots[0],old);assert_eq!(b.cost.grand_total_incl_tax,dec!(100));assert_eq!(b.cost.total_embodied_carbon_tco2e,dec!(0.050));
  let payload=b.audit_payload();let finding=payload["findings"].as_array().unwrap().iter().find(|f|f["code"]=="project_rules").unwrap();assert_eq!(finding["status"],"REVIEW");assert_eq!(finding["details"]["carbon_authority_pending"],true);
  // Missing material still fails closed, not a zero-valued passing cap.
  b.doc.entities[0].property_id=None;b.recompute_all();assert!(b.cost.carbon_threshold_tco2e().is_none());let c=b.constraints.checks.iter().find(|c|c.id==rule).unwrap();assert!(!c.passed);assert_eq!(c.actual_value,"Not evaluated");
 }
 #[test]
 fn r15_two_actual_rows_before_kg_and_tonne_rounding() {
    let mut a=fixture();let mut e=a.doc.entities[0].clone();e.id=Uuid::new_v4();e.origin.x=FixedLength::from_mm(2000);a.doc.entities.push(e);
    a.doc.property_library.profiles.get_mut("synthetic-audit").unwrap().carbon.embodied_carbon_kgco2e_per_unit=dec!(50.004);
    a.recompute_all();assert_eq!(a.cost.carbon_lines.len(),2);assert_eq!(a.cost.carbon_lines.iter().map(|l|l.carbon_kgco2e).sum::<Decimal>(),dec!(100.00));
    assert_eq!(a.cost.carbon_threshold_tco2e(),Some(dec!(0.100008)));
    assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.100));assert_eq!(a.cost.grand_total_incl_tax,dec!(200));
    let rule=CustomRuleSpec{id:"two-line-cap".into(),title:"Two line cap".into(),metric:"total_carbon_tco2e".into(),max_limit:dec!(0.100005),version:1,unit:"tCO2e".into(),evidence:"Synthetic independent calculation".into(),enabled:true};
    a.doc.audit_rules.push(rule);a.refresh_document();let c=a.constraints.checks.iter().find(|c|c.id=="two-line-cap").unwrap();
    assert!(!c.passed);assert!(c.actual_value.starts_with("0.100008 "));
 }
 #[test]
 fn r16a_actual_unverified_carbon_cannot_pass_authority_gate(){
  let mut a=fixture();assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.050));
  click(&mut a,"审计快照");click(&mut a,"生成审计预览");
  let payload=a.audit_state.snapshot.as_ref().unwrap().payload.clone();let c=payload["findings"].as_array().unwrap().iter().find(|f|f["code"]=="carbon").unwrap();
  eprintln!("R16A old audit carbon finding: {}",c);
  assert_eq!(c["status"],"REVIEW","Numerical material library assumption is not authoritative A1–A3 evidence");
 }
 #[test]
 fn missing_basis_and_unknown_metric_never_pass(){
  let mut a=fixture();a.begin_rules();a.audit_state.draft.as_mut().unwrap().reason="Synthetic rule change".into();
  let mut rule=CustomRuleSpec{id:"bad".into(),title:"Unknown test".into(),metric:"unknown".into(),max_limit:Decimal::ZERO,version:1,unit:"m".into(),evidence:"Synthetic acceptance".into(),enabled:true};
  let check=evaluate_constraints(&a.doc.entities,&a.cost,&[rule.clone()]);assert!(check.checks.iter().any(|c|c.id=="bad"&&!c.passed&&c.actual_value=="Not evaluated"));
  rule.metric="grand_total_incl_tax".into();rule.unit="USD".into();rule.evidence.clear();assert!(rule.validate().is_err());rule.evidence="Synthetic".into();a.doc.audit_rules=vec![rule.clone()];a.doc.entities[0].property_id=None;a.recompute_all();
  assert!(a.constraints.checks.iter().any(|c|c.id=="bad"&&!c.passed&&c.actual_value.contains("partial")));
  let blank=EngCraftDesktopApp::blank();let check=evaluate_constraints(&blank.doc.entities,&blank.cost,&[rule]);assert!(check.checks.iter().any(|c|c.id=="bad"&&!c.passed));
 }
}
