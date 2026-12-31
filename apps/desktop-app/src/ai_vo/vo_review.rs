//! An auditable estimate is not a contractual variation approval.
use super::*;
use eng_bundle::VoBaseline;

#[derive(Clone)]
struct BaselineDraft{source:String,candidate:VoBaseline,reason:String}
#[derive(Default)]
pub(crate) struct VoUi{draft:Option<BaselineDraft>,report_source:Option<String>,error:Option<String>,selected_record:Option<String>,row:usize}
fn sha<T:serde::Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).unwrap()).unwrap())}
fn l(ui:&egui::Ui,s:&str)->String{crate::localize::tr(ui.ctx(),s).to_string()}
fn money(v:Option<Decimal>,ui:&egui::Ui)->String{v.map(|d|d.normalize().to_string()).unwrap_or_else(||l(ui,"待核"))}
impl EngCraftDesktopApp{
 pub(crate) fn vo_has_pending(&self)->bool{self.vo_state.draft.is_some()}
 fn vo_other_pending(&self)->bool{self.nrm_vo_pending()||self.sketch_has_draft()||self.pending_sketch_edit()||self.unconfirmed_feature()||self.qto_rule_pending()||self.fee_pending()||self.price_basis_pending()||self.audit_rule_pending()||self.external_pending()||self.activity_has_pending()||self.instance_has_pending_preview()}
 fn vo_current_source(&self)->String{sha(&(&self.doc.project_id,self.doc.revision,&self.doc.entities,&self.doc.property_library,&self.doc.costing_config,&self.fx))}
 fn vo_compare_source(&self)->String{sha(&(&self.baseline,self.vo_current_source()))}
 pub(crate) fn vo_report_current(&self)->bool{self.vo_report.is_some()&&self.vo_state.report_source.as_ref()==Some(&self.vo_compare_source())}
 pub(crate) fn preview_vo_baseline(&mut self){
  if self.vo_other_pending(){self.notify("请先确认或取消当前编辑",true);return;}
  if self.doc.entities.is_empty(){self.notify("空模型不能锁定变更基准",true);return;}
  if self.vo_has_pending(){return;}
  self.vo_state.draft=Some(BaselineDraft{source:self.vo_current_source(),candidate:VoBaseline::capture(&self.doc),reason:String::new()});
  self.vo_state.error=None;self.switch_module(ModuleId::Phase4Vo);self.sidebar.pages[10]=0;
 }
 pub(crate) fn confirm_vo_baseline(&mut self)->Result<(),String>{
  if self.vo_other_pending(){return Err("请先确认或取消当前编辑".into());}
  let d=self.vo_state.draft.clone().ok_or("先预览新基准")?;
  if d.source!=self.vo_current_source(){return Err("基准候选已过期；重新预览".into());}
  if d.reason.trim().is_empty()||d.reason.chars().count()>500{return Err("请填写1–500字基准依据".into());}
  if self.doc.vo_baseline_history.len()>=64{return Err("基准档案已达64份上限，旧基准保留".into());}
  let mut baseline=d.candidate;baseline.id=Some(Uuid::new_v4());baseline.recorded_at=Some(Utc::now());baseline.reason=d.reason.trim().to_owned();baseline.source_sha256=baseline.digest();
  if let Some(old)=self.doc.vo_baseline.take(){self.doc.vo_baseline_history.push(old);}
  self.doc.vo_baseline=Some(baseline.clone());self.baseline=baseline;self.doc.updated_at=Utc::now();self.doc.workflow.steps[10]=eng_bundle::StepStatus::Pending;self.doc.workflow.needs_review[10]=true;
  self.vo_report=None;self.vo_state.report_source=None;self.vo_state.draft=None;self.vp.changes=None;self.notify("变更基准已冻结；旧基准保留",false);Ok(())
 }
 pub(crate) fn calculate_vo_preview(&mut self){
  if self.vo_other_pending()||self.vo_has_pending(){self.notify("请先确认或取消当前编辑",true);return;}
  if self.doc.vo_baseline.is_none(){self.vo_report=None;self.vo_state.report_source=None;self.notify("请先预览并确认变更基准；临时基准不能作为正式VO",true);return;}
  if self.baseline.id.is_some()&&!self.baseline.formal_for(&self.doc.project_id){self.vo_report=None;self.vo_state.report_source=None;self.notify("变更基准源摘要异常",true);return;}
  let vo_num=format!("VO-R{}-to-R{}",self.baseline.revision,self.doc.revision);
  let report=eng_phase4::compare_vo_snapshots(&vo_num,self.baseline.revision,&self.baseline.entities,&self.baseline.property_library,&self.baseline.costing_config,self.doc.revision,&self.doc.entities,&self.doc.property_library,&self.doc.costing_config,&self.fx);
  let incomplete=!report.reconciliation.pricing_complete||!report.reconciliation.carbon_complete||!self.baseline.formal_for(&self.doc.project_id);
  self.vo_report=Some(report);self.vo_state.report_source=Some(self.vo_compare_source());self.vo_state.row=0;
  self.drawer_open=true;self.drawer_mode=DrawerMode::Vo;
  if incomplete{self.notify("变更核算不完整，价格/碳量须复核。",true);}else{self.notify("变更估算已预览；未冻结、未商务批准",false);}
 }
 fn vo_record_payload(&self)->Result<serde_json::Value,String>{
  if !self.vo_report_current(){return Err("变更候选已过期；重新核算".into());}
  let r=self.vo_report.as_ref().unwrap();
  Ok(serde_json::json!({"project_id":self.doc.project_id,"baseline_id":self.baseline.id,"baseline_revision":self.baseline.revision,"baseline_recorded_at":self.baseline.recorded_at,"baseline_reason":self.baseline.reason,"baseline_sha256":self.baseline.source_sha256,"formal_baseline":self.baseline.formal_for(&self.doc.project_id),"comparison_source_sha256":self.vo_compare_source(),"current_revision":self.doc.revision,"report":r,"status":if r.reconciliation.pricing_complete&&r.reconciliation.carbon_complete&&self.baseline.formal_for(&self.doc.project_id){"ESTIMATE_RECONCILED"}else{"REVIEW_PENDING"},"scope":if self.nrm2_active(){"Legacy component estimate only; not NRM2 grouped work-item valuation or contractual VO approval"}else{"Internal estimate; not contractual VO approval"}}))
 }
 pub(crate) fn freeze_vo_estimate(&mut self)->Result<(),String>{
  if self.vo_other_pending()||self.vo_has_pending(){return Err("请先确认或取消当前编辑".into());}
  if !self.baseline.formal_for(&self.doc.project_id){return Err("旧版基准缺少正式来源；只可预览".into());}
  if self.doc.vo_records.len()>=128{return Err("变更档案已达128份上限，旧记录保留".into());}
  let payload=self.vo_record_payload()?;let body=serde_json::json!({"id":Uuid::new_v4(),"recorded_at":Utc::now().to_rfc3339(),"payload":payload});
  if serde_json::to_vec(&body).map_err(|e|e.to_string())?.len()>8*1024*1024{return Err("变更档案超过8MiB；缩小审查范围".into());}
  self.vo_state.selected_record=body["id"].as_str().map(str::to_owned);self.doc.vo_records.push(serde_json::json!({"sha256":sha(&body),"body":body}));self.doc.updated_at=Utc::now();self.notify("变更估算已冻结；未经商务批准",false);Ok(())
 }
 pub(crate) fn vo_completion_check(&self)->Result<(),String>{
  if self.nrm2_active()||self.nrm_vo_started(){return self.nrm_vo_completion();}
  let last=self.doc.vo_records.last().ok_or("先冻结当前变更估算证据")?;
  if last["sha256"].as_str()!=Some(sha(&last["body"]).as_str()){return Err("变更档案摘要异常".into());}
  if last["body"]["payload"]["comparison_source_sha256"].as_str()!=Some(self.vo_compare_source().as_str()){return Err("历史变更估算不是当前来源；重新核算".into());}
  if last["body"]["payload"]["status"]!="ESTIMATE_RECONCILED"{return Err("变更估算仍有待核项".into());}
  if self.vo_has_pending()||self.vo_other_pending(){return Err("请先确认或取消当前编辑".into());}Ok(())
 }
 pub(crate) fn export_vo_preview(&mut self){
  if !self.vo_report_current(){self.calculate_vo_preview();}
  match self.vo_record_payload(){Ok(p)=>{let data=serde_json::json!({"document_kind":"UNFROZEN_PREVIEW","payload":p});let name=format!("VO-preview-R{}-R{}.json",self.baseline.revision,self.doc.revision);self.save_export_file(&name,&serde_json::to_vec_pretty(&data).unwrap());},Err(e)=>self.notify(e,true)}
 }
 fn choose_vo_baseline(&mut self,b:VoBaseline){
  if self.vo_has_pending(){self.notify("请先确认或取消当前编辑",true);return;}
  if b.id.is_some()&&!b.formal_for(&self.doc.project_id){self.notify("变更基准源摘要异常",true);return;}
  self.baseline=b;self.vo_report=None;self.vo_state.report_source=None;self.vp.changes=None;
 }
 #[cfg(test)]
 pub(crate) fn confirm_test_vo_baseline(&mut self){
  self.vo_state.draft.as_mut().expect("baseline preview").reason="Synthetic baseline acceptance".into();self.confirm_vo_baseline().unwrap();
 }
 pub(crate) fn vo_review_panel(&mut self,ui:&mut egui::Ui){
  ui.label(l(ui,"变更估算，非商务批准"));if self.nrm2_active(){ui.colored_label(SW_ERR,l(ui,"旧逐构件VO估算，不是NRM2分组清单变更计价"));}
  ui.label(format!("R{} → R{} · {}",self.baseline.revision,self.doc.revision,self.cost.currency.code()));
  if self.doc.vo_baseline.is_none(){ui.colored_label(Color32::GRAY,l(ui,"未锁定 · 临时基准"));}
  else if self.baseline.formal_for(&self.doc.project_id){ui.colored_label(SW_OK,l(ui,"基准档案摘要一致"));ui.small(self.baseline.recorded_at.map(|d|d.format("%F %R UTC").to_string()).unwrap_or_default());ui.small(&self.baseline.reason);}
  else{ui.colored_label(SW_ERR,l(ui,"旧版基准缺少正式来源；只可预览"));}
  if !self.vo_has_pending()&&crate::icons::action_button(ui,SwIcon::Lock,"锁定当前为基准",true,false).clicked(){self.preview_vo_baseline();}
  if let Some(d)=self.vo_state.draft.as_mut(){
   ui.label(format!("{} R{} · {}",l(ui,"基准候选"),d.candidate.revision,d.candidate.entities.len()));
   ui.label(l(ui,"基准依据"));ui.add(egui::TextEdit::multiline(&mut d.reason).desired_rows(2));
   if crate::icons::action_button(ui,SwIcon::CheckOk,"确认基准",true,false).clicked(){self.vo_state.error=self.confirm_vo_baseline().err();}
   if crate::icons::action_button(ui,SwIcon::ClearX,"取消基准候选",true,false).clicked(){self.vo_state.draft=None;self.vo_state.error=None;}
  }
  let options=self.doc.vo_baseline_history.iter().enumerate().map(|(i,b)|(i,b.id,b.revision)).collect::<Vec<_>>();
  if !options.is_empty(){ui.collapsing(l(ui,"历史基准"),|ui|{
   for (i,id,rev) in options{
    if ui.selectable_label(id==self.baseline.id,format!("R{rev} · #{}",i+1)).clicked(){if let Some(b)=self.doc.vo_baseline_history.get(i).cloned(){self.choose_vo_baseline(b);}}
   }
   if crate::icons::action_button(ui,SwIcon::OpenFolder,"当前锁定基准",true,false).clicked(){if let Some(b)=self.doc.vo_baseline.clone(){self.choose_vo_baseline(b);}}
  });}
  ui.horizontal_wrapped(|ui|{
   if crate::icons::action_button(ui,SwIcon::RebuildTrafficLight,"升版 Rev+1",true,false).clicked(){self.recompute_all();self.notify(format!("工程已升版至 Rev {}",self.doc.revision),false);}
   if crate::icons::action_button(ui,SwIcon::ExportArrow,"重新核算并导出 VO JSON",true,false).clicked(){self.export_vo();}
  });
  let current=self.vo_report_current();
  if crate::icons::action_button(ui,SwIcon::SaveDisk,"冻结变更估算",current&&self.baseline.formal_for(&self.doc.project_id)&&!self.vo_has_pending(),false).clicked(){self.vo_state.error=self.freeze_vo_estimate().err();}
  if let Some(r)=&self.vo_report{
   if r.quantity_precision_change.is_some(){ui.colored_label(Color32::from_rgb(180,105,20),l(ui,"含数量精度政策差异；不是物理增减或商务批准"));}
   let d=&r.reconciliation;
   if !current{ui.colored_label(SW_ERR,l(ui,"变更候选已过期；重新核算"));}
   if !d.pricing_complete||!d.carbon_complete{ui.colored_label(SW_ERR,l(ui,"变更核算不完整，价格/碳量须复核。"));}
   if let Some(b)=&d.comparison_fx{ui.small(format!("{}: {}",l(ui,"比较汇率依据"),if b.fx_confirmed{b.fx_date.as_str()}else{"—"}));if b.fx_confirmed{ui.small(&b.fx_reference);}}
   ui.label(format!("{}: {} {} → {}",l(ui,if d.pricing_complete{"含税估算"}else{"已计价部分"}),r.currency_code,r.baseline_priced_subtotal,r.current_priced_subtotal));
   ui.label(format!("{}: {}",l(ui,"净造价变化"),money(r.net_vo_cost_delta,ui)));
   ui.label(format!("{}: {} tCO2e",l(ui,"净碳排变化"),money(r.net_vo_carbon_delta_tco2e,ui)));
   ui.label(format!("{} {} → {}",l(ui,"直接费"),d.baseline_direct,d.current_direct));
   ui.label(format!("{} {} → {}",l(ui,"非税费用"),d.baseline_fees,d.current_fees));
   ui.label(format!("{} {} → {}",l(ui,"税额"),d.baseline_tax,d.current_tax));
   ui.small(format!("{}: {}",l(ui,"总差复核残差"),money(d.total_delta_residual,ui)));
   ui.label(crate::localize::tr_message(ui.ctx(),format!("新增 {} / 删除 {} / 修改 {}",r.added_count,r.removed_count,r.modified_count)));
   if !d.lines.is_empty(){
    ui.horizontal(|ui|{ui.label(l(ui,"计量明细"));let mut row=self.vo_state.row.min(d.lines.len()-1)+1;ui.add(egui::DragValue::new(&mut row).range(1..=d.lines.len()));self.vo_state.row=row-1;ui.label(format!("/{}",d.lines.len()));});
    let row=&d.lines[self.vo_state.row.min(d.lines.len()-1)];ui.label(&row.entity_name);ui.small(format!("{} · {}",row.cbs_code,row.unit));
    let state=|s:&str|match s{"ABSENT"=>"本侧不存在","UNPRICED"=>"未计价","UNKNOWN_QUANTITY"=>"数量待核",_=>"已计价估算"};
    for (name,side) in [("基准侧",&row.baseline),("当前侧",&row.current)]{
     ui.small(format!("{} · {}",l(ui,name),l(ui,state(&side.status))));
     ui.small(format!("{}: {} {}",l(ui,"实测量"),money(side.measured_quantity,ui),row.unit));ui.label(format!("{}: {} {} × {} = {}",l(ui,"商业量"),money(side.commercial_quantity,ui),row.unit,money(side.unit_rate,ui),money(side.amount,ui)));
     if let (Some(c),Some(v))=(&side.source_currency,side.source_rate){ui.small(format!("{}: {} {} · FX {}",l(ui,"源费率"),c,v,money(side.applied_fx,ui)));}
    }
    ui.label(format!("ΔQ {} {} · Δ {}",money(row.quantity_delta,ui),row.unit,money(row.amount_delta,ui)));
    if row.quantity_effect.is_some(){ui.small(format!("{} {} | {} {} | {} {}",l(ui,"量差"),money(row.quantity_effect,ui),l(ui,"价差"),money(row.rate_effect,ui),l(ui,"舍入"),money(row.rounding_residual,ui)));}
   }
   ui.collapsing(l(ui,"费用与税差"),|ui|{
    for f in &d.fees{let title=f.current.as_ref().or(f.baseline.as_ref()).map(|r|r.name.as_str()).unwrap_or(f.id.as_str());ui.label(format!("{} · {}",l(ui,if f.tax{"税额"}else{"非税费用"}),title));ui.small(format!("{} → {} · Δ {}",money(f.baseline.as_ref().map(|v|v.amount).or_else(||f.amount_delta.is_some().then_some(Decimal::ZERO)),ui),money(f.current.as_ref().map(|v|v.amount).or_else(||f.amount_delta.is_some().then_some(Decimal::ZERO)),ui),money(f.amount_delta,ui)));}
   });
  }
  ui.separator();ui.label(format!("{}: {}",l(ui,"冻结估算档案"),self.doc.vo_records.len()));
  let rows=self.doc.vo_records.iter().map(|v|(v["body"]["id"].as_str().unwrap_or("").to_owned(),v["body"]["payload"]["baseline_revision"].as_u64().unwrap_or(0),v["body"]["payload"]["current_revision"].as_u64().unwrap_or(0))).collect::<Vec<_>>();
  for (id,b,r) in &rows{if ui.selectable_label(Some(id)==self.vo_state.selected_record.as_ref(),format!("R{b} → R{r} · {}",id.get(..8).unwrap_or(id))).clicked(){self.vo_state.selected_record=Some(id.clone());}}
  if let Some(v)=self.doc.vo_records.iter().find(|r|r["body"]["id"].as_str()==self.vo_state.selected_record.as_deref()){
   let valid=v["sha256"].as_str()==Some(sha(&v["body"]).as_str());let current=v["body"]["payload"]["comparison_source_sha256"].as_str()==Some(self.vo_compare_source().as_str());
   ui.colored_label(if valid{SW_OK}else{SW_ERR},l(ui,if valid{"档案摘要一致"}else{"档案摘要异常"}));ui.small(l(ui,if current{"当前证据一致"}else{"历史版本；来源已变更"}));
   if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出冻结估算 JSON",valid,false).clicked(){if let Some(id)=v["body"]["id"].as_str().and_then(|s|Uuid::parse_str(s).ok()){let bytes=serde_json::to_vec_pretty(v).unwrap();self.save_export_file(&format!("VO-{id}.json"),&bytes);}}
  }
  if let Some(e)=&self.vo_state.error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));}
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::compact_ui_tests::{capture,click};
 use rust_decimal_macros::dec;
 fn fixture()->EngCraftDesktopApp{
  let mut a=EngCraftDesktopApp::blank();let src=seed::build_seed_project();let mut e=src.entities.iter().find(|e|e.category==EntityCategory::BimWall).unwrap().clone();
  e.id=Uuid::new_v4();e.name="客户原墙 A".into();e.dims=ExactDimension3D::from_mm(1000,1000,1000);e.origin=FixedPoint3D::ORIGIN;e.cylinder=None;e.openings.clear();e.param_bindings=Default::default();e.property_overrides.clear();
  let mut m=src.property_library.get("mat-concrete-c35").unwrap().clone();m.id="synthetic-vo-11a".into();m.physical.density_kg_m3=dec!(2000);m.cost.unit="m3".into();m.cost.currency=Currency::USD;m.cost.labor_rate=Decimal::ZERO;m.cost.material_rate=dec!(100);m.cost.plant_rate=Decimal::ZERO;m.cost.subcontract_rate=Decimal::ZERO;m.cost.wastage_pct=Decimal::ZERO;m.carbon.embodied_carbon_kgco2e_per_unit=dec!(50);e.property_id=Some(m.id.clone());a.doc.property_library.profiles.insert(m.id.clone(),m);
  if let TagClassification::Classified{ref mut cbs,..}=e.classification{cbs.unit="m3".into();cbs.composite_recipe=None;}
  a.doc.entities=vec![e];a.doc.costing_config.display_currency=Currency::USD;a.doc.costing_config.fee_items=vec![CostFeeItem{id:"fixed".into(),code:"F".into(),name:"合成费用".into(),category:"Custom".into(),basis:FeeBasis::FixedAmount,value:dec!(20),enabled:true},CostFeeItem{id:"tax".into(),code:"T".into(),name:"合成税率".into(),category:"Tax".into(),basis:FeeBasis::PercentOfSubtotal,value:dec!(10),enabled:true}];a.recompute_all();a.switch_module(ModuleId::Phase4Vo);a
 }
 fn lock(a:&mut EngCraftDesktopApp){
  click(a,"锁定当前为基准");assert!(a.vo_has_pending());a.vo_state.draft.as_mut().unwrap().reason="Synthetic baseline acceptance A1".into();click(a,"确认基准");assert!(!a.vo_has_pending(),"{:?}",a.vo_state.error);assert!(a.baseline.formal_for(&a.doc.project_id));
 }
 #[test]
 fn actual_baseline_estimate_reconciliation_freeze_and_history(){
  let mut a=fixture();assert_eq!(a.cost.grand_total_incl_tax,dec!(132));a.vo_compute_now();assert!(a.vo_report.is_none());capture(&mut a,"11A_zh_no_baseline");
  click(&mut a,"锁定当前为基准");assert!(a.doc.vo_baseline.is_none());click(&mut a,"确认基准");assert!(a.vo_state.error.is_some());a.vo_state.draft.as_mut().unwrap().reason="Synthetic baseline acceptance A1".into();capture(&mut a,"11A_zh_baseline_preview");click(&mut a,"确认基准");
  assert!(a.baseline.formal_for(&a.doc.project_id));let original=a.baseline.clone();let orig_id=original.id.unwrap();let orig_hash=original.source_sha256.clone();let original_rev=a.doc.revision;
  a.doc.entities[0].dims.length=FixedLength::from_mm(2000);a.doc.property_library.profiles.get_mut("synthetic-vo-11a").unwrap().cost.material_rate=dec!(120);a.doc.costing_config.fee_items[0].value=dec!(30);a.recompute_all();assert_eq!(a.cost.grand_total_incl_tax,dec!(297));
  click(&mut a,"⚡ 核算 VO");let r=a.vo_report.as_ref().unwrap();let rec=&r.reconciliation;
  assert!(rec.pricing_complete&&rec.carbon_complete,"{:?}",r.pricing_issues);assert_eq!(r.baseline_grand_total,Some(dec!(132)));assert_eq!(r.revised_grand_total,Some(dec!(297)));assert_eq!(r.net_vo_cost_delta,Some(dec!(165)));assert_eq!(rec.known_row_delta,dec!(140));assert_eq!(rec.known_fee_delta,dec!(10));assert_eq!(rec.known_tax_delta,dec!(15));assert_eq!(rec.total_delta_residual,Some(Decimal::ZERO));
  let row=&rec.lines[0];assert_eq!(row.baseline.commercial_quantity,Some(dec!(1)));assert_eq!(row.current.commercial_quantity,Some(dec!(2)));assert_eq!(row.baseline.unit_rate,Some(dec!(100)));assert_eq!(row.current.unit_rate,Some(dec!(120)));assert_eq!(row.quantity_effect,Some(dec!(100)));assert_eq!(row.rate_effect,Some(dec!(40)));assert_eq!(row.rounding_residual,Some(Decimal::ZERO));
  assert_eq!(r.net_vo_carbon_delta_tco2e,Some(dec!(0.05)));capture(&mut a,"11A_zh_reconciled");a.ui_lang=UiLang::EnUs;capture(&mut a,"11A_en_reconciled");a.ui_lang=UiLang::ZhCn;
  click(&mut a,"冻结变更估算");assert_eq!(a.doc.vo_records.len(),1);assert!(a.vo_completion_check().is_ok());let archive=a.doc.vo_records[0].clone();assert_eq!(archive["body"]["payload"]["status"],"ESTIMATE_RECONCILED");assert_eq!(archive["sha256"].as_str(),Some(sha(&archive["body"]).as_str()));
  a.doc.entities[0].dims.length=FixedLength::from_mm(3000);assert!(a.freeze_vo_estimate().is_err());a.recompute_all();assert!(a.vo_completion_check().is_err());assert_eq!(a.doc.vo_records[0],archive);capture(&mut a,"11A_zh_historical");
  lock(&mut a);assert_eq!(a.doc.vo_baseline_history.len(),1);assert_eq!(a.doc.vo_baseline_history[0].source_sha256,orig_hash);assert_eq!(a.doc.vo_baseline_history[0].revision,original_rev);assert_ne!(a.baseline.id,Some(orig_id));let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();
  let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);assert_eq!(b.doc.vo_records[0],archive);assert_eq!(b.doc.vo_baseline_history[0].source_sha256,orig_hash);assert!(b.doc.vo_baseline_history[0].formal_for(&b.doc.project_id));b.choose_vo_baseline(b.doc.vo_baseline_history[0].clone());b.vo_compute_now();assert_eq!(b.vo_report.as_ref().unwrap().baseline_grand_total,Some(dec!(132)));assert_eq!(b.vo_report.as_ref().unwrap().revised_grand_total,Some(dec!(429)));
  b.doc.vo_records[0]["body"]["payload"]["current_revision"]=serde_json::json!(999);assert!(b.vo_completion_check().unwrap_err().contains("摘要"));
 }
 #[test]
 fn actual_unpriced_row_and_common_fx_reconciliation(){
  let mut a=fixture();lock(&mut a);a.doc.entities[0].dims.length=FixedLength::from_mm(2000);a.doc.property_library.profiles.get_mut("synthetic-vo-11a").unwrap().cost.material_rate=dec!(120);a.doc.costing_config.fee_items[0].value=dec!(30);
  a.doc.costing_config.display_currency=Currency::EUR;let mut fx=FxRates::default();fx.per_usd.insert(Currency::EUR,dec!(0.8));let mut basis=eng_costing::pricing::PricingBasis::default();basis.fx_rates=Some(fx);basis.fx_confirmed=true;basis.fx_reference="Synthetic EUR 0.8 per USD".into();basis.fx_date="2026-12-29".into();a.doc.costing_config.pricing_basis=Some(basis);a.recompute_all();a.vo_compute_now();
  let r=a.vo_report.as_ref().unwrap();assert!(r.reconciliation.pricing_complete,"{:?}",r.pricing_issues);assert_eq!(r.currency_code,"EUR");assert_eq!(r.baseline_grand_total,Some(dec!(105.60)));assert_eq!(r.revised_grand_total,Some(dec!(237.60)));assert_eq!(r.net_vo_cost_delta,Some(dec!(132)));assert_eq!(r.reconciliation.total_delta_residual,Some(Decimal::ZERO));assert_eq!(r.reconciliation.lines[0].baseline.applied_fx,Some(dec!(0.8)));assert_eq!(r.reconciliation.lines[0].current.applied_fx,Some(dec!(0.8)));capture(&mut a,"11A_zh_common_fx");
  let saved_basis=a.doc.costing_config.pricing_basis.clone();
  a.doc.costing_config.pricing_basis.as_mut().unwrap().fx_rates.as_mut().unwrap().per_usd.remove(&Currency::EUR);a.recompute_all();a.vo_compute_now();
  let r=a.vo_report.as_ref().unwrap();assert!(r.net_vo_cost_delta.is_none());assert_eq!(r.net_vo_carbon_delta_tco2e,Some(dec!(0.05)));assert!(r.reconciliation.carbon_complete&&!r.reconciliation.pricing_complete);
  a.doc.costing_config.pricing_basis=saved_basis;
  a.doc.entities[0].property_id=None;a.recompute_all();a.vo_compute_now();let r=a.vo_report.as_ref().unwrap();assert!(!r.reconciliation.pricing_complete);assert!(r.net_vo_cost_delta.is_none()&&r.revised_grand_total.is_none());assert!(r.reconciliation.lines.iter().any(|l|l.amount_delta.is_none()&&l.current.amount.is_none()));assert!(r.reconciliation.total_delta_residual.is_none());assert!(r.items.iter().all(|i|i.cost_delta.is_none()));capture(&mut a,"11A_zh_unpriced");a.freeze_vo_estimate().unwrap();assert_eq!(a.doc.vo_records.last().unwrap()["body"]["payload"]["status"],"REVIEW_PENDING");assert!(a.vo_completion_check().is_err());
 }
 #[test]
 fn stable_identity_separates_added_removed_and_incompatible_units(){
  let mut a=fixture();lock(&mut a);let removed=a.doc.entities[0].id;let mut added=a.doc.entities[0].clone();added.id=Uuid::new_v4();let added_id=added.id;added.name="Added".into();a.doc.entities=vec![added];a.recompute_all();a.vo_compute_now();
  let r=a.vo_report.as_ref().unwrap();assert_eq!((r.added_count,r.removed_count),(1,1));let rows=&r.reconciliation.lines;assert_eq!(rows.len(),2);let b=rows.iter().find(|r|r.entity_id==removed).unwrap();let n=rows.iter().find(|r|r.entity_id==added_id).unwrap();assert_eq!(b.current.status,"ABSENT");assert_eq!(b.current.amount,Some(Decimal::ZERO));assert_eq!(b.amount_delta,Some(dec!(-100)));assert_eq!(n.baseline.status,"ABSENT");assert_eq!(n.amount_delta,Some(dec!(100)));assert_eq!(r.net_vo_cost_delta,Some(Decimal::ZERO));
  a.doc.entities= a.baseline.entities.clone();if let TagClassification::Classified{ref mut cbs,..}=a.doc.entities[0].classification{cbs.unit="m2".into();}a.doc.property_library.profiles.get_mut("synthetic-vo-11a").unwrap().cost.unit="m2".into();a.recompute_all();a.vo_compute_now();let rows=&a.vo_report.as_ref().unwrap().reconciliation.lines;assert_eq!(rows.len(),2);assert!(rows.iter().any(|r|r.unit=="m3"&&r.current.status=="ABSENT"));assert!(rows.iter().any(|r|r.unit=="m2"&&r.baseline.status=="ABSENT"));assert!(rows.iter().all(|l|l.quantity_effect.is_none()));
 }
 #[test]
 fn baseline_preview_refuses_stale_and_retains_legacy_archive(){
  let mut a=fixture();a.preview_vo_baseline();a.vo_state.draft.as_mut().unwrap().reason="Synthetic".into();a.doc.entities[0].dims.length=FixedLength::from_mm(2000);assert!(a.confirm_vo_baseline().is_err());assert!(a.doc.vo_baseline.is_none());a.vo_state.draft=None;
  // A pre-11A saved baseline can be compared but is not formal evidence.
  a.doc.vo_baseline=Some(VoBaseline::capture(&a.doc));a.baseline=a.doc.vo_baseline.clone().unwrap();a.vo_compute_now();assert!(a.vo_report.is_some());assert!(a.freeze_vo_estimate().is_err());lock(&mut a);assert_eq!(a.doc.vo_baseline_history.len(),1);assert!(a.doc.vo_baseline_history[0].id.is_none());
 }
}
