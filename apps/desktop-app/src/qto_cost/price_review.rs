//! Project-confirmed commercial adjustment and FX valuation reference.
//! The standard pack defines measurement coding, not market prices.
use super::*;
use eng_costing::{CostingConfig,CostSummaryReport,pricing::PricingBasis};
use std::collections::BTreeMap;

const CURRENCIES:[Currency;6]=[Currency::USD,Currency::EUR,Currency::GBP,Currency::CNY,Currency::SAR,Currency::AED];
#[derive(Debug,Clone,serde::Serialize)]
struct Draft{factor:String,factor_evidence:String,fx_active:bool,fx_values:BTreeMap<Currency,String>,fx_reference:String,fx_date:String,reason:String}
impl Draft{
 fn from_basis(b:&PricingBasis,examples:&FxRates)->Self{
  let rates=b.fx_rates.as_ref().unwrap_or(examples);
  Self{factor:b.factor.to_string(),factor_evidence:if b.factor_confirmed{b.factor_reference.clone()}else{String::new()},fx_active:b.fx_confirmed,fx_values:CURRENCIES.into_iter().map(|c|(c,rates.per_usd.get(&c).map(|d|d.to_string()).unwrap_or_default())).collect(),fx_reference:b.fx_reference.clone(),fx_date:b.fx_date.clone(),reason:String::new()}
 }
 fn checked(&self)->Result<PricingBasis,String>{
  if self.reason.trim().is_empty()||self.reason.chars().count()>500{return Err("请填写1–500字项目计价依据变更原因".into());}
  let factor=Decimal::from_str_exact(self.factor.trim()).map_err(|_|"价格因子必须为精确十进制")?;
  let mut rates=BTreeMap::new();rates.insert(Currency::USD,Decimal::ONE);
  if self.fx_active{
   for c in CURRENCIES.into_iter().filter(|c|*c!=Currency::USD){
    let raw=self.fx_values.get(&c).map(String::as_str).unwrap_or("").trim();if raw.is_empty(){continue}
    rates.insert(c,Decimal::from_str_exact(raw).map_err(|_|format!("汇率 {} 必须为精确十进制",c.code()))?);
   }
  }
  let b=PricingBasis{factor,factor_reference:self.factor_evidence.trim().into(),factor_confirmed:true,fx_rates:self.fx_active.then_some(FxRates{per_usd:rates}),fx_reference:if self.fx_active{self.fx_reference.trim().into()}else{String::new()},fx_date:if self.fx_active{self.fx_date.trim().into()}else{String::new()},fx_confirmed:self.fx_active};
  b.validate()?;Ok(b)
 }
}
#[derive(Debug,Clone)]
struct Preview{revision:u32,sha:String,candidate:CostingConfig,before:CostSummaryReport,after:CostSummaryReport}
#[derive(Debug,Clone,serde::Serialize)]
struct Selection{pack:String,currency:Currency,original_config_sha:String,revision:u32}
#[derive(Debug,Clone,Default)]
pub(super) struct PriceEditor{draft:Option<Draft>,preview:Option<Preview>,error:Option<String>,selection:Option<Selection>,origin:Option<(u32,String)>}
fn sha<T:serde::Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).unwrap()).unwrap())}
fn shown(ctx:&egui::Context,s:&str)->String{let a=crate::localize::tr_message(ctx,s);if a!=s{a}else{crate::localize::tr_engine(ctx,s)}}

impl EngCraftDesktopApp{
 pub(crate) fn price_basis_pending(&self)->bool{self.qto_cost_state.price_editor.draft.is_some()}
 fn price_signature(&self)->String{sha(&(&self.doc.project_id,&self.doc.entities,&self.doc.property_library,&self.doc.costing_config,&self.fx,&self.qto_cost_state.price_editor.draft,&self.qto_cost_state.price_editor.selection))}
 fn price_current(&self)->bool{self.qto_cost_state.price_editor.preview.as_ref().is_some_and(|p|p.revision==self.doc.revision&&p.sha==self.price_signature())}
 pub(crate) fn stage_cost_standard(&mut self,pack:&str){
  self.stage_cost_selection(pack.to_owned(),self.doc.costing_config.display_currency);
 }
 pub(crate) fn stage_cost_currency(&mut self,currency:Currency){
  self.stage_cost_selection(self.doc.costing_config.standard_pack_id.clone(),currency);
 }
 fn stage_cost_selection(&mut self,pack:String,currency:Currency){
  if pack==self.doc.costing_config.standard_pack_id&&currency==self.doc.costing_config.display_currency{return;}
  if let Err(e)=self.valuation_guard(""){self.notify(e,true);return;}
  if !available_standard_packs().iter().any(|p|p.id==pack){self.notify("计价标准不存在",true);return;}
  if self.active_module!=ModuleId::Costing{self.navigate(ModuleId::Costing);if self.active_module!=ModuleId::Costing{return;}}
  let selection=Selection{pack,currency,original_config_sha:sha(&self.doc.costing_config),revision:self.doc.revision};
  self.qto_cost_state.price_editor=PriceEditor{draft:Some(Draft::from_basis(&self.doc.costing_config.effective_pricing_basis(),&self.fx)),preview:None,error:None,selection:Some(selection),origin:Some((self.doc.revision,sha(&self.doc.costing_config)))};
  self.sidebar.pages[8]=5;self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;self.drawer_open=false;
 }
 fn begin_price_basis(&mut self){
  if self.price_basis_pending(){return}
  if self.fee_pending()||self.qto_rule_pending()||self.sketch_has_draft()||self.unconfirmed_feature(){self.notify("请先确认或取消当前费用/计量/模型草稿",true);return}
  if let Err(e)=self.valuation_guard(""){self.notify(e,true);return;}
  self.qto_cost_state.price_editor=PriceEditor{draft:Some(Draft::from_basis(&self.doc.costing_config.effective_pricing_basis(),&self.fx)),preview:None,error:None,selection:None,origin:Some((self.doc.revision,sha(&self.doc.costing_config)))};
  self.sidebar.pages[8]=5;self.drawer_open=false;
 }
 fn preview_price_basis(&mut self)->Result<(),String>{
  if self.fee_pending()||self.qto_rule_pending()||self.sketch_has_draft()||self.unconfirmed_feature(){return Err("请先确认或取消当前费用/计量/模型草稿".into());}
  self.valuation_guard("计价依据草稿")?;
  if self.qto_cost_state.price_editor.origin.as_ref()!=Some(&(self.doc.revision,sha(&self.doc.costing_config))){return Err("计价依据草稿已过期；取消后重新编辑".into());}
  let d=self.qto_cost_state.price_editor.draft.as_ref().ok_or("没有计价依据草稿")?;
  let selection=self.qto_cost_state.price_editor.selection.as_ref();
  let mut candidate=self.doc.costing_config.clone();
  let confirmed_fx=if let Some(s)=selection{
   if s.revision!=self.doc.revision||s.original_config_sha!=sha(&self.doc.costing_config){return Err("计价依据候选已过期；重新选择标准或币种".into());}
   if d.reason.trim().is_empty()||d.reason.chars().count()>500{return Err("请填写1–500字项目计价依据变更原因".into());}
   candidate.switch_standard(&s.pack);candidate.display_currency=s.currency;
   let b=candidate.effective_pricing_basis();b.validate()?;
   if candidate.display_currency!=self.doc.costing_config.display_currency{
    if !b.fx_confirmed{return Err("项目计价汇率缺失、无效或未确认；先复核计价依据".into());}
    let rates=b.fx_rates.as_ref().ok_or("项目计价汇率缺失")?;
    eng_costing::pricing::checked_convert(Decimal::ONE,Currency::USD,candidate.display_currency,rates)?;
   }
   b.fx_confirmed
  }else{let b=d.checked()?;let confirmed=b.fx_confirmed;candidate.pricing_basis=Some(b);confirmed};
  if sha(&candidate)==sha(&self.doc.costing_config){return Err("计价依据无变化".into());}
  let q=eng_qto::run_qto_with_policy(&self.doc.entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());let before=eng_costing::evaluate_costing(&q,&self.doc.property_library,&self.doc.costing_config,&self.fx);let after=eng_costing::evaluate_costing(&q,&self.doc.property_library,&candidate,&self.fx);
  if confirmed_fx&&after.pricing_issues.iter().any(|e|e.contains("FX unavailable")||e.contains("invalid project FX basis")||e.contains("missing exchange rate")||e.contains("invalid exchange rate")){return Err("项目汇率表缺少当前计价所需币种或汇率无效；未提交".into());}
  if selection.is_some()&&after.pricing_issues.iter().any(|e|e.contains("Unconfirmed FX")||e.contains("FX unavailable")||e.contains("invalid project FX basis")||e.contains("missing exchange rate")||e.contains("invalid exchange rate")||e.contains("Fee rules invalid")){
   return Err("项目计价汇率缺失、无效或未确认；先复核计价依据".into());
  }
  self.qto_cost_state.price_editor.preview=Some(Preview{revision:self.doc.revision,sha:self.price_signature(),candidate,before,after});Ok(())
 }
 fn commit_price_basis(&mut self)->Result<(),String>{
  self.valuation_guard("计价依据草稿")?;
  if !self.price_current(){return Err("计价依据候选已过期；重新预览".into());}
  if self.doc.cost_audit.len()>=4096||self.doc.revision==u32::MAX{return Err("费用审计/修订达到容量上限，旧记录保留".into());}
  let p=self.qto_cost_state.price_editor.preview.clone().unwrap();let reason=self.qto_cost_state.price_editor.draft.as_ref().unwrap().reason.trim().to_owned();
  let q=eng_qto::run_qto_with_policy(&self.doc.entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());let actual=eng_costing::evaluate_costing(&q,&self.doc.property_library,&p.candidate,&self.fx);if sha(&actual)!=sha(&p.after){return Err("计价依据结果已变化；重新预览".into());}
  let old=self.doc.costing_config.clone();let rev=self.doc.revision;
  let before_rows=p.before.boq_lines.iter().map(|l|serde_json::json!({"line_id":l.line_id,"source_currency":l.source_currency,"source_composite_rate":l.source_composite_rate,"factor":l.project_rate_factor,"cross_rate":l.applied_cross_rate,"converted_rate":l.composite_unit_rate,"line_total":l.line_total})).collect::<Vec<_>>();
  let after_rows=p.after.boq_lines.iter().map(|l|serde_json::json!({"line_id":l.line_id,"source_currency":l.source_currency,"source_composite_rate":l.source_composite_rate,"factor":l.project_rate_factor,"cross_rate":l.applied_cross_rate,"converted_rate":l.composite_unit_rate,"line_total":l.line_total})).collect::<Vec<_>>();
  self.doc.costing_config=p.candidate.clone();self.recompute_all();for i in [8,9,10]{if self.doc.workflow.steps[i]==eng_bundle::StepStatus::Done{self.doc.workflow.steps[i]=eng_bundle::StepStatus::Pending;self.doc.workflow.needs_review[i]=true;}}
  let operation=if self.qto_cost_state.price_editor.selection.is_some(){"cost_standard_currency_commit"}else{"price_basis_commit"};
  self.doc.cost_audit.push(serde_json::json!({"id":Uuid::new_v4(),"operation":operation,"revision_before":rev,"revision_after":self.doc.revision,"input_sha256":p.sha,"project_evidence":reason,"before_config":old,"after_config":p.candidate,"before_direct_total":p.before.direct_cost_total,"after_direct_total":p.after.direct_cost_total,"before_total":p.before.grand_total_incl_tax,"after_total":p.after.grand_total_incl_tax,"before_rate_rows":before_rows,"after_rate_rows":after_rows,"before_fee_lines":p.before.fee_lines,"after_fee_lines":p.after.fee_lines,"before_tax":p.before.tax_total,"after_tax":p.after.tax_total,"candidate_pricing_issues":p.after.pricing_issues}));
  self.qto_cost_state.price_editor=PriceEditor::default();self.drawer_open=true;self.drawer_mode=DrawerMode::Costing;self.notify("计价依据已确认并记录审计",false);Ok(())
 }
 pub(super) fn price_basis_panel(&mut self,ui:&mut Ui){
  ui.small(crate::localize::tr(ui.ctx(),"标准只定义计价分类；价格因子和汇率按项目确认。"));
  if !self.price_basis_pending(){
   let b=self.doc.costing_config.effective_pricing_basis();
   ui.label(crate::localize::tr_message(ui.ctx(),format!("项目价格因子 {}",b.factor)));
   if b.factor!=Decimal::ONE&&!b.factor_confirmed{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"旧价格因子未核实"));}
   ui.small(if b.factor_reference.is_empty(){crate::localize::tr(ui.ctx(),"按材料原单价")}else{&b.factor_reference});
   ui.separator();ui.label(crate::localize::tr(ui.ctx(),if b.fx_confirmed{"项目汇率已确认"}else{"未确认汇率，仅作估算"}));
   if b.fx_confirmed{ui.small(&b.fx_reference);ui.small(&b.fx_date);}
   if crate::icons::action_button(ui,crate::icons::SwIcon::CurrencyFx,"编辑计价依据",true,false).clicked(){self.begin_price_basis();}
   if let Some(last)=self.doc.cost_audit.iter().rev().find(|r|r.get("operation").and_then(|v|v.as_str()) .is_some_and(|o|matches!(o,"price_basis_commit"|"cost_standard_currency_commit"))){ui.small(last.get("project_evidence").and_then(|v|v.as_str()).unwrap_or(""));if crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"导出费用审计 JSON",true,false).clicked(){if let Ok(bytes)=serde_json::to_vec_pretty(&self.doc.cost_audit){self.save_export_file("cost_fee_audit.json",&bytes);}}}
   return
  }
  let (mut preview,mut cancel,mut confirm)=(false,false,false);
  {
   let u=&mut self.qto_cost_state.price_editor;let d=u.draft.as_mut().unwrap();
   if let Some(s)=&u.selection{
    ui.small(crate::localize::tr(ui.ctx(),"标准或币种候选 · 保留项目费率与价格依据"));
    ui.label(format!("{} → {}",self.doc.costing_config.standard_pack_id,s.pack));
    ui.strong(format!("{} → {}",self.doc.costing_config.display_currency.code(),s.currency.code()));
   }else{
   ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"价格因子"));ui.add(egui::TextEdit::singleline(&mut d.factor).desired_width(95.));});
   ui.label(crate::localize::tr(ui.ctx(),"因子依据（1=不调整）"));ui.add(egui::TextEdit::multiline(&mut d.factor_evidence).desired_rows(2).char_limit(500));
   ui.separator();ui.checkbox(&mut d.fx_active,crate::localize::tr(ui.ctx(),"使用项目汇率表"));
   if d.fx_active{
    ui.small(crate::localize::tr(ui.ctx(),"每1 USD对应币种单位；USD=1。示例值须核实。"));
    egui::Grid::new("price-fx-rates").num_columns(2).striped(true).show(ui,|ui|{
     for c in CURRENCIES{ui.label(c.code());if c==Currency::USD{ui.label("1");}else{ui.add(egui::TextEdit::singleline(d.fx_values.entry(c).or_default()).desired_width(95.));}ui.end_row();}
    });
    ui.label(crate::localize::tr(ui.ctx(),"汇率来源"));ui.add(egui::TextEdit::multiline(&mut d.fx_reference).desired_rows(2).char_limit(500));
    ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"基准日期"));ui.add(egui::TextEdit::singleline(&mut d.fx_date).hint_text("YYYY-MM-DD").desired_width(100.).char_limit(10));});
   }else{ui.small(crate::localize::tr(ui.ctx(),"跨币种仍是未确认汇率估算。"));}
   }
   ui.label(crate::localize::tr(ui.ctx(),"计价依据变更原因"));ui.add(egui::TextEdit::multiline(&mut d.reason).desired_rows(2).char_limit(500));
   ui.horizontal_wrapped(|ui|{preview=crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"预览计价依据",true,false).clicked();cancel=crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消计价草稿",true,false).clicked();});
   if let Some(e)=&u.error{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"计价依据未通过")).on_hover_text(shown(ui.ctx(),e));ui.collapsing(crate::localize::tr(ui.ctx(),"错误详情"),|ui|{ui.label(shown(ui.ctx(),e));});}
  }
  if cancel{self.qto_cost_state.price_editor=PriceEditor::default();return}
  if preview{self.qto_cost_state.price_editor.preview=None;let r=self.preview_price_basis();self.qto_cost_state.price_editor.error=r.err();}
  if let Some(p)=self.qto_cost_state.price_editor.preview.clone(){let valid=self.price_current();Self::group_box(ui,crate::localize::tr(ui.ctx(),"计价依据候选 · 未确认"),|ui|{
   ui.label(format!("{}: {} {} → {} {}",crate::localize::tr(ui.ctx(),"直接工程费 BOQ"),p.before.direct_cost_total,p.before.currency.code(),p.after.direct_cost_total,p.after.currency.code()));
   ui.label(format!("{}: {} {} → {} {}",crate::localize::tr(ui.ctx(),"措施/管理/利润"),p.before.indirect_and_fees_total,p.before.currency.code(),p.after.indirect_and_fees_total,p.after.currency.code()));
   ui.label(format!("{}: {} {} → {} {}",crate::localize::tr(ui.ctx(),"税金 VAT/Tax"),p.before.tax_total,p.before.currency.code(),p.after.tax_total,p.after.currency.code()));
   ui.strong(format!("{} {} → {} {}",p.before.grand_total_incl_tax,p.before.currency.code(),p.after.grand_total_incl_tax,p.after.currency.code()));
   if !p.after.pricing_issues.is_empty(){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("仍有 {} 项计价待核",p.after.pricing_issues.len())));}
   if !valid{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"候选已过期"));}
   confirm=crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"确认计价依据",valid,false).clicked();
   for (i,l) in p.after.boq_lines.iter().take(5).enumerate(){egui::CollapsingHeader::new(&l.entity_name).id_salt(&l.line_id).default_open(i==0).show(ui,|ui|{
     ui.label(crate::localize::tr_message(ui.ctx(),format!("原单价 {} {} / {}",l.source_composite_rate.unwrap_or_default(),l.source_currency.unwrap_or(p.after.currency).code(),l.unit)));
     ui.small(crate::localize::tr_message(ui.ctx(),format!("因子 {} · 汇率 {}",l.project_rate_factor.unwrap_or(Decimal::ONE),l.applied_cross_rate.unwrap_or(Decimal::ONE))));
     ui.strong(format!("{} {}/{}",l.composite_unit_rate,p.after.currency.code(),l.unit));
   });}
  });}
  if confirm{let r=self.commit_price_basis();self.qto_cost_state.price_editor.error=r.err();}
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::compact_ui_tests::{capture,click};
 fn csv_widths(s:&str)->Vec<usize>{
  let mut out=Vec::new();let mut quoted=false;let mut width=1;let mut it=s.chars().peekable();
  while let Some(c)=it.next(){match c{'"' if quoted&&it.peek()==Some(&'"')=>{it.next();},'"'=>quoted=!quoted,',' if !quoted=>width+=1,'\n' if !quoted=>{out.push(width);width=1;},_=>{}}}assert!(!quoted);out
 }
 fn fixture()->EngCraftDesktopApp{
  let mut a=EngCraftDesktopApp::blank();let src=seed::build_seed_project();let mut e=src.entities.iter().find(|e|e.category==EntityCategory::BimWall).unwrap().clone();
  e.id=Uuid::new_v4();e.name="验收欧元材料构件".into();e.dims=ExactDimension3D::from_mm(1000,1000,1000);e.origin=FixedPoint3D::ORIGIN;e.cylinder=None;e.openings.clear();e.param_bindings=Default::default();e.property_overrides.clear();
  let mut m=src.property_library.get("mat-concrete-c35").unwrap().clone();m.id="synthetic-fx".into();m.physical.density_kg_m3=dec!(2000);m.cost.unit="m3".into();m.cost.currency=Currency::EUR;m.cost.labor_rate=Decimal::ZERO;m.cost.material_rate=dec!(100);m.cost.plant_rate=Decimal::ZERO;m.cost.subcontract_rate=Decimal::ZERO;m.cost.wastage_pct=Decimal::ZERO;m.carbon.embodied_carbon_kgco2e_per_unit=dec!(50);m.custom.insert("engos.source.reference".into(),"合成验收材料 EUR100/m³；碳估算50kgCO2e/m³，非供应商实际报价".into());e.property_id=Some(m.id.clone());a.doc.property_library.profiles.insert(m.id.clone(),m);
  if let TagClassification::Classified{ref mut cbs,..}=e.classification{cbs.unit="m3".into();cbs.composite_recipe=None;}
  a.doc.entities=vec![e];a.doc.costing_config.display_currency=Currency::USD;a.doc.costing_config.fee_items=vec![CostFeeItem{id:"fixed".into(),code:"F".into(),name:"固定合成费用".into(),category:"Custom".into(),basis:FeeBasis::FixedAmount,value:dec!(20),enabled:true},CostFeeItem{id:"tax".into(),code:"T".into(),name:"合成项目假设税".into(),category:"Tax".into(),basis:FeeBasis::PercentOfSubtotal,value:dec!(10),enabled:true}];
  a.recompute_all();a.switch_module(ModuleId::Costing);a
 }
 fn input(a:&mut EngCraftDesktopApp){
  let d=a.qto_cost_state.price_editor.draft.as_mut().unwrap();d.factor="1.2".into();d.factor_evidence="合成项目价格调整1.2；非市场指数".into();d.fx_reference="合成验收：每USD=0.8EUR，非实时汇率".into();d.fx_date="2026-12-29".into();d.reason="合成计价证据及汇率确认 A-17".into();
  for c in CURRENCIES{if c!=Currency::USD{d.fx_values.insert(c,String::new());}}d.fx_values.insert(Currency::EUR,"0.8".into());d.fx_active=true;
 }
 #[test]
 fn actual_fx_factor_preview_evidence_persistence_currency_and_standard(){
  let mut a=fixture();assert_eq!(a.cost.direct_cost_total,dec!(108.70));assert_eq!(a.cost.grand_total_incl_tax,dec!(141.57));assert!(a.cost.pricing_issues.iter().any(|e|e.contains("Unconfirmed FX")));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.050));let original=a.doc.entities.clone();let profiles=sha(&a.doc.property_library);let rev=a.doc.revision;
  a.ui_lang=UiLang::EnUs;click(&mut a,"Pricing basis");click(&mut a,"Edit pricing basis");click(&mut a,"Use project FX table");input(&mut a);
  click(&mut a,"Preview pricing basis");let p=a.qto_cost_state.price_editor.preview.as_ref().unwrap();
  assert_eq!(p.after.direct_cost_total,dec!(150));assert_eq!(p.after.grand_total_incl_tax,dec!(187));assert!(p.after.pricing_issues.is_empty());assert_eq!(p.after.boq_lines[0].source_currency,Some(Currency::EUR));assert_eq!(p.after.boq_lines[0].source_composite_rate,Some(dec!(100)));assert_eq!(p.after.boq_lines[0].project_rate_factor,Some(dec!(1.2)));assert_eq!(p.after.boq_lines[0].applied_cross_rate,Some(dec!(1.25)));assert_eq!(p.after.total_embodied_carbon_tco2e,dec!(0.050));assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.entities,original);
  capture(&mut a,"09B_en_basis_preview");a.ui_lang=UiLang::ZhCn;capture(&mut a,"09B_zh_basis_preview");a.ui_lang=UiLang::EnUs;
  click(&mut a,"Confirm pricing basis");assert_eq!(a.doc.revision,rev+1);assert_eq!(a.doc.cost_audit.len(),1);assert_eq!(a.cost.direct_cost_total,dec!(150));assert_eq!(sha(&a.doc.property_library),profiles);assert_eq!(a.doc.entities,original);assert!(a.project_csv().contains("Source_Currency,Source_Composite_Rate,Price_Factor,Applied_FX"));assert!(csv_widths(&a.project_csv()).iter().all(|n|*n==26));
  let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);assert_eq!(b.cost.direct_cost_total,dec!(150));assert_eq!(b.cost.grand_total_incl_tax,dec!(187));assert_eq!(b.doc.cost_audit.len(),1);b.doc.costing_config.switch_standard("cn-gb50500");b.recompute_all();assert_eq!(b.cost.direct_cost_total,dec!(150));assert_eq!(b.cost.grand_total_incl_tax,dec!(187));
  b.doc.costing_config.display_currency=Currency::EUR;b.recompute_all();assert_eq!(b.cost.direct_cost_total,dec!(120));assert_eq!(b.cost.fee_lines.iter().find(|f|f.id=="fixed").unwrap().amount,dec!(16));assert_eq!(b.cost.tax_total,dec!(13.60));assert_eq!(b.cost.grand_total_incl_tax,dec!(149.60));assert_eq!(b.cost.total_embodied_carbon_tco2e,dec!(0.050));b.switch_module(ModuleId::Costing);b.ui_lang=UiLang::EnUs;capture(&mut b,"09B_en_euro_valuation");
 }
 #[test]
 fn missing_fx_invalid_date_stale_and_carbon_not_changed(){
  let mut a=fixture();let rev=a.doc.revision;let old=sha(&a.doc.costing_config);a.ui_lang=UiLang::ZhCn;
  click(&mut a,"计价依据");click(&mut a,"编辑计价依据");click(&mut a,"使用项目汇率表");input(&mut a);a.qto_cost_state.price_editor.draft.as_mut().unwrap().fx_date="2026-02-31".into();click(&mut a,"预览计价依据");assert!(a.qto_cost_state.price_editor.error.as_ref().unwrap().contains("YYYY-MM-DD"));assert_eq!(sha(&a.doc.costing_config),old);assert_eq!(a.doc.revision,rev);
  input(&mut a);a.qto_cost_state.price_editor.draft.as_mut().unwrap().fx_values.insert(Currency::EUR,String::new());click(&mut a,"预览计价依据");assert!(a.qto_cost_state.price_editor.error.as_ref().unwrap().contains("缺少"));click(&mut a,"错误详情");capture(&mut a,"09B_zh_missing_fx_refused");assert_eq!(sha(&a.doc.costing_config),old);
  input(&mut a);click(&mut a,"预览计价依据");assert!(a.qto_cost_state.price_editor.preview.is_some());a.qto_cost_state.price_editor.draft.as_mut().unwrap().factor="1.3".into();assert!(a.commit_price_basis().is_err());assert_eq!(a.doc.revision,rev);
  click(&mut a,"取消计价草稿");assert!(!a.price_basis_pending());
  // An invalid persisted FX table excludes the affected priced row but
  // never hides otherwise valid carbon and physical model quantities.
  let mut basis=PricingBasis::default();basis.fx_rates=Some(FxRates{per_usd:BTreeMap::from([(Currency::USD,Decimal::ONE)])});basis.fx_confirmed=true;basis.fx_reference="synthetic incomplete table".into();basis.fx_date="2026-12-29".into();a.doc.costing_config.pricing_basis=Some(basis);crate::audit::install_fixture_project_rules(&mut a);a.recompute_all();assert!(a.cost.boq_lines.is_empty());assert_eq!(a.cost.direct_cost_total,Decimal::ZERO);assert!(!a.cost.pricing_issues.is_empty());assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.050));assert_eq!(a.cost.carbon_lines.len(),1);assert!(a.cost.carbon_issues.is_empty());assert_eq!(a.qto.total_mass_kg,dec!(2000));assert!(a.project_csv().contains("CARBON_ONLY"));assert!(csv_widths(&a.project_csv()).iter().all(|n|*n==26));
  assert!(a.constraints.checks.iter().any(|c|c.id=="fixture-budget"&&!c.passed));assert!(a.constraints.checks.iter().any(|c|c.id=="fixture-carbon"&&c.passed));
  a.switch_module(ModuleId::Audit);capture(&mut a,"09B_zh_partial_price_carbon");
 }
 #[test]
 fn r02_actual_sidebar_and_ribbon_standard_currency_preview_confirm(){
  use crate::compact_ui_tests::{full_click,capture_context};
  let mut a=fixture();a.ui_lang=UiLang::EnUs;let ctx=egui::Context::default();install_solidworks_theme(&ctx);
  // Start with existing cross-currency source and an unconfirmed FX basis.
  let rev=a.doc.revision;let old=sha(&a.doc.costing_config);
  full_click(&mut a,&ctx,"Standard & currency");
  let selected=format!("Display currency: USD ({})",Currency::USD.symbol());
  full_click(&mut a,&ctx,&selected);
  full_click(&mut a,&ctx,&format!("EUR ({})",Currency::EUR.symbol()));
  assert!(a.price_basis_pending());assert_eq!(a.doc.costing_config.display_currency,Currency::USD);
  a.qto_cost_state.price_editor.draft.as_mut().unwrap().reason="R02 synthetic currency selection".into();
  click(&mut a,"Preview pricing basis");assert!(a.qto_cost_state.price_editor.error.is_some());assert!(a.qto_cost_state.price_editor.preview.is_none());
  assert_eq!(sha(&a.doc.costing_config),old);assert_eq!(a.doc.revision,rev);capture(&mut a,"R02_en_currency_missing_fx");
  click(&mut a,"Cancel pricing draft");assert!(!a.price_basis_pending());
  click(&mut a,"Pricing basis");click(&mut a,"Edit pricing basis");input(&mut a);click(&mut a,"Preview pricing basis");click(&mut a,"Confirm pricing basis");
  assert_eq!(a.cost.grand_total_incl_tax,dec!(187));
  let fees=sha(&a.doc.costing_config.fee_items);let basis=sha(&a.doc.costing_config.pricing_basis);let source=sha(&a.doc.property_library);
  let geom=a.doc.entities.clone();let audit=a.doc.cost_audit.clone();let rev=a.doc.revision;
  // Real sidebar standard selector opens a separate auditable project proposal.
  full_click(&mut a,&ctx,"Standard & currency");
  let current=a.cost.standard_pack_name.clone();let pack=available_standard_packs().into_iter().find(|p|p.id=="cn-gb50500").unwrap();
  full_click(&mut a,&ctx,&current);full_click(&mut a,&ctx,&pack.name);
  assert!(a.price_basis_pending());assert_ne!(a.doc.costing_config.standard_pack_id,pack.id);
  a.qto_cost_state.price_editor.draft.as_mut().unwrap().reason="R02 synthetic standard mapping".into();
  click(&mut a,"Preview pricing basis");assert!(a.qto_cost_state.price_editor.preview.is_some());capture(&mut a,"R02_en_standard_preview");
  click(&mut a,"Confirm pricing basis");assert_eq!(a.doc.costing_config.standard_pack_id,pack.id);
  assert_eq!(sha(&a.doc.costing_config.fee_items),fees);assert_eq!(sha(&a.doc.costing_config.pricing_basis),basis);assert_eq!(a.cost.grand_total_incl_tax,dec!(187));assert_eq!(a.doc.revision,rev+1);
  // The actual ribbon also stages instead of directly mutating the document.
  full_click(&mut a,&ctx,"Currency");full_click(&mut a,&ctx,&format!("EUR ({})",Currency::EUR.symbol()));
  assert!(a.price_basis_pending());assert_eq!(a.doc.costing_config.display_currency,Currency::USD);
  a.qto_cost_state.price_editor.draft.as_mut().unwrap().reason="R02 synthetic EUR quotation basis".into();
  click(&mut a,"Preview pricing basis");assert_eq!(a.qto_cost_state.price_editor.preview.as_ref().unwrap().after.grand_total_incl_tax,dec!(149.60));
  a.ui_lang=UiLang::ZhCn;capture_context(&mut a,&ctx,"R02_zh_currency_preview");a.ui_lang=UiLang::EnUs;click(&mut a,"Confirm pricing basis");
  assert_eq!(a.cost.currency,Currency::EUR);assert_eq!(a.cost.grand_total_incl_tax,dec!(149.60));assert_eq!(a.cost.direct_cost_total,dec!(120));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.050));assert_eq!(a.doc.entities,geom);assert_eq!(sha(&a.doc.property_library),source);
  assert_eq!(a.doc.cost_audit[0],audit[0]);assert_eq!(a.doc.cost_audit.len(),3);assert_eq!(a.doc.cost_audit[2]["operation"],"cost_standard_currency_commit");
  capture(&mut a,"R02_en_currency_committed");
 }
 #[test]
 fn r02_selection_origin_fx_and_lock_reject_without_audit(){
  let mut a=fixture();let orig=sha(&a.doc.costing_config);
  a.stage_cost_currency(Currency::EUR);a.qto_cost_state.price_editor.draft.as_mut().unwrap().reason="R02 missing".into();
  assert!(a.preview_price_basis().is_err());assert_eq!(sha(&a.doc.costing_config),orig);click(&mut a,"取消计价草稿");
  a.doc.entities[0].locked_by=Some("Reviewer".into());a.stage_cost_standard("cn-gb50500");assert!(!a.price_basis_pending());a.doc.entities[0].locked_by=None;
  a.stage_cost_standard("cn-gb50500");a.qto_cost_state.price_editor.draft.as_mut().unwrap().reason="R02 stale".into();a.doc.revision+=1;
  assert!(a.preview_price_basis().unwrap_err().contains("过期"));assert!(a.doc.cost_audit.is_empty());assert_eq!(sha(&a.doc.costing_config),orig);
 }

 #[test]
 fn r02_cbs_panel_and_ribbon_standard_real_controls(){
  use crate::compact_ui_tests::full_click;
  let mut a=fixture();a.ui_lang=UiLang::EnUs;click(&mut a,"Pricing basis");click(&mut a,"Edit pricing basis");input(&mut a);click(&mut a,"Preview pricing basis");click(&mut a,"Confirm pricing basis");
  let rev=a.doc.revision;let old=sha(&a.doc.costing_config);let ctx=egui::Context::default();install_solidworks_theme(&ctx);
  full_click(&mut a,&ctx,"CBS summary");assert_eq!(a.left_tab,LeftTab::CbsCost);
  full_click(&mut a,&ctx,"Display currency: USD");full_click(&mut a,&ctx,"EUR");
  assert!(a.price_basis_pending());assert_eq!(a.left_tab,LeftTab::PropertyMgr);assert_eq!(sha(&a.doc.costing_config),old);
  a.qto_cost_state.price_editor.draft.as_mut().unwrap().reason="R02 CBS panel candidate".into();
  click(&mut a,"Preview pricing basis");assert_eq!(a.qto_cost_state.price_editor.preview.as_ref().unwrap().after.grand_total_incl_tax,dec!(149.60));click(&mut a,"Cancel pricing draft");
  assert_eq!(a.doc.revision,rev);assert_eq!(sha(&a.doc.costing_config),old);
  // Ribbon standard button follows the same contract, including cancel.
  full_click(&mut a,&ctx,"China GB50");assert!(a.price_basis_pending());assert_eq!(sha(&a.doc.costing_config),old);
  a.qto_cost_state.price_editor.draft.as_mut().unwrap().reason="R02 ribbon standard candidate".into();
  click(&mut a,"Preview pricing basis");assert_eq!(a.qto_cost_state.price_editor.preview.as_ref().unwrap().candidate.standard_pack_id,"cn-gb50500");click(&mut a,"Cancel pricing draft");
  assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.cost_audit.len(),1);assert_eq!(sha(&a.doc.costing_config),old);
  // Existing deterministic arithmetic is unchanged; visible names are truthful.
  click(&mut a,"Cost summary");
  let estimate=a.cost.grand_total_incl_tax;
  assert_eq!(a.cost.risk_band.p80_estimate,(estimate*dec!(1.065)).round_dp_with_strategy(2,rust_decimal::RoundingStrategy::MidpointAwayFromZero));
  assert_eq!(a.cost.risk_band.p90_estimate,(estimate*dec!(1.125)).round_dp_with_strategy(2,rust_decimal::RoundingStrategy::MidpointAwayFromZero));
  assert_eq!(a.cost.whole_life_cost_30yr,estimate+a.cost.total_nrm3_30yr_opex);
  assert!(a.project_csv().contains("not statistical quantiles"));assert!(a.project_csv().contains("not investment LCC"));
  capture(&mut a,"R02_en_estimate_boundaries");a.ui_lang=UiLang::ZhCn;capture(&mut a,"R02_zh_estimate_boundaries");
 }

}
