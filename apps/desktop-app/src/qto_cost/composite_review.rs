//! Explicit composite item evidence, quantity, pricing profile and carbon basis.
use super::*;
use eng_qto::composite::{self,CarbonBasis,Charge,Item,Kind,PriceBasis,Rule};
#[derive(Debug,Clone,serde::Serialize)]
struct ItemDraft{
 id:Uuid,kind:Kind,charge:Option<Charge>,cbs:String,section:String,description:String,unit:String,quantity:String,waste:String,evidence:String,
 price_confirm:bool,profile:Option<String>,price_evidence:String,price_date:String,carbon_confirm:bool,carbon_factor:String,carbon_evidence:String,included_carbon_evidence:String,
}
impl ItemDraft{
 fn blank(k:Kind)->Self{Self{id:Uuid::new_v4(),kind:k,charge:None,cbs:String::new(),section:String::new(),description:String::new(),unit:k.units()[0].into(),quantity:String::new(),waste:String::new(),evidence:String::new(),price_confirm:false,profile:None,price_evidence:String::new(),price_date:String::new(),carbon_confirm:false,carbon_factor:String::new(),carbon_evidence:String::new(),included_carbon_evidence:String::new()}}
 fn from(i:&Item)->Self{Self{id:i.id,kind:i.kind,charge:Some(i.charge),cbs:i.cbs_code.clone(),section:i.section.clone(),description:i.description.clone(),unit:i.unit.clone(),quantity:i.quantity.map(|x|x.to_string()).unwrap_or_default(),waste:i.waste_pct.map(|x|x.to_string()).unwrap_or_default(),evidence:i.evidence.clone(),price_confirm:i.price.is_some(),profile:i.price.as_ref().map(|p|p.profile_id.clone()),price_evidence:i.price.as_ref().map(|p|p.evidence.clone()).unwrap_or_default(),price_date:i.price.as_ref().map(|p|p.date.clone()).unwrap_or_default(),carbon_confirm:i.carbon.is_some(),carbon_factor:i.carbon.as_ref().map(|c|c.factor_kgco2e_per_unit.to_string()).unwrap_or_default(),carbon_evidence:i.carbon.as_ref().map(|c|c.evidence.clone()).unwrap_or_default(),included_carbon_evidence:i.included_carbon_evidence.clone().unwrap_or_default()}}
}
#[derive(Debug,Clone,serde::Serialize)]
struct Draft{entity:Uuid,recipe:String,id:Uuid,revision:u32,previous:bool,deactivate:bool,deactivate_only:bool,reviewed:bool,main_excludes:bool,boundary:String,carbon_excludes:bool,carbon_boundary:String,reason:String,items:Vec<ItemDraft>}
#[derive(Debug,Clone)]
struct Preview{sha:String,entity:EngineeringEntity,prior:Option<String>,rule:Rule,rows:Vec<eng_qto::QtoLineItem>,old_cost:Decimal,new_cost:Decimal,old_carbon:Decimal,new_carbon:Decimal,mass:Decimal,price_issues:Vec<String>,carbon_issues:Vec<String>}
#[derive(Debug,Clone,Default)]
pub(super) struct CompositeUi{selected:Option<Uuid>,item:usize,section:usize,draft:Option<Draft>,preview:Option<Preview>,error:Option<String>}
fn sha<T:serde::Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).unwrap()).unwrap())}
fn exact(s:&str)->Result<Decimal,String>{Decimal::from_str_exact(s.trim()).map_err(|_|"请填写精确十进制量、附加率或碳因子".into())}
fn label(ui:&Ui,s:&str)->String{crate::localize::tr(ui.ctx(),s).into()}
impl EngCraftDesktopApp{
 pub(crate) fn composite_pending(&self)->bool{self.qto_cost_state.composite.draft.is_some()}
 fn composite_begin(&mut self)->Result<(),String>{
  if self.composite_pending(){return Err("先确认或取消复合计量候选".into());}
  if self.opening_pending()||self.manual_pending()||self.precision_pending()||self.fee_pending()||self.price_basis_pending(){return Err("先确认或取消其他计量/计价候选".into());}
  let id=self.qto_cost_state.composite.selected.or(self.selected_id).ok_or("请选择复合清单主构件")?;
  let e=self.doc.entities.iter().find(|e|e.id==id).ok_or("构件已删除")?;
  if e.locked_by.is_some(){return Err("锁定构件不可修改复合子项".into());}
  let current_recipe=e.classification.cbs().and_then(|c|c.composite_recipe.as_ref()).cloned();
  let old_any=e.property_overrides.get(composite::KEY).map(|s|composite::decode(s)).transpose()?;
  let supported=current_recipe.as_deref().and_then(|r|composite::recipe_kinds(r,e.category));
  let retire=old_any.as_ref().is_some_and(|r|r.active&&(supported.is_none()||current_recipe.as_ref()!=Some(&r.recipe)));
  let (recipe,kinds,old)=if retire{
   let r=old_any.clone().unwrap();(r.recipe.clone(),&[][..],Some(r))
  }else{
   let recipe=current_recipe.ok_or("当前主项无复合配方")?;let kinds=supported.ok_or("当前复合配方/类别尚不受支持")?;
   (recipe.clone(),kinds,old_any.filter(|r|r.host_id==e.id&&r.recipe==recipe))
  };
  let (record,revision,mut items,mut boundary,mut main,mut cb,mut ce)=if let Some(r)=&old{
   if r.recipe!=recipe{return Err("复合清单规则、身份或主项分类已变化".into());}
   (r.id,r.revision.checked_add(1).ok_or("复合清单修订已达上限")?,r.items.iter().map(ItemDraft::from).collect::<Vec<ItemDraft>>(),r.boundary_evidence.clone(),r.main_excludes_separate,r.carbon_boundary_evidence.clone(),r.carbon_excludes_separate)
  }else{(Uuid::new_v4(),1,kinds.iter().copied().map(ItemDraft::blank).collect::<Vec<ItemDraft>>(),String::new(),false,String::new(),false)};
  if let Some(r)=&old{
   let mp=e.property_id.as_ref().and_then(|id|self.doc.property_library.get(id));
   if mp.is_none_or(|p|composite::price_hash(p)!=r.main_price_sha256){main=false;boundary.clear();}
   if mp.is_none_or(|p|composite::carbon_hash(p)!=r.main_carbon_sha256){ce=false;cb.clear();}
   for v in &mut items{if let Some(old_price)=r.items.iter().find(|i|i.id==v.id).and_then(|i|i.price.as_ref()){
    if self.doc.property_library.get(&old_price.profile_id).is_none_or(|p|composite::price_hash(p)!=old_price.profile_sha256){v.price_confirm=false;v.price_evidence.clear();v.price_date.clear();}
   }}
  }
  let d=Draft{entity:id,recipe,id:record,revision,previous:old.is_some(),deactivate:retire,deactivate_only:retire,reviewed:false,main_excludes:main,boundary,carbon_excludes:ce,carbon_boundary:cb,reason:String::new(),items};
  self.qto_cost_state.composite.selected=Some(id);self.qto_cost_state.composite.draft=Some(d);self.qto_cost_state.composite.item=0;self.qto_cost_state.composite.section=0;self.qto_cost_state.composite.preview=None;Ok(())
 }
 fn composite_signature(&self)->String{sha(&(&self.doc.project_id,self.doc.revision,&self.doc.entities,&self.doc.property_library,&self.doc.costing_config,&self.fx,&self.qto_cost_state.composite.draft))}
 fn composite_rule(&self,e:&EngineeringEntity,main:&eng_qto::QtoLineItem)->Result<Rule,String>{
  let d=self.qto_cost_state.composite.draft.as_ref().ok_or("没有复合计量候选")?;
  if d.reason.trim().is_empty()||d.reason.chars().count()>500{return Err("请填写1–500字复合计量变更原因".into());}
  if d.deactivate||d.deactivate_only{
   let mut old=composite::decode(e.property_overrides.get(composite::KEY).ok_or("没有复合清单记录可停用")?)?;
   old.active=false;old.revision=d.revision;old.reason=d.reason.trim().into();return Ok(old)
  }
  if !d.reviewed{return Err("请确认已按当前主项几何及证据重新复核".into());}
  let mut items=Vec::new();
  for v in &d.items{
   let charge=v.charge.ok_or("逐个选择子项计费处置，不使用默认假设")?;
   let separate=charge==Charge::Separate;
   let price=if separate&&v.price_confirm{
    let id=v.profile.as_ref().ok_or("请选择有效子项计价属性档案")?;
    let p=self.doc.property_library.get(id).ok_or("请选择有效子项计价属性档案")?;
    if p.validate().is_err()||p.cost.unit!=v.unit{return Err("子项计价属性档案单位不一致或无效".into());}
    Some(PriceBasis{profile_id:id.clone(),profile_sha256:composite::price_hash(p),evidence:v.price_evidence.trim().into(),date:v.price_date.trim().into()})
   }else{None};
   let carbon=if separate&&v.carbon_confirm{Some(CarbonBasis{factor_kgco2e_per_unit:exact(&v.carbon_factor)?,evidence:v.carbon_evidence.trim().into()})}else{None};
   items.push(Item{id:v.id,kind:v.kind,charge,cbs_code:v.cbs.trim().into(),section:v.section.trim().into(),description:v.description.trim().into(),unit:v.unit.clone(),quantity:if separate{Some(exact(&v.quantity)?)}else{None},waste_pct:if separate{Some(exact(&v.waste)?)}else{None},evidence:v.evidence.trim().into(),price,carbon,included_carbon_evidence:(charge==Charge::Included&&!v.included_carbon_evidence.trim().is_empty()).then(||v.included_carbon_evidence.trim().into())});
  }
  let main_profile=self.doc.property_library.get(&main.property_id).filter(|p|p.validate().is_ok()).ok_or("构件没有有效主计量行")?;
  let r=Rule{rule_version:1,id:d.id,host_id:e.id,revision:d.revision,active:true,recipe:d.recipe.clone(),host_basis_sha256:main.basis_sha256.clone(),main_profile_id:main_profile.id.clone(),main_price_sha256:composite::price_hash(main_profile),main_carbon_sha256:composite::carbon_hash(main_profile),main_excludes_separate:d.main_excludes,boundary_evidence:d.boundary.trim().into(),carbon_excludes_separate:d.carbon_excludes,carbon_boundary_evidence:d.carbon_boundary.trim().into(),reason:d.reason.trim().into(),items};
  r.validate_with_policy(e,main,self.doc.costing_config.quantity_precision.as_ref())?;Ok(r)
 }
 fn composite_preview(&mut self)->Result<(),String>{
  if self.collaboration_pending().iter().any(|r|*r!="计量规则候选"){return Err("先确认或取消其他计量/计价候选".into());}
  if self.opening_pending()||self.manual_pending()||self.precision_pending()||self.fee_pending()||self.price_basis_pending()||self.sketch_has_draft()||self.pending_sketch_edit()||self.unconfirmed_feature(){return Err("先确认或取消其他计量/计价候选".into());}
  let d=self.qto_cost_state.composite.draft.as_ref().ok_or("没有复合计量候选")?;
  let e=self.doc.entities.iter().find(|e|e.id==d.entity).ok_or("构件已删除")?;
  if e.locked_by.is_some()||self.doc.entities.iter().filter(|v|v.id==e.id).count()!=1{return Err("锁定构件或重复UUID，拒绝复合计量".into());}
  let old_q=eng_qto::run_qto_with_policy(&self.doc.entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());
  let old_cost=eng_costing::evaluate_costing(&old_q,&self.doc.property_library,&self.doc.costing_config,&self.fx);
  let main=old_q.lines.iter().find(|l|l.entity_id==e.id&&!l.is_composite_subitem).ok_or("构件没有有效主计量行")?;
  let r=self.composite_rule(e,main)?;let prior=e.property_overrides.get(composite::KEY).cloned();
  let mut candidate=e.clone();candidate.property_overrides.insert(composite::KEY.into(),serde_json::to_string(&r).map_err(|e|e.to_string())?);
  let mut items=self.doc.entities.clone();*items.iter_mut().find(|v|v.id==e.id).unwrap()=candidate.clone();
  let q=eng_qto::run_qto_with_policy(&items,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());let c=eng_costing::evaluate_costing(&q,&self.doc.property_library,&self.doc.costing_config,&self.fx);
  let rows=q.lines.iter().filter(|l|l.entity_id==e.id&&l.is_composite_subitem).cloned().collect::<Vec<_>>();
  if r.active&&rows.len()!=r.items.iter().filter(|i|i.charge==Charge::Separate).count(){return Err("复合子项候选未按证据生效".into());}
  let after=q.lines.iter().find(|l|l.entity_id==e.id&&!l.is_composite_subitem).ok_or("候选主计量行缺失")?;
  if after!=main||q.total_mass_kg!=old_q.total_mass_kg||q.total_concrete_m3!=old_q.total_concrete_m3||q.total_steel_kg!=old_q.total_steel_kg{return Err("复合子项不得改写主项或模型物理质量".into());}
  self.qto_cost_state.composite.preview=Some(Preview{sha:self.composite_signature(),entity:candidate,prior,rule:r,rows,old_cost:old_cost.direct_cost_total,new_cost:c.direct_cost_total,old_carbon:old_cost.total_embodied_carbon_tco2e,new_carbon:c.total_embodied_carbon_tco2e,mass:q.total_mass_kg,price_issues:c.pricing_issues,carbon_issues:c.carbon_issues});Ok(())
 }
 fn composite_commit(&mut self)->Result<(),String>{
  if self.opening_pending()||self.manual_pending()||self.precision_pending()||self.collaboration_pending().iter().any(|r|*r!="计量规则候选"){return Err("先确认或取消其他计量/计价候选".into());}
  let p=self.qto_cost_state.composite.preview.clone().ok_or("请先预览复合计量")?;
  if p.sha!=self.composite_signature(){return Err("复合计量候选已过期；重新预览".into());}
  if self.doc.qto_audit.len()>=4096||self.doc.revision==u32::MAX{return Err("审计/修订达到容量上限，未覆盖旧记录".into());}
  let e=self.doc.entities.iter().find(|e|e.id==p.entity.id).ok_or("构件已删除")?;
  if e.locked_by.is_some(){return Err("锁定构件不可修改复合子项".into());}
  let mut before=e.clone();before.property_overrides.remove(composite::KEY);let mut after=p.entity.clone();after.property_overrides.remove(composite::KEY);
  if before!=after||eng_bundle::model_geometry_sha256(e)!=eng_bundle::model_geometry_sha256(&p.entity){return Err("复合子项不得改写主项或模型物理质量".into());}
  let rev=self.doc.revision;let position=self.doc.entities.iter().position(|v|v.id==p.entity.id).ok_or("构件已删除")?;self.doc.entities[position]=p.entity.clone();self.recompute_all();
  for i in [7,8,9,10]{if self.doc.workflow.steps[i]==eng_bundle::StepStatus::Done{self.doc.workflow.steps[i]=eng_bundle::StepStatus::Pending;self.doc.workflow.needs_review[i]=true;}}
  self.doc.qto_audit.push(serde_json::json!({"id":Uuid::new_v4(),"operation":"composite_external_items","entity_id":p.entity.id,"revision_before":rev,"revision_after":self.doc.revision,"input_sha256":p.sha,"model_sha256":eng_bundle::model_geometry_sha256(&p.entity),"prior":p.prior,"confirmed_rule":p.rule,"rows":p.rows,"price_issues":p.price_issues,"carbon_issues":p.carbon_issues,"old_direct":p.old_cost,"new_direct":p.new_cost,"old_carbon_t":p.old_carbon,"new_carbon_t":p.new_carbon,"unchanged_model_mass_kg":p.mass}));
  self.qto_cost_state.composite.draft=None;self.qto_cost_state.composite.preview=None;self.notify("复合子项已审定并记录审计；原模型物理量不变",false);Ok(())
 }
 pub(super) fn composite_panel(&mut self,ui:&mut Ui){
  ui.small(label(ui,"仅显式项目子项依据；无默认配筋率或模板公式"));
  let hosts=self.doc.entities.iter().filter_map(|e|e.classification.cbs().and_then(|c|c.composite_recipe.as_ref()).cloned().or_else(||e.property_overrides.get(composite::KEY).and_then(|s|composite::decode(s).ok()).filter(|r|r.active).map(|r|r.recipe)).map(|r|(e.id,e.name.clone(),r))).collect::<Vec<_>>();
  if !self.composite_pending(){
   let current=self.qto_cost_state.composite.selected.or(self.selected_id);
   egui::ComboBox::from_id_salt("composite_host").selected_text(current.and_then(|id|hosts.iter().find(|e|e.0==id).map(|h|h.1.clone())).unwrap_or_else(||label(ui,"选择复合清单主构件"))).show_ui(ui,|ui|for(id,name,_)in &hosts{ui.selectable_value(&mut self.qto_cost_state.composite.selected,Some(*id),name);});
   if crate::icons::action_button(ui,crate::icons::SwIcon::TabPropertyMgr,"编辑复合子项",true,false).clicked(){self.qto_cost_state.composite.error=self.composite_begin().err();}
  }
  let selected=self.qto_cost_state.composite.selected.or(self.selected_id);
  if let Some(e)=selected.and_then(|id|self.doc.entities.iter().find(|e|e.id==id)){
   if let Some(r)=e.property_overrides.get(composite::KEY).and_then(|s|composite::decode(s).ok()){
    ui.small(format!("v{} · {}",r.revision,label(ui,if r.active{"已审定记录"}else{"复合子项停用"})));
    for l in self.qto.lines.iter().filter(|l|l.entity_id==e.id&&l.is_composite_subitem){ui.label(format!("{} · {} {}",l.description,l.billable_quantity,l.unit));}
    if r.active&&self.qto.lines.iter().find(|l|l.entity_id==e.id&&!l.is_composite_subitem).is_none_or(|main|composite::evaluate_with_policy(e,main,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref()).is_err()){ui.colored_label(SW_ERR,label(ui,"子项待重新复核；原记录保留"));}
    if r.active&&self.doc.property_library.get(&r.main_profile_id).is_none_or(|p|composite::price_hash(p)!=r.main_price_sha256)||r.active&&!r.price_current(&self.doc.property_library){ui.colored_label(SW_ERR,label(ui,"计价仍待核；非完整预算"));}
    if r.active&&self.doc.property_library.get(&r.main_profile_id).is_none_or(|p|composite::carbon_hash(p)!=r.main_carbon_sha256){ui.colored_label(SW_ERR,label(ui,"碳估算仍待核"));}
    if crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"导出复合计量依据 JSON",true,false).clicked(){
      let rows=self.qto.lines.iter().filter(|l|l.entity_id==e.id).collect::<Vec<_>>();
      let data=serde_json::json!({"project":self.doc.project_id,"revision":self.doc.revision,"entity":e.id,"rule":r,"qto_rows":rows,"audit":self.doc.qto_audit});
      let name=format!("composite-{}-R{}.json",e.id,self.doc.revision);
      let bytes=serde_json::to_vec_pretty(&data).unwrap();self.save_export_file(&name,&bytes);
    }
   }
  }
  let profiles=self.doc.property_library.profiles.values().map(|p|(p.id.clone(),p.name.clone(),p.cost.unit.clone(),p.cost.currency.code().to_owned(),p.cost.labor_rate+p.cost.material_rate+p.cost.plant_rate+p.cost.subcontract_rate)).collect::<Vec<_>>();
  let valid=self.qto_cost_state.composite.preview.as_ref().is_some_and(|p|p.sha==self.composite_signature());
  let mut preview=false;let mut commit=false;let mut cancel=false;
  let u=&mut self.qto_cost_state.composite;
  if let Some(d)=&mut u.draft{
   ui.separator();ui.label(format!("{} · v{}",d.recipe,d.revision));
   ui.horizontal_wrapped(|ui|{preview=crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"预览复合计量",true,false).clicked();commit=crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"确认复合计量",valid,false).clicked();cancel=crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消复合计量候选",true,false).clicked();});
   ui.horizontal_wrapped(|ui|for (i,name) in ["主项边界","子项计量","子项价格","子项碳","候选结果"].into_iter().enumerate(){if ui.selectable_label(u.section==i,label(ui,name)).clicked(){u.section=i;}});
   if u.section==0{
    ui.label(label(ui,"变更原因"));ui.add(egui::TextEdit::multiline(&mut d.reason).desired_rows(2));
    if d.deactivate_only{ui.colored_label(SW_ERR,label(ui,"配方已变更；仅允许停用旧子项记录"));}else if d.previous{ui.checkbox(&mut d.deactivate,label(ui,"停用已审定子项"));}
    if !d.deactivate{
     ui.checkbox(&mut d.reviewed,label(ui,"已按当前主项重新复核"));
     ui.checkbox(&mut d.main_excludes,label(ui,"主项单价不含独立子项"));ui.label(label(ui,"主项计费边界依据"));ui.add(egui::TextEdit::multiline(&mut d.boundary).desired_rows(2));
     ui.checkbox(&mut d.carbon_excludes,label(ui,"主项碳因子不含独立子项"));ui.label(label(ui,"主项碳边界依据"));ui.add(egui::TextEdit::multiline(&mut d.carbon_boundary).desired_rows(2));
    }
   }
   if !d.deactivate&&matches!(u.section,1|2|3){
    ui.horizontal_wrapped(|ui|for(i,v)in d.items.iter().enumerate(){if ui.selectable_label(u.item==i,label(ui,v.kind.label())).clicked(){u.item=i;}});
    if let Some(v)=d.items.get_mut(u.item){
     if u.section==1{
      ui.label(label(ui,"计费处置"));egui::ComboBox::from_id_salt("composite_charge").selected_text(v.charge.map(|c|label(ui,c.label())).unwrap_or_else(||label(ui,"逐项选择"))).show_ui(ui,|ui|for c in [Charge::Separate,Charge::Included,Charge::NotApplicable]{ui.selectable_value(&mut v.charge,Some(c),label(ui,c.label()));});
      ui.label(label(ui,"子项数量 / 包含依据"));ui.add(egui::TextEdit::multiline(&mut v.evidence).desired_rows(2));
      if v.charge==Some(Charge::Separate){
       ui.label("CBS");ui.text_edit_singleline(&mut v.cbs);
       ui.label(label(ui,"项目分项编码"));ui.text_edit_singleline(&mut v.section);
       ui.label(label(ui,"子项清单描述"));ui.text_edit_singleline(&mut v.description);
       ui.horizontal(|ui|{for unit in v.kind.units(){ui.selectable_value(&mut v.unit,(*unit).into(),*unit);}});
       ui.horizontal(|ui|{ui.label(label(ui,"证据数量"));ui.add(egui::TextEdit::singleline(&mut v.quantity).desired_width(80.));ui.label(&v.unit);});
       ui.horizontal(|ui|{ui.label(label(ui,"明确附加率"));ui.add(egui::TextEdit::singleline(&mut v.waste).desired_width(72.));ui.label("%");});
      }
     }else if u.section==2&&v.charge==Some(Charge::Separate){
      ui.checkbox(&mut v.price_confirm,label(ui,"确认独立子项计价依据"));
      if v.price_confirm{
       let old=v.profile.clone();
       egui::ComboBox::from_id_salt(("composite_price_profile",v.id)).selected_text(v.profile.as_ref().and_then(|id|profiles.iter().find(|p|&p.0==id).map(|p|p.1.clone())).unwrap_or_else(||label(ui,"选择计价属性档案"))).show_ui(ui,|ui|for (id,name,unit,cur,rate) in profiles.iter().filter(|p|p.2==v.unit){ui.selectable_value(&mut v.profile,Some(id.clone()),format!("{name} · {rate} {cur}/{unit}"));});
       if v.profile!=old{v.price_evidence.clear();v.price_date.clear();}
       ui.label(label(ui,"独立价格来源"));ui.add(egui::TextEdit::multiline(&mut v.price_evidence).desired_rows(2));ui.label(label(ui,"报价日期 YYYY-MM-DD"));ui.text_edit_singleline(&mut v.price_date);
      }
     }else if u.section==3&&v.charge==Some(Charge::Separate){
      ui.checkbox(&mut v.carbon_confirm,label(ui,"确认独立子项碳依据"));if v.carbon_confirm{ui.horizontal(|ui|{ui.add(egui::TextEdit::singleline(&mut v.carbon_factor).desired_width(76.));ui.label(format!("kgCO₂e/{}",v.unit));});ui.label(label(ui,"独立碳因子来源"));ui.add(egui::TextEdit::multiline(&mut v.carbon_evidence).desired_rows(2));}
     }else if u.section==3&&v.charge==Some(Charge::Included){ui.label(label(ui,"已含主项碳依据（可空）"));ui.add(egui::TextEdit::multiline(&mut v.included_carbon_evidence).desired_rows(2));}
     else{ui.small(label(ui,"先在子项计量页明确计费处置"));}
    }
   }
  }
  if preview{self.qto_cost_state.composite.preview=None;self.qto_cost_state.composite.error=self.composite_preview().err();if self.qto_cost_state.composite.preview.is_some(){self.qto_cost_state.composite.section=4;}}
  if commit{self.qto_cost_state.composite.error=self.composite_commit().err();}
  if cancel{self.qto_cost_state.composite.draft=None;self.qto_cost_state.composite.preview=None;self.qto_cost_state.composite.error=None;}
  if let Some(p)=&self.qto_cost_state.composite.preview{if self.qto_cost_state.composite.section==4{
   ui.separator();ui.strong(label(ui,"复合计量预览"));for l in &p.rows{ui.label(format!("{} · {} {}",l.description,l.billable_quantity,l.unit));}
   ui.label(format!("{}: {} → {}",label(ui,"直接费"),p.old_cost,p.new_cost));ui.label(format!("{}: {} kg",label(ui,"模型质量不变"),p.mass));ui.label(format!("{}: {} → {} tCO₂e",label(ui,"已知碳估算"),p.old_carbon,p.new_carbon));
   if !p.price_issues.is_empty(){ui.colored_label(SW_ERR,label(ui,"计价仍待核；非完整预算"));ui.collapsing(label(ui,"独立计价待核"),|ui|for e in &p.price_issues{ui.small(crate::localize::tr_message(ui.ctx(),e));});}
   if !p.carbon_issues.is_empty(){ui.colored_label(SW_ERR,label(ui,"碳估算仍待核"));ui.collapsing(label(ui,"独立碳待核"),|ui|for e in &p.carbon_issues{ui.small(crate::localize::tr_message(ui.ctx(),e));});}
  }}
  if let Some(e)=&self.qto_cost_state.composite.error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));}
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::compact_ui_tests::{capture,click};
 use rust_decimal_macros::dec;
 fn fixture()->EngCraftDesktopApp{
  let mut a=EngCraftDesktopApp::blank();let src=seed::build_seed_project();let mut e=src.entities.iter().find(|e|e.category==EntityCategory::BimColumn).unwrap().clone();
  e.id=Uuid::new_v4();e.name="Synthetic RC column 客户原名".into();e.dims=ExactDimension3D::from_mm(1000,1000,1000);e.origin=FixedPoint3D::ORIGIN;e.cylinder=None;e.openings.clear();e.param_bindings=Default::default();e.property_overrides.clear();
  let mut m=src.property_library.get("mat-concrete-c35").unwrap().clone();m.id="host-concrete".into();m.physical.density_kg_m3=dec!(2000);m.cost.unit="m3".into();m.cost.currency=Currency::USD;m.cost.labor_rate=Decimal::ZERO;m.cost.material_rate=dec!(100);m.cost.plant_rate=Decimal::ZERO;m.cost.subcontract_rate=Decimal::ZERO;m.cost.wastage_pct=Decimal::ZERO;m.carbon.embodied_carbon_kgco2e_per_unit=dec!(50);m.carbon.annual_maintenance_pct=Decimal::ZERO;e.property_id=Some(m.id.clone());a.doc.property_library.profiles.insert(m.id.clone(),m.clone());
  for(id,unit,rate)in[("ext-rebar","kg",dec!(2)),("ext-form","m2",dec!(10))]{let mut p=m.clone();p.id=id.into();p.name=id.into();p.cost.unit=unit.into();p.cost.material_rate=rate;p.carbon.embodied_carbon_kgco2e_per_unit=dec!(999);a.doc.property_library.profiles.insert(p.id.clone(),p);}
  if let TagClassification::Classified{ref mut cbs,..}=e.classification{cbs.unit="m3".into();cbs.composite_recipe=Some("rc_column_composite".into());}
  a.selected_id=Some(e.id);a.doc.entities=vec![e];a.doc.costing_config.display_currency=Currency::USD;a.doc.costing_config.fee_items.clear();a.recompute_all();a.switch_module(ModuleId::Qto);a
 }
 fn input(a:&mut EngCraftDesktopApp){
  let d=a.qto_cost_state.composite.draft.as_mut().unwrap();d.reviewed=true;d.reason="Synthetic estimate confirmation".into();d.main_excludes=true;d.boundary="Synthetic concrete rate excludes documented rebar and formwork".into();d.carbon_excludes=true;d.carbon_boundary="Synthetic host factor excludes reinforcement and formwork".into();
  for v in &mut d.items{
   let (code,section,desc,qty,waste,profile,carbon,evidence)=match v.kind{Kind::Reinforcement=>("PROJECT-R","BBS-1","Measured reinforcement","100","10","ext-rebar","1.5","Synthetic BBS R1 100kg independent of concrete geometry"),Kind::Formwork=>("PROJECT-F","FW-1","Measured formwork","4","0","ext-form","2","Synthetic formwork schedule F1 4m²"),_=>unreachable!()};
   v.charge=Some(Charge::Separate);v.cbs=code.into();v.section=section.into();v.description=desc.into();v.quantity=qty.into();v.waste=waste.into();v.evidence=evidence.into();v.profile=Some(profile.into());v.price_confirm=true;v.price_evidence="Synthetic priced estimate, not supplier quote".into();v.price_date="2026-12-29".into();v.carbon_confirm=true;v.carbon_factor=carbon.into();v.carbon_evidence="Synthetic independent carbon factor, not EPD".into();
  }
 }
 fn select(a:&mut EngCraftDesktopApp){a.switch_module(ModuleId::Qto);click(a,"复合清单子项");click(a,"编辑复合子项");assert!(a.composite_pending());}
 fn commit(a:&mut EngCraftDesktopApp){click(a,"预览复合计量");assert!(a.qto_cost_state.composite.preview.is_some(),"{:?}",a.qto_cost_state.composite.error);click(a,"确认复合计量");assert!(!a.composite_pending(),"{:?}",a.qto_cost_state.composite.error);}
 #[test]
 fn actual_composite_evidence_quantity_price_carbon_audit_vo_and_stale(){
  let mut a=fixture();assert_eq!(a.qto.lines.len(),1);assert!(!a.qto.geometry_issues.is_empty());assert_eq!(a.qto.total_mass_kg,dec!(2000));assert_eq!(a.cost.direct_cost_total,dec!(100));
  let original=a.doc.entities[0].clone();let rev=a.doc.revision;
  click(&mut a,"复合清单子项");capture(&mut a,"08C_zh_unconfirmed");click(&mut a,"编辑复合子项");capture(&mut a,"08C_zh_blank");assert!(a.collaboration_pending().contains(&"计量规则候选"));assert!(a.composite_preview().is_err());
  input(&mut a);click(&mut a,"子项计量");click(&mut a,"钢筋");assert_eq!(a.qto_cost_state.composite.section,1);capture(&mut a,"08C_zh_rebar_input");
  click(&mut a,"子项价格");capture(&mut a,"08C_zh_price_input");click(&mut a,"子项碳");capture(&mut a,"08C_zh_carbon_input");a.qto_cost_state.composite.draft.as_mut().unwrap().main_excludes=false;assert!(a.composite_preview().unwrap_err().contains("双计"));
  input(&mut a);a.qto_cost_state.composite.draft.as_mut().unwrap().items[0].unit="m3".into();assert!(a.composite_preview().is_err());a.qto_cost_state.composite.draft.as_mut().unwrap().items[0].unit="kg".into();
  a.qto_cost_state.composite.draft.as_mut().unwrap().items[0].price_confirm=false;
  click(&mut a,"预览复合计量");let p=a.qto_cost_state.composite.preview.as_ref().unwrap();assert_eq!(p.new_cost,dec!(140));assert_eq!(p.new_carbon,dec!(0.223));assert!(!p.price_issues.is_empty()&&p.carbon_issues.is_empty());capture(&mut a,"08C_zh_missing_price");
  input(&mut a);a.qto_cost_state.composite.draft.as_mut().unwrap().items[0].carbon_confirm=false;
  click(&mut a,"预览复合计量");let p=a.qto_cost_state.composite.preview.as_ref().unwrap();assert_eq!(p.new_cost,dec!(360));assert_eq!(p.new_carbon,dec!(0.058));assert!(p.price_issues.is_empty()&&!p.carbon_issues.is_empty());capture(&mut a,"08C_zh_missing_carbon");
  input(&mut a);click(&mut a,"预览复合计量");let p=a.qto_cost_state.composite.preview.as_ref().unwrap();assert_eq!(p.rows.len(),2);assert_eq!(p.new_cost,dec!(360));assert_eq!(p.new_carbon,dec!(0.223));assert_eq!(p.mass,dec!(2000));assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.entities[0],original);capture(&mut a,"08C_zh_preview");a.ui_lang=UiLang::EnUs;capture(&mut a,"08C_en_preview");a.ui_lang=UiLang::ZhCn;
  a.qto_cost_state.composite.draft.as_mut().unwrap().items[0].quantity="101".into();assert!(a.composite_commit().is_err());assert!(a.doc.qto_audit.is_empty());input(&mut a);commit(&mut a);
  assert_eq!(a.doc.revision,rev+1);assert_eq!(a.qto.lines.len(),3);assert_eq!(a.qto.total_mass_kg,dec!(2000));assert_eq!(a.qto.total_concrete_m3,dec!(1));assert_eq!(a.qto.total_steel_kg,Decimal::ZERO);assert_eq!(a.cost.direct_cost_total,dec!(360));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.223));assert!(a.cost.pricing_issues.is_empty()&&a.cost.carbon_issues.is_empty());
  let rebar=a.qto.lines.iter().find(|l|l.is_composite_subitem&&l.unit=="kg").unwrap().clone();assert_eq!(rebar.billable_quantity,dec!(110));assert!(!rebar.mass_known);assert!(rebar.model_quantity.is_none());assert_eq!(a.cost.carbon_lines.iter().find(|c|c.line_id==rebar.line_id).unwrap().factor_kgco2e_per_unit,dec!(1.5));
  let mut unchanged=a.doc.entities[0].clone();unchanged.property_overrides.remove(composite::KEY);assert_eq!(unchanged,original);assert_eq!(eng_bundle::model_geometry_sha256(&a.doc.entities[0]),eng_bundle::model_geometry_sha256(&original));
  let audit=a.audit_payload();for code in ["qto","pricing","carbon"]{assert_eq!(audit["findings"].as_array().unwrap().iter().find(|f|f["code"]==code).unwrap()["status"],if code=="carbon"{"REVIEW"}else{"PASS"}, "{}",audit);}
  capture(&mut a,"08C_zh_confirmed");let export_dir=std::env::temp_dir().join(format!("engos-08c-{}",Uuid::new_v4()));a.export_dir=export_dir.clone();click(&mut a,"导出复合计量依据 JSON");assert!(std::fs::read_dir(&export_dir).unwrap().next().is_some());std::fs::remove_dir_all(export_dir).unwrap();
  // Price/host price/host carbon changes each invalidate only their appropriate evidence.
  let saved=a.export_snapshot();
  let mut copied=a.doc.entities[0].clone();copied.id=Uuid::new_v4();let c=eng_qto::run_qto(&[copied.clone()],&a.doc.property_library);assert_eq!(c.lines.len(),1);assert!(!c.geometry_issues.is_empty(),"copied record must not reattach silently");
  let mut copied_app=EngCraftDesktopApp::blank();copied_app.replace_document(saved.clone());copied_app.doc.entities=vec![copied.clone()];copied_app.selected_id=Some(copied.id);copied_app.recompute_all();copied_app.qto_cost_state.composite.selected=Some(copied.id);copied_app.composite_begin().unwrap();let copied_draft=copied_app.qto_cost_state.composite.draft.as_ref().unwrap();assert_ne!(copied_draft.id,composite::decode(&copied.property_overrides[composite::KEY]).unwrap().id);assert!(copied_draft.items.iter().all(|i|i.charge.is_none()&&i.quantity.is_empty()));
  let mut b=EngCraftDesktopApp::blank();b.replace_document(saved.clone());b.doc.property_library.profiles.get_mut("ext-rebar").unwrap().cost.material_rate=dec!(3);b.recompute_all();assert_eq!(b.qto.lines.len(),3);assert_eq!(b.cost.direct_cost_total,dec!(140));assert_eq!(b.cost.total_embodied_carbon_tco2e,dec!(0.223));assert!(!b.cost.pricing_issues.is_empty());
  b.replace_document(saved.clone());b.doc.property_library.profiles.get_mut("host-concrete").unwrap().cost.material_rate=dec!(120);b.recompute_all();assert_eq!(b.qto.lines.len(),3);assert_eq!(b.cost.direct_cost_total,dec!(120));assert_eq!(b.cost.total_embodied_carbon_tco2e,dec!(0.223));assert!(!b.cost.pricing_issues.is_empty());
  b.replace_document(saved.clone());b.doc.property_library.profiles.get_mut("host-concrete").unwrap().carbon.embodied_carbon_kgco2e_per_unit=dec!(60);b.recompute_all();assert_eq!(b.cost.direct_cost_total,dec!(360));assert_eq!(b.cost.total_embodied_carbon_tco2e,dec!(0.06));assert!(b.cost.pricing_issues.is_empty()&&!b.cost.carbon_issues.is_empty());
  // Stable ID becomes a genuine 11 VO row; change only BBS quantity, not host.
  a.preview_vo_baseline();a.confirm_test_vo_baseline();select(&mut a);
  {let d=a.qto_cost_state.composite.draft.as_mut().unwrap();d.reason="Synthetic BBS R2 correction".into();d.reviewed=true;d.items[0].quantity="120".into();d.items[0].evidence="Synthetic BBS R2 measured 120kg".into();}
  commit(&mut a);assert_eq!(a.cost.direct_cost_total,dec!(404));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.256));assert_eq!(a.qto.lines.iter().find(|l|l.unit=="kg").unwrap().line_id,rebar.line_id);assert_eq!(a.qto.total_mass_kg,dec!(2000));
  a.switch_module(ModuleId::Phase4Vo);click(&mut a,"⚡ 核算 VO");let vo=a.vo_report.as_ref().unwrap();assert!(vo.reconciliation.pricing_complete&&vo.reconciliation.carbon_complete);assert_eq!(vo.net_vo_cost_delta,Some(dec!(44)));assert_eq!(vo.net_vo_carbon_delta_tco2e,Some(dec!(0.033)));let line=vo.reconciliation.lines.iter().find(|l|l.line_id==rebar.line_id).unwrap();assert_eq!(line.quantity_effect,Some(dec!(44)));assert_eq!(line.current.commercial_quantity,Some(dec!(132)));assert_eq!(vo.reconciliation.total_delta_residual,Some(Decimal::ZERO));capture(&mut a,"08C_zh_vo_effect");
  let raw=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,doc)=unpack_ecp_bundle(&raw).unwrap();assert_eq!(doc.qto_audit.len(),2);assert_eq!(doc.entities[0],a.doc.entities[0]);b.replace_document(doc);assert_eq!(b.cost.direct_cost_total,dec!(404));
  let previous=b.doc.entities[0].property_overrides[composite::KEY].clone();b.doc.entities[0].dims.length=FixedLength::from_mm(2000);b.recompute_all();assert_eq!(b.qto.lines.len(),1);assert_eq!(b.qto.total_mass_kg,dec!(4000));assert_eq!(b.doc.entities[0].property_overrides[composite::KEY],previous);assert!(!b.qto.geometry_issues.is_empty());b.switch_module(ModuleId::Qto);click(&mut b,"复合清单子项");capture(&mut b,"08C_zh_geometry_stale");b.doc.entities[0].locked_by=Some("Synthetic lock".into());assert!(b.composite_begin().is_err());
  b.doc.entities[0].locked_by=None;if let TagClassification::Classified{ref mut cbs,..}=b.doc.entities[0].classification{cbs.composite_recipe=None;}b.recompute_all();assert!(!b.qto.geometry_issues.is_empty());b.composite_begin().unwrap();assert!(b.qto_cost_state.composite.draft.as_ref().unwrap().deactivate_only);
  b.qto_cost_state.composite.draft.as_mut().unwrap().reason="Synthetic change to non-composite contract item".into();commit(&mut b);assert!(b.qto.geometry_issues.is_empty());assert_eq!(b.qto.lines.len(),1);assert!(!composite::decode(&b.doc.entities[0].property_overrides[composite::KEY]).unwrap().active);

 }
 #[test]
 fn slab_inclusion_and_insulated_pipe_external_quantity(){
  let mut slab=fixture();slab.doc.entities[0].category=EntityCategory::BimSlab;
  if let TagClassification::Classified{ref mut cbs,..}=slab.doc.entities[0].classification{cbs.composite_recipe=Some("rc_slab_composite".into());}
  slab.recompute_all();select(&mut slab);input(&mut slab);
  {let d=slab.qto_cost_state.composite.draft.as_mut().unwrap();let form=d.items.iter_mut().find(|i|i.kind==Kind::Formwork).unwrap();form.charge=Some(Charge::Included);d.boundary="Synthetic main rate includes formwork and excludes reinforcement".into();d.carbon_boundary="Synthetic main carbon factor includes formwork and excludes reinforcement".into();form.evidence="Synthetic quotation includes formwork in main concrete".into();form.included_carbon_evidence="Synthetic main carbon factor includes formwork; no separate carbon".into();}
  commit(&mut slab);assert_eq!(slab.qto.lines.len(),2);assert_eq!(slab.cost.direct_cost_total,dec!(320));assert_eq!(slab.cost.total_embodied_carbon_tco2e,dec!(0.215));assert!(slab.cost.pricing_issues.is_empty()&&slab.cost.carbon_issues.is_empty());
  select(&mut slab);{let d=slab.qto_cost_state.composite.draft.as_mut().unwrap();d.reviewed=true;d.reason="Synthetic confirmation revised carbon basis".into();d.items.iter_mut().find(|i|i.kind==Kind::Formwork).unwrap().included_carbon_evidence.clear();}
  commit(&mut slab);assert_eq!(slab.cost.direct_cost_total,dec!(320));assert!(slab.cost.pricing_issues.is_empty()&&!slab.cost.carbon_issues.is_empty());
  let mut pipe=fixture();let e=&mut pipe.doc.entities[0];e.category=EntityCategory::MepPipe;e.dims=ExactDimension3D::from_mm(2000,200,200);e.cylinder=Some(eng_core::ExactCylinder{outer_diameter:FixedLength::from_mm(200),wall_thickness:FixedLength::from_mm(10),length:FixedLength::from_mm(2000)});
  if let TagClassification::Classified{ref mut cbs,..}=e.classification{cbs.unit="m".into();cbs.composite_recipe=Some("mep_pipe_insulated".into());}
  let mp=pipe.doc.property_library.profiles.get_mut("host-concrete").unwrap();mp.category="StructuralSteel".into();mp.physical.density_kg_m3=dec!(7850);mp.cost.unit="m".into();mp.cost.material_rate=dec!(15);mp.carbon.embodied_carbon_kgco2e_per_unit=dec!(4);let mut p=pipe.doc.property_library.get("ext-form").unwrap().clone();p.id="ext-insulation".into();p.name="Synthetic insulation profile".into();p.category="Insulation".into();pipe.doc.property_library.profiles.insert(p.id.clone(),p);pipe.recompute_all();let mass=pipe.qto.total_mass_kg;assert_eq!(pipe.cost.direct_cost_total,dec!(30));
  select(&mut pipe);{
   let d=pipe.qto_cost_state.composite.draft.as_mut().unwrap();d.reviewed=true;d.reason="Synthetic insulated pipe evidence".into();d.main_excludes=true;d.boundary="Synthetic pipe rate excludes external insulation schedule".into();d.carbon_excludes=true;d.carbon_boundary="Synthetic pipe factor excludes insulation".into();
   assert_eq!(d.items.len(),1);let i=&mut d.items[0];assert_eq!(i.kind,Kind::Insulation);i.charge=Some(Charge::Separate);i.unit="m2".into();i.cbs="PROJECT-I".into();i.description="Measured insulation".into();i.section="INS-1".into();i.quantity="3".into();i.waste="0".into();i.evidence="Synthetic external measured insulation schedule, not assumed thickness/area".into();i.price_confirm=true;i.profile=Some("ext-insulation".into());i.price_evidence="Synthetic insulation price".into();i.price_date="2026-12-29".into();i.carbon_confirm=true;i.carbon_factor="2".into();i.carbon_evidence="Synthetic insulation carbon evidence".into();
  }
  commit(&mut pipe);assert_eq!(pipe.qto.lines.len(),2);assert_eq!(pipe.cost.direct_cost_total,dec!(60));assert_eq!(pipe.cost.total_embodied_carbon_tco2e,dec!(0.014));assert_eq!(pipe.qto.total_mass_kg,mass);assert!(pipe.cost.pricing_issues.is_empty()&&pipe.cost.carbon_issues.is_empty());
 }

 #[test]
 fn explicit_precision_external_subitem_carbon_independent_of_charge_rounding(){
  let mut a=fixture();
  let policy=eng_qto::precision::Policy{version:1,id:Uuid::new_v4(),revision:1,evidence:"Synthetic project precision".into(),units:eng_qto::precision::UNITS.into_iter().map(|u|(u.into(),eng_qto::precision::UnitPrecision{display_digits:if u=="nr"{0}else{6},bill_digits:None})).collect()};
  a.doc.costing_config.quantity_precision=Some(policy);a.doc.property_library.profiles.get_mut("ext-rebar").unwrap().cost.material_rate=dec!(1000);a.recompute_all();
  select(&mut a);input(&mut a);
  {let d=a.qto_cost_state.composite.draft.as_mut().unwrap();let r=d.items.iter_mut().find(|i|i.kind==Kind::Reinforcement).unwrap();r.quantity="0.0004".into();r.waste="0".into();r.carbon_factor="1000".into();r.evidence="Synthetic small externally verified quantity".into();}
  commit(&mut a);assert_eq!(a.qto.lines.len(),3);assert_eq!(a.cost.direct_cost_total,dec!(140.4));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.0584));
  let item=a.qto.lines.iter().find(|l|l.unit=="kg").unwrap();assert_eq!(item.billable_quantity,dec!(0.0004));assert_eq!(item.precision.as_ref().unwrap().exact_allowance,dec!(0.0004));
  // A directly loaded coarse project policy cannot price a positive independent
  // quantity at zero; it still retains the carbon and quantity evidence.
  a.doc.costing_config.quantity_precision.as_mut().unwrap().units.get_mut("kg").unwrap().bill_digits=Some(3);a.recompute_all();
  assert_eq!(a.qto.lines.len(),3);assert_eq!(a.cost.direct_cost_total,dec!(140));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.0584));assert!(!a.cost.pricing_issues.is_empty());assert!(a.cost.carbon_issues.is_empty());assert_eq!(a.qto.total_mass_kg,dec!(2000));
 }

}
