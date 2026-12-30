//! Atomic commercial quantity and wastage review for selected classified main rows.
use super::*;
use eng_qto::{manual::{self},QtoLineItem};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Debug,Clone,serde::Serialize,Default)]
struct RowDraft{unit:String,quantity:String,waste:String}
#[derive(Debug,Clone,serde::Serialize,Default)]
struct Draft{rows:BTreeMap<Uuid,RowDraft>,evidence:String,restore:bool}
#[derive(Debug,Clone)]
struct Change{entity:EngineeringEntity,old_record:Option<String>,before:QtoLineItem,after:QtoLineItem,old_cost:Decimal,new_cost:Decimal}
#[derive(Debug,Clone)]
struct Preview{revision:u32,sha:String,changes:Vec<Change>,old_total:Decimal,new_total:Decimal,carbon_estimate:Decimal,issues:Vec<String>}
#[derive(Debug,Clone,Default)]
pub(super) struct ManualUi{draft:Draft,selected:Option<Uuid>,filter:String,preview:Option<Preview>,error:Option<String>}
fn sha<T:serde::Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).unwrap()).unwrap())}
fn decimal(s:&str)->Result<Option<Decimal>,String>{let s=s.trim();if s.is_empty(){Ok(None)}else{Decimal::from_str_exact(s).map(Some).map_err(|_|format!("输入不是精确十进制：{s}"))}}

/// Shared filter includes all requested business dimensions. Multiple terms
/// are AND'ed, each may match a different field; UUID and exact unit included.
pub(super) fn matches_row(e:&EngineeringEntity,l:&QtoLineItem,lib:&eng_props::PropertyLibrary,query:&str)->bool{
    let fields=format!("{} {} {} {} {} {} {} {} {} {} {}",e.name,e.id,e.storey,e.assembly_group,e.category.as_str(),l.pbs_code,l.cbs_code,l.unit,l.property_id,lib.get(&l.property_id).map(|p|p.name.as_str()).unwrap_or(""),if e.time.is_temporary{"临时 temporary"}else{"永久 permanent"}).to_lowercase();
    query.split_whitespace().all(|term|fields.contains(&term.to_lowercase()))
}
fn manual_error_ui(ctx:&egui::Context,s:&str,entities:&[EngineeringEntity])->String{
 let whole=crate::localize::tr_message(ctx,s);if whole!=s||!crate::localize::english(ctx){return whole;}
 // Only split a verified current source-name prefix; preserve arbitrary source text.
 for e in entities{if let Some(detail)=s.strip_prefix(&e.name).and_then(|v|v.strip_prefix('：')){
   let detail=if let Some(reason)=detail.strip_suffix("，整批不提交"){format!("{}; batch not committed",crate::localize::tr_message(ctx,reason))}else{crate::localize::tr_message(ctx,detail)};
   return format!("{}: {detail}",e.name);
 }}
 s.into()
}
impl EngCraftDesktopApp{
    fn manual_signature(&self)->String{sha(&(&self.doc.entities,&self.doc.property_library,&self.doc.costing_config,&self.fx,&self.qto_cost_state.manual.draft))}
    pub(crate) fn manual_pending(&self)->bool{self.qto_cost_state.manual.preview.is_some()}
    fn manual_current(&self)->bool{self.qto_cost_state.manual.preview.as_ref().is_some_and(|p|p.revision==self.doc.revision&&p.sha==self.manual_signature())}
    fn manual_add_ids(&mut self,ids:&[Uuid])->Result<(),String>{
        let u=&self.qto_cost_state.manual;
        let candidates: BTreeSet<_>=ids.iter().copied().chain(u.draft.rows.keys().copied()).collect();
        if candidates.is_empty()||candidates.len()>100{return Err("本批须选择1–100条主计量行；请缩小范围".into())}
        let mut added=Vec::new();
        for id in ids{
            if u.draft.rows.contains_key(id){continue}
            let e=self.doc.entities.iter().find(|e|e.id==*id).ok_or("构件已删除")?;
            let l=self.qto.lines.iter().find(|l|l.entity_id==*id&&!l.is_composite_subitem).ok_or("构件没有有效主计量行")?;
            let previous=e.property_overrides.get(manual::KEY).and_then(|v|manual::decode(v).ok());
            added.push((*id,RowDraft{unit:l.unit.clone(),quantity:previous.as_ref().and_then(|r|r.quantity).map(|q|q.to_string()).unwrap_or_default(),waste:previous.as_ref().and_then(|r|r.wastage_pct).map(|q|q.to_string()).unwrap_or_default()}));
        }
        let u=&mut self.qto_cost_state.manual;for (id,row) in added{u.draft.rows.insert(id,row);u.selected=Some(id);}
        Ok(())
    }
    fn preview_manual(&mut self)->Result<(),String>{
        let d=self.qto_cost_state.manual.draft.clone();
        if d.rows.is_empty()||d.rows.len()>100{return Err("本批须选择1–100条主计量行".into())}
        if d.evidence.trim().is_empty()||d.evidence.chars().count()>500{return Err("请填写1–500字项目复核依据，恢复同样需要原因".into())}
        if self.fee_pending()||self.price_basis_pending(){return Err("请先确认或取消当前费用/计价依据草稿".into());}
        if self.opening_pending()||self.composite_pending()||self.precision_pending(){return Err("先确认或取消洞口/复合计量候选".into())}
        if self.sketch_has_draft()||self.pending_sketch_edit()||self.unconfirmed_feature(){return Err("请先应用或取消当前草图/特征预览".into())}
        let baseline=eng_qto::run_qto_with_policy(&self.doc.entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());
        let baseline_cost=eng_costing::evaluate_costing(&baseline,&self.doc.property_library,&self.doc.costing_config,&self.fx);
        let mut entities=self.doc.entities.clone();let mut planned=Vec::new();
        for (id,row) in &d.rows{
            let e=entities.iter_mut().find(|e|e.id==*id).ok_or("目标构件已删除")?;
            if e.locked_by.is_some(){return Err(format!("{}：构件锁定，整批未变更",e.name))}
            if self.doc.entities.iter().filter(|v|v.id==*id).count()!=1{return Err("目标UUID重复".into())}
            let l=baseline.lines.iter().find(|l|l.entity_id==*id&&!l.is_composite_subitem).ok_or("当前无有效主计量行")?.clone();
            if row.unit!=l.unit{return Err(format!("{}：CBS单位变化，重新选择",e.name))}
            let before=e.property_overrides.get(manual::KEY).cloned();
            if d.restore{
                if before.is_none(){return Err(format!("{}：没有人工记录可恢复",e.name))}
                e.property_overrides.remove(manual::KEY);
            }else{
                let m=manual::make_rule(e,&l,decimal(&row.quantity)?,decimal(&row.waste)?,&d.evidence).map_err(|err|format!("{}：{err}",e.name))?;
                e.property_overrides.insert(manual::KEY.into(),serde_json::to_string(&m).map_err(|e|e.to_string())?);
            }
            planned.push((e.clone(),before,l));
        }
        let report=eng_qto::run_qto_with_policy(&entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());let cost=eng_costing::evaluate_costing(&report,&self.doc.property_library,&self.doc.costing_config,&self.fx);
        let mut changes=Vec::new();
        for (e,old_record,before) in planned{
            let after=report.lines.iter().find(|l|l.entity_id==e.id&&!l.is_composite_subitem).ok_or("候选主计量行缺失")?.clone();
            if !d.restore&&after.manual_review.as_ref().is_none_or(|m|m.status!="APPLIED"){return Err(format!("{}：{}，整批不提交",e.name,after.manual_review.as_ref().and_then(|m|m.reason.as_deref()).unwrap_or("人工量未生效")))}
            if before.mass_kg!=after.mass_kg||before.mass_known!=after.mass_known||before.basis_sha256!=after.basis_sha256{return Err("人工计量不得修改物理质量或模型测量依据".into())}
            let old_cost=baseline_cost.boq_lines.iter().filter(|v|v.entity_id==e.id).map(|v|v.line_total).sum();let new_cost=cost.boq_lines.iter().filter(|v|v.entity_id==e.id).map(|v|v.line_total).sum();
            changes.push(Change{entity:e,old_record,before,after,old_cost,new_cost});
        }
        if cost.total_embodied_carbon_tco2e!=baseline_cost.total_embodied_carbon_tco2e||report.total_mass_kg!=baseline.total_mass_kg||report.total_concrete_m3!=baseline.total_concrete_m3||report.total_steel_kg!=baseline.total_steel_kg{return Err("候选改变物理量或原碳估算，拒绝".into())}
        self.qto_cost_state.manual.preview=Some(Preview{revision:self.doc.revision,sha:self.manual_signature(),changes,old_total:baseline_cost.direct_cost_total,new_total:cost.direct_cost_total,carbon_estimate:cost.total_embodied_carbon_tco2e,issues:cost.pricing_issues});Ok(())
    }
    fn commit_manual(&mut self)->Result<(),String>{
        if !self.manual_current(){return Err("输入、模型、数量依据、锁或工程修订已变；重新预览".into())}
        if self.doc.qto_audit.len()>=4096||self.doc.revision==u32::MAX{return Err("审计/修订达到容量上限，未覆盖旧记录".into())}
        let p=self.qto_cost_state.manual.preview.clone().unwrap();let mut entities=self.doc.entities.clone();
        for c in &p.changes{
            let e=entities.iter_mut().find(|e|e.id==c.entity.id).ok_or("目标已删除")?;
            if e.locked_by.is_some(){return Err("目标已锁定，整批不提交".into())}
            let mut untouched=e.clone();untouched.property_overrides.remove(manual::KEY);let mut after=c.entity.clone();after.property_overrides.remove(manual::KEY);
            if untouched!=after||eng_bundle::model_geometry_sha256(e)!=eng_bundle::model_geometry_sha256(&c.entity){return Err("候选改变模型，拒绝".into())}
            *e=c.entity.clone();
        }
        let before=self.doc.revision;self.doc.entities=entities;self.recompute_all();
        for i in [6,7,8,9,10]{if self.doc.workflow.steps[i]==eng_bundle::StepStatus::Done{self.doc.workflow.steps[i]=eng_bundle::StepStatus::Pending;self.doc.workflow.needs_review[i]=true;}}
        let d=&self.qto_cost_state.manual.draft;
        let changes=p.changes.iter().map(|c|serde_json::json!({"entity_id":c.entity.id,"line_id":c.after.line_id,"model_sha256":eng_bundle::model_geometry_sha256(&c.entity),"old_record":c.old_record,"new_record":c.entity.property_overrides.get(manual::KEY),"before":c.before,"after":c.after,"old_priced_subtotal":c.old_cost,"new_priced_subtotal":c.new_cost})).collect::<Vec<_>>();
        self.doc.qto_audit.push(serde_json::json!({"id":Uuid::new_v4(),"operation":if d.restore{"manual_quantity_restore"}else{"manual_quantity_batch"},"revision_before":before,"revision_after":self.doc.revision,"input_sha256":p.sha,"basis":d.evidence,"changes":changes,"old_direct_total":p.old_total,"new_direct_total":p.new_total,"unchanged_carbon_estimate_tco2e":p.carbon_estimate,"candidate_issues":p.issues}));
        self.qto_cost_state.manual.preview=None;Ok(())
    }
    pub(super) fn manual_panel(&mut self,ui:&mut Ui){
        let mut add=None;let mut pick=None;let mut remove=None;let mut preview=false;let mut commit=false;let mut cancel=false;
        let rows=self.qto.lines.iter().filter(|l|!l.is_composite_subitem).filter_map(|l|self.doc.entities.iter().find(|e|e.id==l.entity_id).map(|e|(e,l))).filter(|(e,l)|matches_row(e,l,&self.doc.property_library,&self.qto_cost_state.manual.filter)).map(|(e,l)|(e.id,e.name.clone(),l.unit.clone())).collect::<Vec<_>>();
        let u=&mut self.qto_cost_state.manual;
        ui.label(crate::localize::tr(ui.ctx(),"构件筛选"));ui.add(egui::TextEdit::singleline(&mut u.filter).hint_text(crate::localize::tr(ui.ctx(),"名称/PBS/CBS/楼层/材料/单位")));
        ui.small(crate::localize::tr_message(ui.ctx(),format!("筛中 {} 件 · 本批 {} 件",rows.len(),u.draft.rows.len())));
        ui.horizontal_wrapped(|ui|{
            if crate::icons::action_button(ui,crate::icons::SwIcon::InsertComponent,"添加选中构件",true,false).clicked(){add=Some(self.selected_id.into_iter().collect::<Vec<_>>());}
            if crate::icons::action_button(ui,crate::icons::SwIcon::LinearPattern,"添加筛中构件",true,false).clicked(){add=Some(rows.iter().map(|r|r.0).collect());}
        });
        ui.collapsing(crate::localize::tr(ui.ctx(),"筛中构件"),|ui|for (id,name,unit) in rows.iter().take(100){if ui.selectable_label(u.draft.rows.contains_key(id),format!("{} · {}",name,unit)).clicked(){add=Some(vec![*id]);}});
        ui.separator();ui.small(crate::localize::tr(ui.ctx(),"人工商业量仅改计价，不改物理或原材料损耗估计。"));ui.checkbox(&mut u.draft.restore,crate::localize::tr(ui.ctx(),"恢复模型原量和损耗"));ui.label(crate::localize::tr(ui.ctx(),"项目依据 / 恢复原因"));ui.add(egui::TextEdit::multiline(&mut u.draft.evidence).desired_rows(2));
        ui.collapsing(crate::localize::tr_message(ui.ctx(),format!("本批构件 ({})",u.draft.rows.len())),|ui|{for (id,row) in &u.draft.rows{let name=self.doc.entities.iter().find(|e|e.id==*id).map(|e|e.name.as_str()).unwrap_or(crate::localize::tr(ui.ctx(),"已删除"));if ui.selectable_label(u.selected==Some(*id),format!("{} · {}",name,row.unit)).clicked(){pick=Some(*id);}}});
        if let Some(id)=u.selected{
            if let Some(d)=u.draft.rows.get_mut(&id){
                let l=self.qto.lines.iter().find(|l|l.entity_id==id&&!l.is_composite_subitem);let name=self.doc.entities.iter().find(|e|e.id==id).map(|e|e.name.as_str()).unwrap_or(crate::localize::tr(ui.ctx(),"已删除"));ui.strong(name);
                if let Some(l)=l{ui.label(crate::localize::tr_message(ui.ctx(),format!("模型计量原量 {} {}",l.model_quantity.unwrap_or(l.raw_quantity),l.unit)));ui.small(crate::localize::tr_message(ui.ctx(),format!("原材料损耗估计 {}% · 量 {}",l.model_wastage_pct.unwrap_or(l.wastage_pct),l.model_billable_quantity.unwrap_or(l.billable_quantity))));ui.small(crate::localize::tr_message(ui.ctx(),format!("当前商业量 {} · 商业附加 {}%",l.raw_quantity,l.wastage_pct)));if let Some(m)=&l.manual_review{ui.small(crate::localize::tr_message(ui.ctx(),format!("人工记录 {}",crate::localize::tr(ui.ctx(),if m.status=="APPLIED"{"已确认"}else{"待复核"}))));}}
                if !u.draft.restore{ui.horizontal(|ui|{ui.label(crate::localize::tr_message(ui.ctx(),format!("人工原量 {}",d.unit)));ui.add(egui::TextEdit::singleline(&mut d.quantity).desired_width(90.).hint_text(crate::localize::tr(ui.ctx(),"空=模型量")));});ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"商业附加 %"));ui.add(egui::TextEdit::singleline(&mut d.waste).desired_width(90.).hint_text(crate::localize::tr(ui.ctx(),"空=原材料损耗值"))).on_hover_text(crate::localize::tr(ui.ctx(),"留空沿用原材料损耗估计"));});}
                if crate::icons::action_button(ui,crate::icons::SwIcon::Trash,"从本批移除",true,false).clicked(){remove=Some(id);}
            }
        }
        if crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"预览人工计量",true,false).clicked(){preview=true;}
        if let Some(e)=&u.error{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"人工计量未通过")).on_hover_text(manual_error_ui(ui.ctx(),e,&self.doc.entities));ui.collapsing(crate::localize::tr(ui.ctx(),"错误详情"),|ui|{ui.label(manual_error_ui(ui.ctx(),e,&self.doc.entities));});}
        if let Some(ids)=add{let r=self.manual_add_ids(&ids);self.qto_cost_state.manual.error=r.err();}
        if let Some(id)=pick{self.qto_cost_state.manual.selected=Some(id);self.selected_id=Some(id);}
        if let Some(id)=remove{let u=&mut self.qto_cost_state.manual;u.draft.rows.remove(&id);u.selected=u.draft.rows.keys().next().copied();}
        if preview{self.qto_cost_state.manual.preview=None;let r=self.preview_manual();self.qto_cost_state.manual.error=r.err();}
        if let Some(p)=self.qto_cost_state.manual.preview.clone(){let valid=self.manual_current();Self::group_box(ui,crate::localize::tr(ui.ctx(),"批量候选 · 未确认"),|ui|{
            ui.label(crate::localize::tr_message(ui.ctx(),format!("{} 件 · 已计直接费",p.changes.len())));ui.strong(format!("{} → {} {}",p.old_total,p.new_total,self.cost.currency.code()));ui.small(crate::localize::tr_message(ui.ctx(),format!("原碳估算 {} tCO2e 不变（非产品EPD）",p.carbon_estimate)));
            if !p.issues.is_empty(){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("仍有 {} 项计价待核",p.issues.len())));}
            for (i,c) in p.changes.iter().enumerate(){egui::CollapsingHeader::new(&c.entity.name).id_salt(c.entity.id).default_open(i==0).show(ui,|ui|{ui.label(crate::localize::tr_message(ui.ctx(),format!("商业原量 {} → {} {}",c.before.raw_quantity,c.after.raw_quantity,c.after.unit)));ui.label(crate::localize::tr_message(ui.ctx(),format!("计费 {} → {}",c.before.billable_quantity,c.after.billable_quantity)));ui.label(crate::localize::tr_message(ui.ctx(),format!("已计金额 {} → {}",c.old_cost,c.new_cost)));ui.small(crate::localize::tr_message(ui.ctx(),format!("物理质量 {} kg 不变",c.after.mass_kg)));ui.small(crate::localize::tr_message(ui.ctx(),format!("原材料损耗估计量 {} {} 不变",c.after.model_billable_quantity.unwrap_or(c.after.billable_quantity),c.after.unit)));});}
            if !valid{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"候选已过期"));}ui.horizontal_wrapped(|ui|{commit=crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"确认整批计量",valid,false).clicked();cancel=crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消人工预览",true,false).clicked();});
        });}
        if commit{let r=self.commit_manual();self.qto_cost_state.manual.error=r.err();}
        if cancel{self.qto_cost_state.manual.preview=None;self.qto_cost_state.manual.error=None;}
    }
}

#[cfg(test)]
mod tests{
 use super::*;
 use rust_decimal_macros::dec;
 use crate::compact_ui_tests::{capture,click};
 fn fixture()->EngCraftDesktopApp{
  let mut a=EngCraftDesktopApp::blank();let src=seed::build_seed_project();
  let base=src.entities.iter().find(|e|e.category==EntityCategory::BimWall).unwrap().clone();
  let mut mat=src.property_library.get("mat-concrete-c35").unwrap().clone();mat.id="synthetic-commercial".into();mat.name="验收合成材料".into();mat.physical.density_kg_m3=dec!(2000);mat.cost.unit="m3".into();mat.cost.currency=Currency::USD;mat.cost.labor_rate=Decimal::ZERO;mat.cost.material_rate=dec!(100);mat.cost.plant_rate=Decimal::ZERO;mat.cost.subcontract_rate=Decimal::ZERO;mat.cost.wastage_pct=dec!(5);mat.carbon.embodied_carbon_kgco2e_per_unit=dec!(50);mat.custom.insert("engos.source.reference".into(),"合成验收输入：2000kg/m³；100美元/m³；原材料附加5%；碳估算因子50kgCO2e/m³，非EPD".into());a.doc.property_library.profiles.insert(mat.id.clone(),mat);
  for (i,len) in [1000,2000].into_iter().enumerate(){let mut e=base.clone();e.id=Uuid::from_u128(i as u128+17);e.name=format!("验收构件 {}",i+1);e.storey="L01".into();e.assembly_group="Commercial test".into();e.origin=FixedPoint3D::from_mm((i*3000) as i128,0,0);e.dims=ExactDimension3D::from_mm(len,1000,1000);e.cylinder=None;e.openings.clear();e.param_bindings=Default::default();e.property_overrides.clear();e.property_id=Some("synthetic-commercial".into());e.locked_by=None;if let TagClassification::Classified{ref mut pbs,ref mut cbs}=e.classification{pbs.sequence+=i as u32;cbs.unit="m3".into();cbs.composite_recipe=None;}a.doc.entities.push(e);}
  a.doc.costing_config.fee_items.clear();a.recompute_all();a.switch_module(ModuleId::Qto);a
 }
 fn input(a:&mut EngCraftDesktopApp){
  let ids=a.doc.entities.iter().map(|e|e.id).collect::<Vec<_>>();
  a.qto_cost_state.manual.filter="L01 synthetic-commercial m3".into();
  click(a,if a.ui_lang==UiLang::EnUs{"Add filtered components"}else{"添加筛中构件"});
  let d=&mut a.qto_cost_state.manual.draft;assert_eq!(d.rows.len(),2);
  d.rows.get_mut(&ids[0]).unwrap().quantity="1.2".into();d.rows.get_mut(&ids[0]).unwrap().waste="10".into();
  d.rows.get_mut(&ids[1]).unwrap().quantity="1.8".into();d.rows.get_mut(&ids[1]).unwrap().waste.clear();d.evidence="合成验收合同计量 A-17（非采购量）".into();
 }
 #[test]
 fn actual_batch_manual_review_exact_quantities_cost_mass_carbon_and_restore(){
  let mut a=fixture();let ids=a.doc.entities.iter().map(|e|e.id).collect::<Vec<_>>();let source=a.doc.entities.iter().map(eng_bundle::model_geometry_sha256).collect::<Vec<_>>();let profiles=serde_json::to_value(&a.doc.property_library).unwrap();
  assert_eq!(a.qto.total_mass_kg,dec!(6000));assert_eq!(a.qto.total_concrete_m3,dec!(3));assert_eq!(a.cost.direct_cost_total,dec!(315));
  assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.158));assert_eq!(a.cost.boq_lines.iter().map(|l|l.embodied_carbon_kgco2e).sum::<Decimal>(),dec!(157.50));
  a.ui_lang=UiLang::EnUs;click(&mut a,"Manual review");input(&mut a);let rev=a.doc.revision;let old=a.doc.entities.clone();
  click(&mut a,"Preview manual quantities");let p=a.qto_cost_state.manual.preview.as_ref().unwrap();
  assert_eq!(p.old_total,dec!(315));assert_eq!(p.new_total,dec!(321));assert_eq!(p.changes[0].before.model_quantity,Some(dec!(1)));assert_eq!(p.changes[0].after.raw_quantity,dec!(1.2));assert_eq!(p.changes[0].after.billable_quantity,dec!(1.32));assert_eq!(p.changes[1].after.billable_quantity,dec!(1.89));assert_eq!(p.carbon_estimate,dec!(0.158));assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.entities,old);
  capture(&mut a,"08B_en_batch_preview");a.ui_lang=UiLang::ZhCn;capture(&mut a,"08B_zh_batch_preview");a.ui_lang=UiLang::EnUs;
  click(&mut a,"Confirm batch");assert_eq!(a.doc.revision,rev+1);assert_eq!(a.doc.qto_audit.len(),1);assert_eq!(a.cost.direct_cost_total,dec!(321));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.158));assert_eq!(a.qto.total_mass_kg,dec!(6000));
  assert_eq!(a.qto.lines[0].model_billable_quantity,Some(dec!(1.05)));assert_eq!(a.qto.lines[1].model_billable_quantity,Some(dec!(2.10)));assert_eq!(a.cost.boq_lines[0].embodied_carbon_kgco2e,dec!(52.50));assert_eq!(a.cost.boq_lines[1].embodied_carbon_kgco2e,dec!(105));
  assert_eq!(a.doc.entities.iter().map(eng_bundle::model_geometry_sha256).collect::<Vec<_>>(),source);assert_eq!(serde_json::to_value(&a.doc.property_library).unwrap(),profiles);
  assert!(QtoCostState::export_qto_csv(&a.qto).contains("ModelMaterialWastePct,ModelAllowanceQuantity,ManualState"));assert!(QtoCostState::export_qto_csv(&a.qto).contains("合成验收合同计量 A-17"));
  assert!(a.project_csv().contains("carbon estimate basis 1.050 m3")||a.project_csv().contains("carbon estimate basis 1.05 m3"));
  click(&mut a,"Trace component");a.selected_id=Some(ids[0]);capture(&mut a,"08B_en_committed_trace");
  let packed=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&packed).unwrap().1);assert_eq!(b.cost.direct_cost_total,dec!(321));assert_eq!(b.doc.qto_audit.len(),1);assert_eq!(b.qto.total_mass_kg,dec!(6000));b.switch_module(ModuleId::Qto);b.ui_lang=UiLang::EnUs;click(&mut b,"Manual review");input(&mut b);b.qto_cost_state.manual.draft.restore=true;b.qto_cost_state.manual.draft.evidence="审计恢复模型依据 B-2".into();click(&mut b,"Preview manual quantities");assert_eq!(b.qto_cost_state.manual.preview.as_ref().unwrap().new_total,dec!(315));capture(&mut b,"08B_en_restore");click(&mut b,"Confirm batch");assert_eq!(b.doc.qto_audit.len(),2);assert_eq!(b.cost.direct_cost_total,dec!(315));assert_eq!(b.qto.total_mass_kg,dec!(6000));assert!(b.doc.entities.iter().all(|e|!e.property_overrides.contains_key(manual::KEY)));
 }
 #[test]
 fn invalid_lock_stale_conflicting_units_and_geometry_changes_are_atomic(){
  let mut a=fixture();a.ui_lang=UiLang::ZhCn;click(&mut a,"人工复核");input(&mut a);let ids=a.doc.entities.iter().map(|e|e.id).collect::<Vec<_>>();
  let start=a.doc.entities.clone();let rev=a.doc.revision;
  a.qto_cost_state.manual.draft.evidence.clear();assert!(a.preview_manual().is_err());assert_eq!(a.doc.entities,start);assert_eq!(a.doc.revision,rev);
  a.qto_cost_state.manual.draft.evidence="合成复核证据".into();a.qto_cost_state.manual.draft.rows.get_mut(&ids[0]).unwrap().quantity="-1".into();assert!(a.preview_manual().is_err());assert_eq!(a.doc.entities,start);
  a.qto_cost_state.manual.draft.rows.get_mut(&ids[0]).unwrap().quantity="1.2".into();a.doc.entities[1].locked_by=Some("fixture".into());let locked=a.doc.entities.clone();click(&mut a,"预览人工计量");assert!(a.qto_cost_state.manual.error.as_ref().unwrap().contains("锁定"));assert_eq!(a.doc.entities,locked);assert_eq!(a.doc.revision,rev);capture(&mut a,"08B_zh_locked_batch_refused");
  a.doc.entities[1].locked_by=None;a.qto_cost_state.manual.draft.rows.get_mut(&ids[0]).unwrap().unit="kg".into();assert!(a.preview_manual().is_err());a.qto_cost_state.manual.draft.rows.get_mut(&ids[0]).unwrap().unit="m3".into();
  a.preview_manual().unwrap();a.qto_cost_state.manual.draft.rows.get_mut(&ids[0]).unwrap().quantity="1.3".into();assert!(a.commit_manual().is_err());assert_eq!(a.doc.entities,start);capture(&mut a,"08B_zh_stale_preview");
  a.preview_manual().unwrap();a.commit_manual().unwrap();assert_eq!(a.doc.qto_audit.len(),1);
  a.doc.entities[0].name="改名但模型未变".into();a.recompute_all();assert_eq!(a.qto.lines[0].manual_review.as_ref().unwrap().status,"APPLIED");
  a.doc.entities[0].dims=ExactDimension3D::from_mm(1500,1000,1000);a.recompute_all();let l=&a.qto.lines[0];assert_eq!(l.manual_review.as_ref().unwrap().status,"REVIEW_REQUIRED");assert_eq!(l.raw_quantity,dec!(1.5));assert!(a.cost.pricing_issues.iter().any(|e|e.contains("重新复核")));assert_eq!(a.qto.total_mass_kg,dec!(7000));assert_eq!(a.doc.qto_audit.len(),1);
 }
 #[test]
 fn filter_scope_pagination_isolation_and_entity_reference(){
  let mut a=fixture();let base=a.doc.entities[0].clone();for i in 0..10{let mut e=base.clone();e.id=Uuid::from_u128(100+i);e.name=format!("Extra {i}");e.origin=FixedPoint3D::from_mm((i as i128+5)*3000,0,0);if let TagClassification::Classified{ref mut pbs,..}=e.classification{pbs.sequence+=100+i as u32;}a.doc.entities.push(e);}
  a.recompute_all();a.ui_lang=UiLang::EnUs;let before=a.doc.entities.clone();click(&mut a,"Quantity schedule");
  a.qto_cost_state.qto_filter="L01 synthetic-commercial m3".into();click(&mut a,"Next");assert_eq!(a.qto_cost_state.list_page,1);a.selected_id=Some(a.doc.entities[11].id);click(&mut a,"Isolate selection");assert_eq!(a.hidden_ids.len(),11);assert!(!a.hidden_ids.contains(&a.doc.entities[11].id));click(&mut a,"Show all");assert!(a.hidden_ids.is_empty());assert_eq!(a.doc.entities,before);
 }
}
