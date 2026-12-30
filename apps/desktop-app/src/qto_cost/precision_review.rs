//! Project-wide quantity precision transaction; never edits source geometry,
//! previous formal VO baseline, or approved material quantities.
use super::*;
use eng_qto::precision::{self,Policy,UnitPrecision};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Debug,Clone,serde::Serialize)]
struct Draft{policy:Policy,restore:bool,reason:String}
#[derive(Debug,Clone)]
struct Preview{revision:u32,sha:String,candidate:Option<Policy>,before:QtoReport,after:QtoReport,old_cost:CostSummaryReport,new_cost:CostSummaryReport,blockers:Vec<String>,affected:usize}
#[derive(Debug,Clone,Default)]
pub(super) struct PrecisionUi{draft:Option<Draft>,preview:Option<Preview>,error:Option<String>,group:usize,show_edit:bool}
fn signature<T:serde::Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).unwrap()).unwrap())}
fn label<'a>(ui:&Ui,s:&'a str)->&'a str{crate::localize::tr(ui.ctx(),s)}
fn msg(ui:&Ui,s:impl AsRef<str>)->String{crate::localize::tr_message(ui.ctx(),s)}
fn groups(ui:&mut Ui,r:&precision::Report,selected:&mut usize){
    if r.groups.is_empty(){ui.small(label(ui,"暂无可汇总清单行"));return;}
    *selected=(*selected).min(r.groups.len()-1);
    ui.horizontal_wrapped(|ui|{
        ui.label(label(ui,"同CBS/单位/材料汇总"));let mut one=*selected+1;ui.add(egui::DragValue::new(&mut one).range(1..=r.groups.len()).prefix("#"));*selected=one-1;
    });
    let g=&r.groups[*selected];ui.label(format!("{} · {} · {}",g.cbs,g.unit,g.property_id));ui.small(msg(ui,format!("清单行 {} 条",g.rows)));
    for(k,v)in [("精确原量合计",g.exact_raw_total),("精确附加后合计",g.exact_allowance_total),("逐行显示之和",g.displayed_line_total),("合计后显示",g.display_group_total),("显示差额",g.display_difference),("计费量之和",g.charge_total),("计费与精确量差额",g.charge_difference)]{
        ui.horizontal_wrapped(|ui|{ui.label(label(ui,k));ui.strong(format!("{} {}",v,g.unit));});
    }
    if g.price_blocked_rows>0{ui.colored_label(SW_ERR,msg(ui,format!("精度导致未计价 {} 条",g.price_blocked_rows)));}
}
impl EngCraftDesktopApp{
    pub(crate) fn precision_pending(&self)->bool{self.qto_cost_state.precision.draft.is_some()}
    fn precision_other_pending(&self)->bool{
        self.opening_pending()||self.manual_pending()||self.composite_pending()||self.collaboration_pending().iter().any(|r|*r!="计量规则候选")
    }
    fn precision_signature(&self)->String{signature(&(&self.doc.project_id,&self.doc.entities,&self.doc.property_library,&self.doc.costing_config,&self.fx,&self.qto_cost_state.precision.draft))}
    fn precision_current(&self)->bool{self.qto_cost_state.precision.preview.as_ref().is_some_and(|p|p.revision==self.doc.revision&&p.sha==self.precision_signature())}
    fn precision_begin(&mut self)->Result<(),String>{
        if self.precision_other_pending(){return Err("须先确认或取消其他工作候选".into());}
        if self.precision_pending(){return Err("请先确认或取消数量精度候选".into());}
        let mut policy=self.doc.costing_config.quantity_precision.clone().unwrap_or_else(||Policy{version:1,id:Uuid::new_v4(),revision:0,evidence:String::new(),units:precision::UNITS.into_iter().map(|u|(u.into(),UnitPrecision{display_digits:if u=="nr"{0}else{3},bill_digits:None})).collect()});
        policy.revision=policy.revision.checked_add(1).ok_or("数量精度版本已达上限")?;
        self.qto_cost_state.precision.draft=Some(Draft{policy,restore:false,reason:String::new()});
        self.qto_cost_state.precision.preview=None;self.qto_cost_state.precision.show_edit=true;Ok(())
    }
    fn precision_preview(&mut self)->Result<(),String>{
        if self.precision_other_pending(){return Err("须先确认或取消其他工作候选".into());}
        let d=self.qto_cost_state.precision.draft.as_ref().ok_or("没有数量精度候选")?;
        if d.reason.trim().is_empty()||d.reason.chars().count()>500{return Err("须填写1–500字项目精度/恢复依据".into());}
        let candidate=if d.restore{
            if self.doc.costing_config.quantity_precision.is_none(){return Err("当前已为旧版三位小数政策".into());}None
        }else{let mut p=d.policy.clone();p.evidence=d.reason.trim().into();p.validate()?;Some(p)};
        let before=eng_qto::run_qto_with_policy(&self.doc.entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());
        let after=eng_qto::run_qto_with_policy(&self.doc.entities,&self.doc.property_library,candidate.as_ref());
        let old_cost=eng_costing::evaluate_costing(&before,&self.doc.property_library,&self.doc.costing_config,&self.fx);
        let mut config=self.doc.costing_config.clone();config.quantity_precision=candidate.clone();
        let new_cost=eng_costing::evaluate_costing(&after,&self.doc.property_library,&config,&self.fx);
        if before.measurement_traces!=after.measurement_traces||before.unclassified_draft_ids!=after.unclassified_draft_ids{
            return Err("精度政策不得改变原测量/构件依据".into());
        }
        let old: BTreeMap<_,_>=before.lines.iter().map(|l|(&l.line_id,l)).collect();
        let new: BTreeMap<_,_>=after.lines.iter().map(|l|(&l.line_id,l)).collect();
        let mut affected=BTreeSet::new();let mut blockers=Vec::new();
        for l in &after.lines{
            if let Some(reason)=l.precision.as_ref().and_then(|r|r.price_reason.as_ref()){blockers.push(format!("{} [{}]: {reason}",l.entity_name,l.line_id));}
            if let Some(v)=old.get(&l.line_id){
                if v.billable_quantity!=l.billable_quantity||v.raw_quantity!=l.raw_quantity||v.model_billable_quantity!=l.model_billable_quantity{affected.insert(l.line_id.clone());}
                if v.billable_quantity!=l.billable_quantity&&self.doc.entities.iter().any(|e|e.id==l.entity_id&&e.locked_by.is_some()){blockers.push(format!("锁定行计费数量变化：{}",l.line_id));}
                if v.manual_review.as_ref().is_some_and(|r|r.status=="APPLIED")&&l.manual_review.as_ref().is_none_or(|r|r.status!="APPLIED"){blockers.push(format!("原人工计量需单独恢复/复核：{}",l.line_id));}
            }else{affected.insert(l.line_id.clone());}
        }
        for l in &before.lines{if !new.contains_key(&l.line_id){affected.insert(l.line_id.clone());blockers.push(format!("原清单行将在新精度下失效，须先复核：{}",l.line_id));}}
        self.qto_cost_state.precision.preview=Some(Preview{revision:self.doc.revision,sha:self.precision_signature(),candidate,before,after,old_cost,new_cost,blockers,affected:affected.len()});self.qto_cost_state.precision.group=0;self.qto_cost_state.precision.show_edit=false;Ok(())
    }
    fn precision_commit(&mut self)->Result<(),String>{
        if self.precision_other_pending(){return Err("须先确认或取消其他工作候选".into());}
        if !self.precision_current(){return Err("数量精度候选已过期；须重新预览".into());}
        let p=self.qto_cost_state.precision.preview.clone().unwrap();
        if !p.blockers.is_empty(){return Err("数量精度候选存在未解决判退项".into());}
        if self.doc.revision==u32::MAX||self.doc.qto_audit.len()>=4096{return Err("审计/修订达到容量上限，未覆盖旧记录".into());}
        let old=self.doc.costing_config.quantity_precision.clone();let rev=self.doc.revision;
        let reason=self.qto_cost_state.precision.draft.as_ref().unwrap().reason.clone();
        // Full before/after source digests, rule and exact group totals. Old formal
        // baseline is untouched; this is a rule change, not model geometry.
        let old_rows=signature(&p.before.lines);let new_rows=signature(&p.after.lines);
        let model=signature(&self.doc.entities);
        self.doc.costing_config.quantity_precision=p.candidate.clone();self.recompute_all();
        for i in [7,8,9,10]{if self.doc.workflow.steps[i]==eng_bundle::StepStatus::Done{self.doc.workflow.steps[i]=eng_bundle::StepStatus::Pending;self.doc.workflow.needs_review[i]=true;}}
        self.doc.qto_audit.push(serde_json::json!({"id":Uuid::new_v4(),"operation":"quantity_precision_policy","recorded_at":Utc::now(),"revision_before":rev,"revision_after":self.doc.revision,"input_sha256":p.sha,"model_sha256_unchanged":model,"reason":reason,"policy_before":old,"policy_after":p.candidate,"scope":"Quantity precision policy, not physical geometry change or VO approval","qto_rows_before_sha256":old_rows,"qto_rows_after_sha256":new_rows,"precision_before":p.before.precision,"precision_after":p.after.precision,"affected_rows":p.affected,"old_direct":p.old_cost.direct_cost_total,"new_direct":p.new_cost.direct_cost_total,"old_carbon":p.old_cost.total_embodied_carbon_tco2e,"new_carbon":p.new_cost.total_embodied_carbon_tco2e,"old_pricing_issues":p.old_cost.pricing_issues,"new_pricing_issues":p.new_cost.pricing_issues}));
        self.qto_cost_state.precision.draft=None;self.qto_cost_state.precision.preview=None;self.notify("数量精度已审定，原模型及历史基准未改",false);Ok(())
    }
    pub(super) fn precision_panel(&mut self,ui:&mut Ui){
        ui.heading(label(ui,"项目数量精度"));
        if let Some(policy)=&self.doc.costing_config.quantity_precision{
            ui.label(msg(ui,format!("已审定 R{}",policy.revision)));ui.collapsing(label(ui,"当前项目精度依据"),|ui|{ui.small(&policy.evidence);});
        }else{ui.small(label(ui,"旧版：逐行三位小数，保留原报价")); }
        let mut begin=false;let mut preview=false;let mut commit=false;let mut cancel=false;let mut export=false;
        if self.qto_cost_state.precision.draft.is_none(){
            if crate::icons::action_button(ui,crate::icons::SwIcon::SmartDimension,"编辑项目精度",true,false).clicked(){begin=true;}
            if let Some(r)=&self.qto.precision{groups(ui,r,&mut self.qto_cost_state.precision.group);if crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"导出精度汇总 JSON",true,false).clicked(){export=true;}}
        }else{
            let current=self.precision_current();
            ui.horizontal_wrapped(|ui|{
                ui.selectable_value(&mut self.qto_cost_state.precision.show_edit,true,label(ui,"编辑精度参数"));
                if self.qto_cost_state.precision.preview.is_some(){ui.selectable_value(&mut self.qto_cost_state.precision.show_edit,false,label(ui,"候选结果"));}
            });
            if self.qto_cost_state.precision.show_edit {
                let d=self.qto_cost_state.precision.draft.as_mut().unwrap();
                ui.checkbox(&mut d.restore,label(ui,"恢复旧版三位小数政策"));
                if !d.restore{
                    ui.small(label(ui,"显示不影响计费；逐行计费与精确计费可选"));
                    for unit in precision::UNITS{
                        let Some(p)=d.policy.units.get_mut(unit)else{continue;};
                        ui.horizontal_wrapped(|ui|{
                            ui.strong(unit);ui.label(label(ui,"显示位"));ui.add_enabled(unit!="nr",egui::DragValue::new(&mut p.display_digits).range(0..=9));
                            let mut exact=p.bill_digits.is_none();if ui.checkbox(&mut exact,label(ui,"精确计费")).changed(){p.bill_digits=if exact{None}else{Some(if unit=="nr"{0}else{3})};}
                            if let Some(v)=&mut p.bill_digits{ui.label(label(ui,"计费位"));ui.add_enabled(unit!="nr",egui::DragValue::new(v).range(0..=9));}
                        });
                    }
                }
                ui.label(label(ui,"项目计量依据"));ui.add(egui::TextEdit::multiline(&mut d.reason).desired_rows(2));
            }
            ui.horizontal_wrapped(|ui|{
                if crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"预览数量精度",true,false).clicked(){preview=true;}
                let enabled=current&&self.qto_cost_state.precision.preview.as_ref().is_some_and(|p|p.blockers.is_empty());
                if crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"确认数量精度",enabled,false).clicked(){commit=true;}
                if crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消精度候选",true,false).clicked(){cancel=true;}
            });
            if !self.qto_cost_state.precision.show_edit{if let Some(p)=&self.qto_cost_state.precision.preview{
                ui.separator();ui.strong(label(ui,"数量精度候选"));
                ui.label(msg(ui,format!("受影响计量行 {}",p.affected)));
                ui.label(msg(ui,format!("直接费 {} → {}",p.old_cost.direct_cost_total,p.new_cost.direct_cost_total)));
                ui.label(msg(ui,format!("已知碳估算 {} → {} tCO₂e",p.old_cost.total_embodied_carbon_tco2e,p.new_cost.total_embodied_carbon_tco2e)));
                ui.small(label(ui,"源几何与正式变更基准不变；仅计量/计价精度变化"));
                if !current{ui.colored_label(SW_ERR,label(ui,"数量精度候选已过期；须重新预览"));}
                for b in &p.blockers{
                    let shown=if crate::localize::english(ui.ctx()){
                        if let Some((prefix,reason))=b.rsplit_once("]: "){
                            if p.after.lines.iter().any(|l|prefix.ends_with(&format!(" [{}",&l.line_id))){format!("{prefix}]: {}",crate::localize::tr_message(ui.ctx(),reason))}else{qty_issue_ui(ui.ctx(),b)}
                        }else{qty_issue_ui(ui.ctx(),b)}
                    }else{b.clone()};
                    ui.colored_label(SW_ERR,shown);
                }
                if !p.new_cost.pricing_issues.is_empty(){ui.colored_label(SW_ERR,msg(ui,format!("计价待核 {} 项 · 非完整预算",p.new_cost.pricing_issues.len())));}
                if let Some(r)=&p.after.precision{groups(ui,r,&mut self.qto_cost_state.precision.group);}
            }}
        }
        if begin{self.qto_cost_state.precision.error=self.precision_begin().err();}
        if preview{self.qto_cost_state.precision.preview=None;self.qto_cost_state.precision.error=self.precision_preview().err();if self.qto_cost_state.precision.error.is_some(){self.qto_cost_state.precision.show_edit=true;}}
        if commit{self.qto_cost_state.precision.error=self.precision_commit().err();}
        if cancel{self.qto_cost_state.precision=Default::default();}
        if export{if let Some(r)=&self.qto.precision{let data=serde_json::json!({"source":signature(&self.doc.entities),"project_revision":self.doc.revision,"precision":r,"qto_lines":self.qto.lines,"price_issues":self.cost.pricing_issues,"carbon_issues":self.cost.carbon_issues});if let Ok(bytes)=serde_json::to_vec_pretty(&data){self.save_export_file("quantity-precision.json",&bytes);}}}
        if let Some(e)=&self.qto_cost_state.precision.error{ui.colored_label(SW_ERR,msg(ui,e));}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::compact_ui_tests::{capture,click};
    use rust_decimal_macros::dec;
    fn fixture()->EngCraftDesktopApp{
        let mut a=EngCraftDesktopApp::blank();let src=seed::build_seed_project();
        let mut e=src.entities.iter().find(|e|e.category==EntityCategory::BimColumn).unwrap().clone();
        e.name="Synthetic small prism 客户原名".into();e.dims=ExactDimension3D::from_mm(100,60,100);e.origin=FixedPoint3D::ORIGIN;e.cylinder=None;e.openings.clear();e.param_bindings=Default::default();e.property_overrides.clear();e.locked_by=None;
        let mut m=src.property_library.get("mat-concrete-c35").unwrap().clone();m.id="precision-mix".into();m.physical.density_kg_m3=dec!(2000);m.cost.unit="m3".into();m.cost.currency=Currency::USD;m.cost.labor_rate=Decimal::ZERO;m.cost.material_rate=dec!(1000);m.cost.plant_rate=Decimal::ZERO;m.cost.subcontract_rate=Decimal::ZERO;m.cost.wastage_pct=Decimal::ZERO;m.carbon.embodied_carbon_kgco2e_per_unit=dec!(1000);m.carbon.annual_maintenance_pct=Decimal::ZERO;e.property_id=Some(m.id.clone());a.doc.property_library.profiles.insert(m.id.clone(),m);
        for k in 0..4{
            let mut item=e.clone();item.id=Uuid::new_v4();item.name=format!("{} {}",e.name,k+1);item.origin.x=FixedLength::from_mm(150*k as i128);if let TagClassification::Classified{ref mut pbs,ref mut cbs,..}=item.classification{pbs.sequence=(k+1) as u32;cbs.unit="m3".into();cbs.composite_recipe=None;}
            a.doc.entities.push(item);
        }
        a.selected_id=Some(a.doc.entities[0].id);a.doc.costing_config.display_currency=Currency::USD;a.doc.costing_config.fee_items.clear();a.recompute_all();a.switch_module(ModuleId::Qto);a
    }
    fn begin(a:&mut EngCraftDesktopApp){
        a.switch_module(ModuleId::Qto);click(a,"数量精度");click(a,"编辑项目精度");assert!(a.precision_pending());
        a.qto_cost_state.precision.draft.as_mut().unwrap().reason="Synthetic contract measurement precision review M-01".into();
    }
    fn preview(a:&mut EngCraftDesktopApp)->&Preview{
        click(a,"预览数量精度");a.qto_cost_state.precision.preview.as_ref().unwrap_or_else(||panic!("{:?}",a.qto_cost_state.precision.error))
    }
    #[test]
    fn actual_project_precision_ui_four_small_components_rounding_bill_carbon_and_vo(){
        let mut a=fixture();let source=a.doc.entities.clone();let rev=a.doc.revision;
        assert!(a.qto.precision.is_none());assert!(!a.audit_payload()["findings"].as_array().unwrap().iter().find(|f|f["code"]=="qto").unwrap().to_string().contains("quantity_precision"));assert_eq!(a.qto.lines.iter().map(|l|l.raw_quantity).sum::<Decimal>(),dec!(0.004));assert_eq!(a.qto.total_concrete_m3,dec!(0.002));assert_eq!(a.cost.direct_cost_total,dec!(4));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.004));
        assert_eq!(a.qto.measurement_traces.iter().map(|t|t.physical_net_volume_m3.unwrap()).sum::<Decimal>(),dec!(0.0024));
        a.preview_vo_baseline();a.confirm_test_vo_baseline();let formal=signature(&a.doc.vo_baseline);let old_rev=a.doc.revision;
        a.switch_module(ModuleId::Qto);click(&mut a,"数量精度");capture(&mut a,"08D_zh_legacy");begin(&mut a);
        assert!(a.collaboration_pending().contains(&"计量规则候选"));assert!(a.doc.costing_config.quantity_precision.is_none());
        click(&mut a,"精确计费");assert_eq!(a.qto_cost_state.precision.draft.as_ref().unwrap().policy.units["m3"].bill_digits,Some(3));
        click(&mut a,"精确计费");assert_eq!(a.qto_cost_state.precision.draft.as_ref().unwrap().policy.units["m3"].bill_digits,None);
        let d=a.qto_cost_state.precision.draft.as_mut().unwrap();d.reason.clear();assert!(a.precision_preview().is_err());a.qto_cost_state.precision.draft.as_mut().unwrap().reason="Synthetic project rule: exact billing".into();
        capture(&mut a,"08D_zh_edit_exact");
        let p=preview(&mut a);assert!(p.blockers.is_empty(),"{:?}",p.blockers);assert_eq!(p.old_cost.direct_cost_total,dec!(4));assert_eq!(p.new_cost.direct_cost_total,dec!(2.4));assert_eq!(p.new_cost.total_embodied_carbon_tco2e,dec!(0.0024));
        let g=&p.after.precision.as_ref().unwrap().groups[0];assert_eq!(g.exact_allowance_total,dec!(0.0024));assert_eq!(g.displayed_line_total,dec!(0.004));assert_eq!(g.display_group_total,dec!(0.002));assert_eq!(g.display_difference,dec!(0.002));assert_eq!(g.charge_total,dec!(0.0024));assert_eq!(g.charge_difference,Decimal::ZERO);assert_eq!(a.doc.revision,old_rev);assert_eq!(a.doc.entities,source);
        capture(&mut a,"08D_zh_exact_preview");a.ui_lang=UiLang::EnUs;capture(&mut a,"08D_en_exact_preview");a.ui_lang=UiLang::ZhCn;
        // A post-preview edit invalidates the transaction, not the existing policy.
        a.qto_cost_state.precision.draft.as_mut().unwrap().policy.units.get_mut("m3").unwrap().display_digits=6;
        assert!(a.precision_commit().is_err());a.qto_cost_state.precision.draft.as_mut().unwrap().policy.units.get_mut("m3").unwrap().display_digits=3;
        a.doc.entities[0].locked_by=Some("Synthetic locked owner".into());assert!(!preview(&mut a).blockers.is_empty());capture(&mut a,"08D_zh_locked");assert!(a.precision_commit().is_err());assert!(a.doc.costing_config.quantity_precision.is_none());
        a.doc.entities[0].locked_by=None;assert!(preview(&mut a).blockers.is_empty());click(&mut a,"确认数量精度");assert!(!a.precision_pending(),"{:?}",a.qto_cost_state.precision.error);
        assert_eq!(a.doc.entities,source);assert_eq!(signature(&a.doc.vo_baseline),formal);assert_eq!(a.qto.total_concrete_m3,dec!(0.0024));assert_eq!(a.qto.total_mass_kg,dec!(4.8));assert_eq!(a.cost.direct_cost_total,dec!(2.4));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.0024));assert_eq!(a.doc.qto_audit.len(),1);assert!(a.doc.revision>rev);
        assert!(a.cost.boq_lines.iter().all(|l|l.billable_quantity==dec!(0.0006)&&l.line_total==dec!(0.6)));
        assert!(QtoCostState::export_qto_csv(&a.qto).contains("ExactCommercialRaw,ExactAllowance,DisplayRaw"));
        let audit=a.audit_payload();assert!(audit["findings"].as_array().unwrap().iter().find(|v|v["code"]=="qto").unwrap().to_string().contains("exact_allowance_total"));
        capture(&mut a,"08D_zh_exact_committed");
        let dir=std::env::temp_dir().join(format!("engos-08d-{}",Uuid::new_v4()));a.export_dir=dir.clone();click(&mut a,"导出精度汇总 JSON");let json:serde_json::Value=serde_json::from_slice(&std::fs::read(dir.join("quantity-precision.json")).unwrap()).unwrap();assert_eq!(json["precision"]["groups"][0]["rows"],4);std::fs::remove_dir_all(dir).unwrap();
        a.switch_module(ModuleId::Phase4Vo);click(&mut a,"⚡ 核算 VO");let vo=a.vo_report.as_ref().unwrap();assert!(vo.quantity_precision_change.is_some());assert_eq!(vo.net_vo_cost_delta,Some(dec!(-1.6)));assert_eq!(vo.net_vo_carbon_delta_tco2e,Some(dec!(-0.0016)));assert_eq!(vo.reconciliation.total_delta_residual,Some(Decimal::ZERO));capture(&mut a,"08D_zh_precision_vo");
        // New policy can explicitly retain the prior quantity rounding while displaying
        // all significant digits; carbon stays exact and independent of billing.
        begin(&mut a);let d=a.qto_cost_state.precision.draft.as_mut().unwrap();d.reason="Synthetic explicit 3-dp billing, 6-dp display".into();let m=d.policy.units.get_mut("m3").unwrap();m.display_digits=6;m.bill_digits=Some(3);
        let p=preview(&mut a);assert_eq!(p.new_cost.direct_cost_total,dec!(4));assert_eq!(p.new_cost.total_embodied_carbon_tco2e,dec!(0.0024));let g=&p.after.precision.as_ref().unwrap().groups[0];assert_eq!(g.display_difference,Decimal::ZERO);assert_eq!(g.charge_difference,dec!(0.0016));capture(&mut a,"08D_zh_per_line_preview");click(&mut a,"确认数量精度");
        assert_eq!(a.cost.direct_cost_total,dec!(4));assert_eq!(signature(&a.doc.vo_baseline),formal);assert_eq!(a.doc.qto_audit.len(),2);let policy=a.doc.costing_config.quantity_precision.clone();
        let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,doc)=unpack_ecp_bundle(&bytes).unwrap();a.replace_document(doc);assert_eq!(a.doc.costing_config.quantity_precision,policy);assert_eq!(a.doc.entities,source);assert_eq!(signature(&a.doc.vo_baseline),formal);
        // Positive quantity rounded to zero is genuinely excluded from pricing, not counted as free.
        a.doc.entities[0].dims.width=FixedLength::from_mm(40);a.recompute_all();assert_eq!(a.qto.lines[0].precision.as_ref().unwrap().exact_raw,dec!(0.0004));assert!(a.qto.lines[0].precision.as_ref().unwrap().price_reason.is_some());assert_eq!(a.cost.boq_lines.len(),3);assert_eq!(a.cost.direct_cost_total,dec!(3));assert!(!a.cost.pricing_issues.is_empty());assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.0022));
        begin(&mut a);assert!(!preview(&mut a).blockers.is_empty());capture(&mut a,"08D_zh_positive_zero_blocked");a.ui_lang=UiLang::EnUs;capture(&mut a,"08D_en_positive_zero_blocked");a.ui_lang=UiLang::ZhCn;click(&mut a,"取消精度候选");
        // Restore is explicit and audited. Old quotation semantics remain faithfully available.
        a.doc.entities[0].dims.width=FixedLength::from_mm(60);a.recompute_all();begin(&mut a);a.qto_cost_state.precision.draft.as_mut().unwrap().restore=true;assert!(preview(&mut a).blockers.is_empty());click(&mut a,"确认数量精度");assert!(a.doc.costing_config.quantity_precision.is_none());assert_eq!(a.doc.qto_audit.len(),3);assert_eq!(a.cost.direct_cost_total,dec!(4));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.004));
    }
    #[test]
    fn malformed_precision_or_mismatched_qto_refuses_pricing_and_integer_nr(){
        let mut a=fixture();let old=a.qto.clone();a.precision_begin().unwrap();let d=a.qto_cost_state.precision.draft.as_mut().unwrap();d.policy.evidence="Synthetic explicit precision".into();let mut policy=d.policy.clone();let row=precision::row(&policy,"nr",dec!(1),dec!(1.1)).unwrap();assert!(row.price_reason.is_some());
        policy.units.get_mut("m3").unwrap().display_digits=100;assert!(policy.validate().is_err());a.doc.costing_config.quantity_precision=Some(policy);a.recompute_all();assert!(a.qto.lines.is_empty());assert!(a.cost.boq_lines.is_empty());assert!(!a.cost.pricing_issues.is_empty());
        let r=eng_costing::evaluate_costing(&old,&a.doc.property_library,&a.doc.costing_config,&a.fx);assert!(r.boq_lines.is_empty());assert!(!r.pricing_issues.is_empty());
    }
}
