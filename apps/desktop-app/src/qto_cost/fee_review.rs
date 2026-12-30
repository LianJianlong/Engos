//! Project fee and tax rule editing. Preview is isolated; commit records full
//! before/after configuration and exact fee dependency/amount evidence.
use super::*;
use eng_costing::{CostingConfig,CostSummaryReport};
use std::collections::BTreeMap;

#[derive(Debug,Clone,serde::Serialize)]
struct Draft{config:CostingConfig,values:BTreeMap<String,String>,evidence:String}
impl Draft{
 fn from_config(config:CostingConfig)->Self{
  let values=config.fee_items.iter().map(|f|(f.id.clone(),f.value.to_string())).collect();
  Self{config,values,evidence:String::new()}
 }
 fn checked_config(&self)->Result<CostingConfig,String>{
  if self.evidence.trim().is_empty()||self.evidence.chars().count()>500{return Err("请填写1–500字项目费用依据；预置费率不是法定税率".into());}
  let mut c=self.config.clone();
  for f in &mut c.fee_items{
   let raw=self.values.get(&f.id).ok_or("费用值缺失")?;
   f.value=Decimal::from_str_exact(raw.trim()).map_err(|_|format!("费用 {} 的数值必须为精确十进制",f.id))?;
  }
  Ok(c)
 }
}
#[derive(Debug,Clone)]
struct Preview{revision:u32,sha:String,candidate:CostingConfig,before:CostSummaryReport,after:CostSummaryReport}
#[derive(Debug,Clone,Default)]
pub(super) struct FeeEditor{draft:Option<Draft>,selected:Option<String>,preview:Option<Preview>,error:Option<String>,origin:Option<(u32,String)>}

fn signature<T:serde::Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).unwrap()).unwrap())}
fn fee_error_ui(ctx:&egui::Context,s:&str)->String{let t=crate::localize::tr_message(ctx,s);if t!=s{return t}crate::localize::tr_engine(ctx,s)}

impl EngCraftDesktopApp{
 /// Shared commercial guard: other unresolved business drafts and locked
 /// components prevent a project-wide valuation mutation.
 pub(super) fn valuation_guard(&self,own:&str)->Result<(),String>{
  if self.doc.entities.iter().any(|e|e.locked_by.is_some()){return Err("工程含锁定构件，不能确认项目级计价变更".into());}
  if self.collaboration_pending().iter().any(|r|*r!=own){return Err("请先确认或取消其他工作候选".into());}
  Ok(())
 }
 pub(crate) fn stage_fee_enabled(&mut self,id:&str,enabled:bool){
  if let Err(e)=self.valuation_guard(""){self.notify(e,true);return;}
  let mut c=self.doc.costing_config.clone();
  let Some(f)=c.fee_items.iter_mut().find(|f|f.id==id)else{self.notify("费用规则不存在",true);return;};
  if f.enabled==enabled{return;}
  f.enabled=enabled;self.begin_fee_edit(Some(c),Some(id.to_owned()));
 }
 pub(crate) fn fee_pending(&self)->bool{self.qto_cost_state.fee_editor.draft.is_some()}
 fn fee_signature(&self)->String{signature(&(&self.doc.project_id,&self.doc.entities,&self.doc.property_library,&self.doc.costing_config,&self.fx,&self.qto_cost_state.fee_editor.draft))}
 fn fee_preview_current(&self)->bool{self.qto_cost_state.fee_editor.preview.as_ref().is_some_and(|p|p.revision==self.doc.revision&&p.sha==self.fee_signature())}
 pub(super) fn begin_fee_edit(&mut self,candidate:Option<CostingConfig>,selected:Option<String>){
  if self.fee_pending(){self.notify("请先确认或取消当前费用规则草稿",true);self.sidebar.pages[8]=4;self.left_tab=LeftTab::PropertyMgr;return;}
  if self.price_basis_pending()||self.qto_rule_pending()||self.sketch_has_draft()||self.pending_sketch_edit()||self.unconfirmed_feature(){self.notify("请先确认或取消当前计量/模型预览",true);return;}
  if let Err(e)=self.valuation_guard(""){self.notify(e,true);return;}
  if self.active_module!=ModuleId::Costing{self.navigate(ModuleId::Costing);if self.active_module!=ModuleId::Costing{return;}}
  let config=candidate.unwrap_or_else(||self.doc.costing_config.clone());
  self.qto_cost_state.fee_editor=FeeEditor{selected:selected.or_else(||config.fee_items.first().map(|f|f.id.clone())),draft:Some(Draft::from_config(config)),preview:None,error:None,origin:Some((self.doc.revision,signature(&self.doc.costing_config)))};
  self.sidebar.pages[8]=4;self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;self.drawer_open=false;
 }
 pub(crate) fn stage_quick_fee(&mut self,code:&str,name:&str,category:&str,pct:Decimal){
  if pct<Decimal::ZERO||pct>dec!(100){self.notify("费率必须在 0% – 100% 之间",true);return}
  if self.fee_pending(){self.notify("请先确认或取消当前费用规则草稿",true);self.sidebar.pages[8]=4;return;}
  let mut c=self.doc.costing_config.clone();let id=format!("fee-{}",Uuid::new_v4());c.fee_items.push(CostFeeItem{id:id.clone(),code:code.into(),name:name.into(),category:category.into(),basis:FeeBasis::PercentOfDirect,value:pct,enabled:true});
  self.begin_fee_edit(Some(c),Some(id));
 }
 fn preview_fees(&mut self)->Result<(),String>{
  if self.price_basis_pending()||self.qto_rule_pending()||self.sketch_has_draft()||self.pending_sketch_edit()||self.unconfirmed_feature(){return Err("请先确认或取消当前计量/模型预览".into());}
  self.valuation_guard("费用规则草稿")?;
  if self.qto_cost_state.fee_editor.origin.as_ref()!=Some(&(self.doc.revision,signature(&self.doc.costing_config))){return Err("费用规则草稿已过期；取消后重新编辑".into());}
  let d=self.qto_cost_state.fee_editor.draft.as_ref().ok_or("没有费用规则草稿")?;
  let candidate=d.checked_config()?;
  if candidate.standard_pack_id!=self.doc.costing_config.standard_pack_id||candidate.display_currency!=self.doc.costing_config.display_currency{return Err("计价标准或币种已切换；取消旧费用草稿后重新编辑".into());}
  if signature(&candidate)==signature(&self.doc.costing_config){return Err("费用规则没有变化".into());}
  let q=eng_qto::run_qto_with_policy(&self.doc.entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());
  let before=eng_costing::evaluate_costing(&q,&self.doc.property_library,&self.doc.costing_config,&self.fx);
  let days=candidate.billing_days(&q);
  let after=eng_costing::evaluate_costing(&q,&self.doc.property_library,&candidate,&self.fx);
  let basis=candidate.effective_pricing_basis();
  basis.validate()?;
  if candidate.display_currency!=Currency::USD&&candidate.fee_items.iter().any(|f|f.enabled&&matches!(f.basis,FeeBasis::FixedAmount|FeeBasis::PerScheduleDay))&&!basis.fx_confirmed{return Err("项目计价汇率缺失、无效或未确认；先复核计价依据".into());}
  let rates=basis.fx_rates.as_ref().unwrap_or(&self.fx);
  eng_costing::fees::evaluate(&candidate,after.direct_cost_total,days,rates)?;
  if after.pricing_issues.iter().any(|e|e.contains("FX unavailable")||e.contains("invalid project FX basis")||e.contains("missing exchange rate")||e.contains("invalid exchange rate")||e.contains("Unconfirmed FX")){
   return Err("项目计价汇率缺失、无效或未确认；先复核计价依据".into());
  }
  if before.direct_cost_total!=after.direct_cost_total{return Err("费用规则预览不得改变直接工程量或单价".into());}
  self.qto_cost_state.fee_editor.preview=Some(Preview{revision:self.doc.revision,sha:self.fee_signature(),candidate,before,after});Ok(())
 }
 fn commit_fees(&mut self)->Result<(),String>{
  self.valuation_guard("费用规则草稿")?;
  if !self.fee_preview_current(){return Err("费用候选已过期；重新预览".into());}
  if self.doc.cost_audit.len()>=4096||self.doc.revision==u32::MAX{return Err("费用审计/修订达到容量上限，旧记录保留".into());}
  let p=self.qto_cost_state.fee_editor.preview.clone().unwrap();let reason=self.qto_cost_state.fee_editor.draft.as_ref().unwrap().evidence.trim().to_owned();
  let q=eng_qto::run_qto_with_policy(&self.doc.entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());let actual=eng_costing::evaluate_costing(&q,&self.doc.property_library,&p.candidate,&self.fx);
  if signature(&actual)!=signature(&p.after){return Err("费用候选结果已变化；重新预览".into());}
  let before=self.doc.costing_config.clone();let rev=self.doc.revision;self.doc.costing_config=p.candidate.clone();self.recompute_all();
  for i in [8,9,10]{if self.doc.workflow.steps[i]==eng_bundle::StepStatus::Done{self.doc.workflow.steps[i]=eng_bundle::StepStatus::Pending;self.doc.workflow.needs_review[i]=true;}}
  self.doc.cost_audit.push(serde_json::json!({"id":Uuid::new_v4(),"operation":"fee_rule_commit","revision_before":rev,"revision_after":self.doc.revision,"input_sha256":p.sha,"project_evidence":reason,"before_config":before,"after_config":p.candidate,"direct_total":p.after.direct_cost_total,"before_fee_lines":p.before.fee_lines,"after_fee_lines":p.after.fee_lines,"before_non_tax":p.before.indirect_and_fees_total,"after_non_tax":p.after.indirect_and_fees_total,"before_tax":p.before.tax_total,"after_tax":p.after.tax_total,"before_total":p.before.grand_total_incl_tax,"after_total":p.after.grand_total_incl_tax,"candidate_pricing_issues":p.after.pricing_issues}));
  self.qto_cost_state.fee_editor=FeeEditor::default();self.drawer_open=true;self.drawer_mode=DrawerMode::Costing;self.notify("费用规则已确认并记录审计",false);Ok(())
 }
 #[cfg(test)]
 pub(super) fn fee_test_evidence(&mut self,s:&str){self.qto_cost_state.fee_editor.draft.as_mut().unwrap().evidence=s.into();}
 pub(super) fn fee_rule_panel(&mut self,ui:&mut Ui){
  ui.small(crate::localize::tr(ui.ctx(),"示例费率不是法定税率；按项目依据确认。"));
  if !self.fee_pending(){
   if crate::icons::action_button(ui,crate::icons::SwIcon::RuleBolt,"编辑费用规则",true,false).clicked(){self.begin_fee_edit(None,None);}
   ui.label(crate::localize::tr_message(ui.ctx(),format!("费用审计 {} 条",self.doc.cost_audit.len())));
   if let Some(last)=self.doc.cost_audit.iter().rev().find(|r|r.get("operation").and_then(|v|v.as_str())==Some("fee_rule_commit")){
    ui.small(last.get("project_evidence").and_then(|v|v.as_str()).unwrap_or(""));
    let restore=last.get("before_config").cloned().and_then(|v|serde_json::from_value::<CostingConfig>(v).ok());
    if let Some(old)=restore{if crate::icons::action_button(ui,crate::icons::SwIcon::Reopen,"恢复上一版费用规则",true,false).clicked(){let mut c=self.doc.costing_config.clone();c.fee_items=old.fee_items;c.follow_schedule=old.follow_schedule;c.schedule_duration_days=old.schedule_duration_days;self.begin_fee_edit(Some(c),None);}}
    if crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"导出费用审计 JSON",true,false).clicked(){if let Ok(bytes)=serde_json::to_vec_pretty(&self.doc.cost_audit){self.save_export_file("cost_fee_audit.json",&bytes);}}
   }
   return
  }
  let mut add=false;let mut load=false;let mut delete=false;let mut shift=0i32;let mut preview=false;let mut confirm=false;let mut cancel=false;
  {
   let u=&mut self.qto_cost_state.fee_editor;let d=u.draft.as_mut().unwrap();
   ui.horizontal_wrapped(|ui|{
    add=crate::icons::action_button(ui,crate::icons::SwIcon::InsertComponent,"新增规则",true,false).clicked();
    load=crate::icons::action_button(ui,crate::icons::SwIcon::OpenFolder,"载入示例费率",true,false).clicked();
   });
   let current=u.selected.as_ref().and_then(|id|d.config.fee_items.iter().find(|f|&f.id==id)).map(|f|f.name.as_str()).unwrap_or("—");
   egui::ComboBox::from_id_salt("fee-edit-select").width(ui.available_width()-12.).selected_text(current).show_ui(ui,|ui|{
    for f in &d.config.fee_items{ui.selectable_value(&mut u.selected,Some(f.id.clone()),format!("{} · {}",if f.enabled{"✓"}else{"○"},f.name));}
   });
   if let Some(id)=u.selected.clone(){
    let candidates=d.config.fee_items.iter().filter(|f|f.id!=id).map(|f|(f.id.clone(),f.name.clone(),f.enabled)).collect::<Vec<_>>();
    if let Some(i)=d.config.fee_items.iter().position(|f|f.id==id){
     let f=&mut d.config.fee_items[i];ui.checkbox(&mut f.enabled,crate::localize::tr(ui.ctx(),"启用规则"));
     ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"代码"));ui.add(egui::TextEdit::singleline(&mut f.code).char_limit(64).desired_width(140.));});
     ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"名称"));ui.add(egui::TextEdit::singleline(&mut f.name).char_limit(120).desired_width(140.));});
     ui.horizontal(|ui|{
      let tax=f.category=="Tax";
      if ui.selectable_label(!tax,crate::localize::tr(ui.ctx(),"非税费用")).clicked()&&tax{f.category="Custom".into();}
      if ui.selectable_label(tax,crate::localize::tr(ui.ctx(),"税费")).clicked(){f.category="Tax".into();}
     });
     let caption=|b:&FeeBasis|match b{FeeBasis::PercentOfDirect=>"直接费比例",FeeBasis::PercentOfSubtotal=>"非税小计比例",FeeBasis::PercentOfSelected{..}=>"指定基数比例",FeeBasis::FixedAmount=>"固定金额 USD",FeeBasis::PerScheduleDay=>"每日金额 USD"};
     egui::ComboBox::from_id_salt("fee-basis-select").selected_text(crate::localize::tr(ui.ctx(),caption(&f.basis))).show_ui(ui,|ui|{
      for basis in [FeeBasis::PercentOfDirect,FeeBasis::PercentOfSubtotal,FeeBasis::PercentOfSelected{include_direct:true,fee_ids:vec![]},FeeBasis::FixedAmount,FeeBasis::PerScheduleDay]{
       if ui.selectable_label(std::mem::discriminant(&f.basis)==std::mem::discriminant(&basis),crate::localize::tr(ui.ctx(),caption(&basis))).clicked(){if std::mem::discriminant(&f.basis)!=std::mem::discriminant(&basis){f.basis=basis;}}
      }
     });
     ui.horizontal(|ui|{ui.label(if matches!(f.basis,FeeBasis::FixedAmount|FeeBasis::PerScheduleDay){"USD"}else{"%"});ui.add(egui::TextEdit::singleline(d.values.entry(id.clone()).or_default()).desired_width(100.));});
     if let FeeBasis::PercentOfSelected{include_direct,fee_ids}=&mut f.basis{
      ui.checkbox(include_direct,crate::localize::tr(ui.ctx(),"包含直接工程费"));
      egui::CollapsingHeader::new(crate::localize::tr(ui.ctx(),"指定费用基数")).id_salt("fee-specific-deps").default_open(true).show(ui,|ui|{
       egui::ScrollArea::vertical().id_salt("fee-dependency-scroll").max_height(90.).show(ui,|ui|for (id,name,enabled) in &candidates{
        let mut on=fee_ids.contains(id);if ui.add_enabled(*enabled||on,egui::Checkbox::new(&mut on,name)).changed(){if on&&!fee_ids.contains(id){fee_ids.push(id.clone());}else if !on{fee_ids.retain(|v|v!=id);}}
       });
      });
     }
     ui.horizontal(|ui|{
      if crate::icons::action_button_target(ui,SwIcon::Up,"费用规则上移",&f.name,"↑",i>0,false).clicked(){shift=-1;}
      if crate::icons::action_button_target(ui,SwIcon::Down,"费用规则下移",&f.name,"↓",i+1<candidates.len()+1,false).clicked(){shift=1;}
      delete=crate::icons::action_button(ui,crate::icons::SwIcon::Trash,"移除规则",true,false).clicked();
     });
     ui.small(crate::localize::tr_message(ui.ctx(),format!("规则 {} · {}/{}",f.id.chars().take(12).collect::<String>(),i+1,candidates.len()+1))).on_hover_text(&f.id);
    }
   }
   ui.separator();ui.checkbox(&mut d.config.follow_schedule,crate::localize::tr(ui.ctx(),"按旧构件时段计费"));
   if !d.config.follow_schedule{ui.add(egui::DragValue::new(&mut d.config.schedule_duration_days).range(1..=36500).prefix(format!("{} ",crate::localize::tr(ui.ctx(),"固定计费天数"))));}
   ui.label(crate::localize::tr(ui.ctx(),"项目费用依据"));ui.add(egui::TextEdit::multiline(&mut d.evidence).desired_rows(2).char_limit(500));
   ui.horizontal_wrapped(|ui|{preview=crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"预览费用规则",true,false).clicked();cancel=crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消费用草稿",true,false).clicked();});
   if let Some(e)=&u.error{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"费用规则未通过")).on_hover_text(fee_error_ui(ui.ctx(),e));ui.collapsing(crate::localize::tr(ui.ctx(),"错误详情"),|ui|{ui.label(fee_error_ui(ui.ctx(),e));});}
  }
  if cancel{self.qto_cost_state.fee_editor=FeeEditor::default();return;}
  if add||load||delete||shift!=0{
   let u=&mut self.qto_cost_state.fee_editor;let d=u.draft.as_mut().unwrap();
   if load{let c=CostingConfig::for_standard(&d.config.standard_pack_id,d.config.display_currency,d.config.schedule_duration_days);d.config.fee_items=c.fee_items;d.values=d.config.fee_items.iter().map(|f|(f.id.clone(),f.value.to_string())).collect();u.selected=d.config.fee_items.first().map(|f|f.id.clone());}
   if add&&d.config.fee_items.len()<256{let id=format!("fee-{}",Uuid::new_v4());d.config.fee_items.push(CostFeeItem{id:id.clone(),code:format!("CUSTOM-{:04}",d.config.fee_items.len()+1),name:"Custom fee".into(),category:"Custom".into(),basis:FeeBasis::PercentOfDirect,value:Decimal::ZERO,enabled:false});d.values.insert(id.clone(),"0".into());u.selected=Some(id);}
   if let Some(id)=u.selected.clone(){if let Some(i)=d.config.fee_items.iter().position(|f|f.id==id){if delete{d.config.fee_items.remove(i);d.values.remove(&id);u.selected=d.config.fee_items.first().map(|f|f.id.clone());}else if shift!=0{let j=(i as i32+shift).clamp(0,d.config.fee_items.len()as i32-1)as usize;d.config.fee_items.swap(i,j);}}}
  }
  if preview{self.qto_cost_state.fee_editor.preview=None;let r=self.preview_fees();self.qto_cost_state.fee_editor.error=r.err();}
  if let Some(p)=self.qto_cost_state.fee_editor.preview.clone(){
   let current=self.fee_preview_current();Self::group_box(ui,crate::localize::tr(ui.ctx(),"费用候选 · 未确认"),|ui|{
    ui.small(crate::localize::tr_message(ui.ctx(),format!("直接费 {} 不变",p.after.direct_cost_total)));
    ui.label(crate::localize::tr_message(ui.ctx(),format!("非税费用 {} → {}",p.before.indirect_and_fees_total,p.after.indirect_and_fees_total)));
    ui.label(crate::localize::tr_message(ui.ctx(),format!("税费 {} → {}",p.before.tax_total,p.after.tax_total)));
    ui.strong(format!("{} → {} {}",p.before.grand_total_incl_tax,p.after.grand_total_incl_tax,p.after.currency.code()));
    if !p.after.pricing_issues.is_empty(){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("仍有 {} 项计价待核",p.after.pricing_issues.len())));}
    if !current{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"候选已过期"));}
    confirm=crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"确认费用规则",current,false).clicked();
    for f in &p.after.fee_lines{egui::CollapsingHeader::new(&f.name).id_salt(&f.id).default_open(f.category=="Tax").show(ui,|ui|{ui.label(fee_error_ui(ui.ctx(),&f.basis_label));if let Some(base)=f.base_amount{ui.label(crate::localize::tr_message(ui.ctx(),if f.billing_days.is_some(){format!("每日费率 {} {}",base,p.after.currency.code())}else{format!("计费基数 {} {}",base,p.after.currency.code())}));}ui.strong(format!("{} {}",f.amount,p.after.currency.code()));if !f.dependency_ids.is_empty(){ui.small(f.dependency_ids.join(", "));}});}
   });
  }
  if confirm{let r=self.commit_fees();self.qto_cost_state.fee_editor.error=r.err();}
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::compact_ui_tests::{capture,click};
 fn fee(id:&str,cat:&str,basis:FeeBasis,v:Decimal)->CostFeeItem{CostFeeItem{id:id.into(),code:id.into(),name:id.into(),category:cat.into(),basis,value:v,enabled:true}}
 fn fixture()->EngCraftDesktopApp{
  let mut a=EngCraftDesktopApp::blank();assert!(a.doc.costing_config.fee_items.iter().all(|f|!f.enabled));assert_eq!(a.cost.grand_total_incl_tax,Decimal::ZERO);
  let seed=seed::build_seed_project();let mut e=seed.entities.iter().find(|e|e.category==EntityCategory::BimWall).unwrap().clone();
  e.id=Uuid::new_v4();e.name="验收构件".into();e.dims=ExactDimension3D::from_mm(1000,1000,1000);e.origin=FixedPoint3D::ORIGIN;e.cylinder=None;e.openings.clear();e.param_bindings=Default::default();e.property_overrides.clear();
  let mut mat=seed.property_library.get("mat-concrete-c35").unwrap().clone();mat.id="synthetic-fee".into();mat.physical.density_kg_m3=dec!(2000);mat.cost.unit="m3".into();mat.cost.currency=Currency::USD;mat.cost.labor_rate=Decimal::ZERO;mat.cost.material_rate=dec!(100);mat.cost.plant_rate=Decimal::ZERO;mat.cost.subcontract_rate=Decimal::ZERO;mat.cost.wastage_pct=Decimal::ZERO;mat.carbon.embodied_carbon_kgco2e_per_unit=dec!(50);
  e.property_id=Some(mat.id.clone());a.doc.property_library.profiles.insert(mat.id.clone(),mat);
  if let TagClassification::Classified{ref mut cbs,..}=e.classification{cbs.unit="m3".into();cbs.composite_recipe=None;}
  a.doc.entities=vec![e];let cfg=&mut a.doc.costing_config;cfg.follow_schedule=false;cfg.schedule_duration_days=10;
  cfg.fee_items=vec![fee("fixed","Custom",FeeBasis::FixedAmount,dec!(20)),fee("days","Custom",FeeBasis::PerScheduleDay,dec!(10)),fee("pct","Custom",FeeBasis::PercentOfDirect,dec!(5)),fee("tax","Tax",FeeBasis::PercentOfSubtotal,dec!(10))];
  a.recompute_all();a.switch_module(ModuleId::Costing);a
 }
 #[test]
 fn actual_fee_preview_commit_tax_basis_and_audited_restore(){
  let mut a=fixture();assert_eq!(a.cost.direct_cost_total,dec!(100));assert_eq!(a.cost.grand_total_incl_tax,dec!(247.50));assert_eq!(a.cost.tax_total,dec!(22.50));let original=a.doc.entities.clone();let rev=a.doc.revision;
  a.ui_lang=UiLang::EnUs;click(&mut a,"Rates & export");a.qto_cost_state.new_fee_name="验收追加费用".into();a.qto_cost_state.new_fee_pct="10".into();click(&mut a,"+ Add");
  assert!(a.fee_pending());assert_eq!(a.doc.costing_config.fee_items.len(),4);assert_eq!(a.cost.grand_total_incl_tax,dec!(247.50));
  click(&mut a,"Preview fee rules");assert!(a.qto_cost_state.fee_editor.error.is_some());assert_eq!(a.doc.revision,rev);
  a.fee_test_evidence("合成验收依据：追加直接费10%，项目假设税10%，非法律税率");click(&mut a,"Preview fee rules");
  let p=a.qto_cost_state.fee_editor.preview.as_ref().unwrap();assert_eq!(p.after.tax_total,dec!(23.50));assert_eq!(p.after.grand_total_incl_tax,dec!(258.50));assert_eq!(p.after.fee_lines.iter().find(|l|l.id=="tax").unwrap().base_amount,Some(dec!(235)));
  assert_eq!(a.doc.entities,original);assert_eq!(a.doc.revision,rev);capture(&mut a,"09A_en_tax_preview");a.ui_lang=UiLang::ZhCn;capture(&mut a,"09A_zh_tax_preview");a.ui_lang=UiLang::EnUs;
  click(&mut a,"Confirm fee rules");assert_eq!(a.doc.revision,rev+1);assert_eq!(a.cost.grand_total_incl_tax,dec!(258.50));assert_eq!(a.doc.cost_audit.len(),1);assert_eq!(a.doc.entities,original);assert!(a.project_csv().contains("charging basis=235"));
  let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);assert_eq!(b.cost.grand_total_incl_tax,dec!(258.50));assert_eq!(b.doc.cost_audit.len(),1);b.switch_module(ModuleId::Costing);b.ui_lang=UiLang::EnUs;click(&mut b,"Fee rules");click(&mut b,"Restore previous fee rules");b.fee_test_evidence("验收恢复前序费用依据");click(&mut b,"Preview fee rules");assert_eq!(b.qto_cost_state.fee_editor.preview.as_ref().unwrap().after.grand_total_incl_tax,dec!(247.50));capture(&mut b,"09A_en_restore");click(&mut b,"Confirm fee rules");assert_eq!(b.cost.grand_total_incl_tax,dec!(247.50));assert_eq!(b.doc.cost_audit.len(),2);
 }
 #[test]
 fn actual_selected_tax_base_cycle_and_stale_preview_refusal(){
  let mut a=fixture();let rev=a.doc.revision;let old=signature(&a.doc.costing_config);a.ui_lang=UiLang::ZhCn;
  click(&mut a,"费用规则");click(&mut a,"编辑费用规则");
  let d=a.qto_cost_state.fee_editor.draft.as_mut().unwrap();d.config.fee_items=vec![fee("other","Custom",FeeBasis::FixedAmount,dec!(20)),fee("included","Custom",FeeBasis::FixedAmount,dec!(5)),fee("taxA","Tax",FeeBasis::PercentOfSelected{include_direct:true,fee_ids:vec!["included".into()]},dec!(10)),fee("taxB","Tax",FeeBasis::PercentOfSelected{include_direct:false,fee_ids:vec!["taxA".into()]},dec!(5))];d.values=d.config.fee_items.iter().map(|f|(f.id.clone(),f.value.to_string())).collect();d.evidence="合成税基选择验收".into();a.qto_cost_state.fee_editor.selected=Some("taxA".into());
  click(&mut a,"预览费用规则");let p=a.qto_cost_state.fee_editor.preview.as_ref().unwrap();assert_eq!(p.after.tax_total,dec!(11.03));assert_eq!(p.after.grand_total_incl_tax,dec!(136.03));capture(&mut a,"09A_zh_selected_basis");
  a.qto_cost_state.fee_editor.draft.as_mut().unwrap().values.insert("taxA".into(),"9".into());assert!(a.commit_fees().is_err());assert_eq!(signature(&a.doc.costing_config),old);assert_eq!(a.doc.revision,rev);
  let d=a.qto_cost_state.fee_editor.draft.as_mut().unwrap();d.config.fee_items[2].basis=FeeBasis::PercentOfSelected{include_direct:true,fee_ids:vec!["taxB".into()]};
  click(&mut a,"预览费用规则");assert!(a.qto_cost_state.fee_editor.error.as_ref().unwrap().contains("cycle"));assert!(a.qto_cost_state.fee_editor.preview.is_none());assert_eq!(a.doc.revision,rev);click(&mut a,"错误详情");capture(&mut a,"09A_zh_cycle_rejected");
  assert_eq!(signature(&a.doc.costing_config),old);assert!(a.doc.cost_audit.is_empty());
  click(&mut a,"取消费用草稿");assert!(!a.fee_pending());
  // Invalid persisted config is clearly incomplete and fees are not partially applied.
  a.doc.costing_config.fee_items=vec![fee("cycle","Tax",FeeBasis::PercentOfSelected{include_direct:true,fee_ids:vec!["cycle".into()]},dec!(5))];a.recompute_all();assert!(a.cost.fee_lines.is_empty());assert!(a.cost.pricing_issues.iter().any(|e|e.contains("cycle")));assert_eq!(a.cost.direct_cost_total,dec!(100));
 }
 #[test]
 fn standard_switch_preserves_project_fee_rules(){
  let mut a=fixture();let before=a.doc.costing_config.fee_items.clone();a.doc.costing_config.switch_standard("cn-gb50500");assert_eq!(a.doc.costing_config.fee_items,before);
 }
 #[test]
 fn r02_legacy_fee_checkbox_preview_cancel_confirm_freeze_and_lock(){
  let mut a=fixture();let rev=a.doc.revision;let old=signature(&a.doc.costing_config);let geometry=a.doc.entities.clone();
  // Actual formal baseline + frozen VO evidence, to check that a future
  // costing edit cannot overwrite historical commercial information.
  a.preview_vo_baseline();a.confirm_test_vo_baseline();a.calculate_vo_preview();a.freeze_vo_estimate().unwrap();
  let archived=a.doc.vo_records.clone();let baseline=signature(&a.doc.vo_baseline);
  a.switch_module(ModuleId::Costing);a.ui_lang=UiLang::EnUs;click(&mut a,"Rates & export");
  click(&mut a,"fixed · 20 USD");
  assert!(a.fee_pending());assert_eq!(a.sidebar.pages[8],4);assert_eq!(signature(&a.doc.costing_config),old);assert_eq!(a.doc.revision,rev);assert_eq!(a.cost.grand_total_incl_tax,dec!(247.50));
  a.fee_test_evidence("R02 synthetic disable fixed fee");
  click(&mut a,"Preview fee rules");assert_eq!(a.qto_cost_state.fee_editor.preview.as_ref().unwrap().after.grand_total_incl_tax,dec!(225.50));
  capture(&mut a,"R02_en_fee_checkbox_preview");
  click(&mut a,"Cancel fee draft");assert!(!a.fee_pending());assert!(a.doc.cost_audit.is_empty());assert_eq!(a.doc.revision,rev);
  click(&mut a,"Rates & export");click(&mut a,"fixed · 20 USD");a.fee_test_evidence("R02 synthetic disable fixed fee");click(&mut a,"Preview fee rules");
  // A concurrent lock after preview rejects confirmation; the candidate can be cancelled.
  a.doc.entities[0].locked_by=Some("Reviewer".into());assert!(a.commit_fees().is_err());assert!(a.doc.cost_audit.is_empty());assert_eq!(signature(&a.doc.costing_config),old);
  a.doc.entities[0].locked_by=None;click(&mut a,"Cancel fee draft");
  click(&mut a,"Rates & export");click(&mut a,"fixed · 20 USD");a.fee_test_evidence("R02 final fee confirmation");
  click(&mut a,"Preview fee rules");click(&mut a,"Confirm fee rules");
  assert_eq!(a.cost.grand_total_incl_tax,dec!(225.50));assert_eq!(a.doc.revision,rev+1);assert!(!a.doc.costing_config.fee_items[0].enabled);assert_eq!(a.cost.direct_cost_total,dec!(100));assert_eq!(a.doc.entities,geometry);assert_eq!(a.doc.cost_audit.len(),1);
  assert_eq!(a.doc.vo_records,archived);assert_eq!(signature(&a.doc.vo_baseline),baseline);assert!(a.vo_completion_check().is_err());
  a.ui_lang=UiLang::ZhCn;click(&mut a,"费率与导出");capture(&mut a,"R02_zh_fee_checkbox_committed");
  let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);
  assert_eq!(b.doc.cost_audit,a.doc.cost_audit);assert_eq!(b.doc.vo_records,archived);assert_eq!(b.cost.grand_total_incl_tax,dec!(225.50));
 }
 #[test]
 fn r02_fee_draft_refuses_stale_origin_pending_and_invalid_fx(){
  let mut separate=fixture();separate.preview_vo_baseline();assert!(separate.vo_has_pending());
  separate.stage_quick_fee("Test","Synthetic","Custom",dec!(5));assert!(!separate.fee_pending());assert!(separate.vo_has_pending());assert_eq!(separate.active_module,ModuleId::Phase4Vo);
  separate.stage_cost_standard("cn-gb50500");assert!(!separate.price_basis_pending());assert!(separate.vo_has_pending());
  let mut a=fixture();let cfg=signature(&a.doc.costing_config);
  click(&mut a,"费率与导出");click(&mut a,"fixed · 20 USD");a.fee_test_evidence("R02 stale original");
  a.doc.revision+=1;assert!(a.preview_fees().unwrap_err().contains("过期"));assert_eq!(signature(&a.doc.costing_config),cfg);click(&mut a,"取消费用草稿");
  a.doc.entities[0].locked_by=Some("Reviewer".into());click(&mut a,"费率与导出");click(&mut a,"fixed · 20 USD");assert!(!a.fee_pending());a.doc.entities[0].locked_by=None;
  // Legacy display currency and unconfirmed FX may show an incomplete estimate,
  // but must not be used as approved fee evidence.
  a.doc.costing_config.display_currency=Currency::EUR;a.refresh_document();click(&mut a,"费率与导出");click(&mut a,"fixed · 20 USD");a.fee_test_evidence("R02 invalid FX");
  assert!(a.preview_fees().is_err());assert!(a.doc.cost_audit.is_empty());click(&mut a,"取消费用草稿");
 }

}
