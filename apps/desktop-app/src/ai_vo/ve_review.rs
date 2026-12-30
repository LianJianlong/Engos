use super::*;
use eng_phase4::{MaterialEvidence,MaterialScreeningRequest,ParetoCandidate,run_pareto_optimization,screening_variant};
use eng_sim::{Support,StructuralLoadKind};

#[derive(Default)]
pub(crate) struct VeUi{
 target:Option<Uuid>,valuation_currency:Option<Currency>,page:usize,material_picker:Option<String>,materials:BTreeMap<String,MaterialEvidence>,edit_material:Option<String>,
 depths:String,support:Option<Support>,load_kind:Option<StructuralLoadKind>,uniform:String,point:String,gravity:Option<bool>,
 deflection:String,screen_factor:String,engineering_basis:String,budget:String,carbon:String,limits_basis:String,
 report_source:Option<String>,selected_option:Option<String>,show_preview:bool,error:Option<String>,error_form:Option<String>,selected_archive:Option<String>,
}
fn sha<T:serde::Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).unwrap()).unwrap())}
impl VeUi{
 fn form_sha(&self)->String{sha(&(&self.target,&self.valuation_currency,&self.materials,&self.depths,&self.support,&self.load_kind,&self.uniform,&self.point,&self.gravity,&self.deflection,&self.screen_factor,&self.engineering_basis,&self.budget,&self.carbon,&self.limits_basis))}
 fn set_error(&mut self,err:Option<String>){self.error_form=err.as_ref().map(|_|self.form_sha());self.error=err;}
}
fn l(ui:&egui::Ui,s:&str)->String{crate::localize::tr(ui.ctx(),s).to_string()}
fn money(v:Option<Decimal>,ui:&egui::Ui)->String{v.map(|d|d.round_dp(4).normalize().to_string()).unwrap_or_else(||l(ui,"待核"))}
fn number(ui:&mut egui::Ui,label:&str,value:&mut String,unit:&str){
 ui.horizontal_wrapped(|ui|{ui.label(l(ui,label));ui.add(egui::TextEdit::singleline(value).desired_width(80.0));ui.label(unit);});
}
fn parse(raw:&str,label:&str)->Result<Decimal,String>{Decimal::from_str_exact(raw.trim()).map_err(|_|format!("{} 必须为明确十进制",label))}
fn optional(raw:&str,label:&str)->Result<Option<Decimal>,String>{if raw.trim().is_empty(){Ok(None)}else{parse(raw,label).map(Some)}}
impl EngCraftDesktopApp{
 pub(crate) fn open_ve_input(&mut self,id:Uuid){
  if self.cad_active()||!self.doc.entities.iter().any(|e|e.id==id){self.notify("请先确认草图/模型并选择有效目标构件",true);return;}
  if let Some(old)=self.ve_state.target{if old!=id{self.notify("已有比选对象；重置输入后才能切换",true);}else if !self.ve_report_current(){self.ve_state.page=0;}}
  else{self.ve_state.target=Some(id);self.ve_state.valuation_currency=Some(self.cost.currency);self.ve_state.page=0;}
  self.navigate(ModuleId::Phase4Vo);if self.active_module==ModuleId::Phase4Vo{self.sidebar.pages[10]=1;}
 }
 fn ve_request(&self)->Result<MaterialScreeningRequest,String>{
  let u=&self.ve_state;let id=u.target.ok_or("请选择比选目标")?;
  let depths=u.depths.split(|c:char|c==','||c=='，'||c=='\n'||c==';').map(|s|parse(s,"截面高度")).collect::<Result<Vec<_>,_>>()?;
  let currency=u.valuation_currency.ok_or("比选估价币种已变；确认新币种后再运行")?;if currency!=self.cost.currency{return Err("比选估价币种已变；确认新币种后再运行".into());}
  let r=MaterialScreeningRequest{entity_id:id,valuation_currency:currency,materials:u.materials.values().cloned().collect(),depths_mm:depths,support:u.support.ok_or("请选择支承")?,load_kind:u.load_kind.ok_or("请选择均布载荷单位")?,uniform_load:parse(&u.uniform,"均布载荷")?,point_load_kn:parse(&u.point,"集中力")?,gravity:u.gravity.ok_or("明确是否计入自重")?,deflection_denominator:parse(&u.deflection,"挠度 L/n")?,screen_factor:parse(&u.screen_factor,"筛查系数")?,engineering_basis:u.engineering_basis.clone(),budget_cap:optional(&u.budget,"直接费上限")?,carbon_cap_kg:optional(&u.carbon,"碳量上限")?,limits_basis:u.limits_basis.clone()};
  let e=self.doc.entities.iter().find(|e|e.id==id).ok_or("原比选构件不存在")?;r.validate(e)?;Ok(r)
 }
 fn ve_source_for(&self,r:&MaterialScreeningRequest)->Option<String>{
  let e=self.doc.entities.iter().find(|e|e.id==r.entity_id)?;
  Some(sha(&(&self.doc.project_id,self.doc.revision,e,&self.doc.property_library,&self.doc.costing_config,&self.fx,r)))
 }
 fn ve_report_current(&self)->bool{
  let Some(p)=&self.pareto_report else{return false;};
  self.ve_request().is_ok_and(|r|r==p.request&&self.ve_source_for(&r).as_ref()==self.ve_state.report_source.as_ref())
 }
 fn run_ve_screening(&mut self)->Result<(),String>{
  if self.sketch_has_draft()||self.pending_sketch_edit()||self.unconfirmed_feature()||self.material_has_pending()||self.price_basis_pending()||self.qto_rule_pending()||self.manager.has_pending_edit(){return Err("先确认或取消当前几何/材料/计价候选".into());}
  let request=self.ve_request()?;let e=self.doc.entities.iter().find(|e|e.id==request.entity_id).ok_or("原比选构件不存在")?;
  let report=run_pareto_optimization(e,&self.doc.property_library,&self.doc.costing_config,&self.fx,&request)?;
  self.ve_state.report_source=self.ve_source_for(&request);
  self.ve_state.selected_option=report.cost_preferred.clone().or_else(||report.candidates.first().map(|c|c.option_id.clone()));
  self.pareto_report=Some(report);self.ve_state.page=1;self.ve_state.show_preview=false;self.notify("候选解析筛查完成，未改源模型；非设计认证",false);Ok(())
 }
 pub(crate) fn sort_ve_options(&mut self,carbon:bool){
  if !self.ve_report_current(){self.ve_state.page=0;self.notify("请先配置并运行有效比选",true);return;}
  if let Some(r)=&mut self.pareto_report{r.candidates.sort_by_key(|c|(!c.feasible,if carbon{c.embodied_carbon_kgco2e}else{c.direct_cost}.unwrap_or(Decimal::MAX),c.option_id.clone()));}
  self.ve_state.page=1;self.notify(if carbon{"可排名候选按碳估算升序"}else{"可排名候选按直接费升序"},false);
 }
 fn selected_ve(&self)->Option<&ParetoCandidate>{
  self.pareto_report.as_ref()?.candidates.iter().find(|c|Some(&c.option_id)==self.ve_state.selected_option.as_ref())
 }
 pub(crate) fn ve_preview_active(&self)->bool{
  self.active_module==ModuleId::Phase4Vo&&self.sidebar.pages[10]==1&&self.ve_state.show_preview&&self.ve_report_current()&&self.selected_ve().is_some_and(|c|c.structural.is_some())
 }
 pub(crate) fn ve_scene(&self)->Option<Vec<EngineeringEntity>>{
  if !self.ve_preview_active(){return None;}
  let r=self.pareto_report.as_ref()?;let c=self.selected_ve()?;
  let source=self.doc.entities.iter().find(|e|e.id==r.target_entity_id)?;
  let mut v=screening_variant(source,&c.material_id,c.section_height_mm).ok()?;
  v.color_hex=if c.feasible{"#15803d"}else{"#dc2626"}.into();
  let scene=self.doc.entities.iter().map(|e|if e.id==source.id{v.clone()}else{e.clone()}).collect();Some(scene)
 }
 pub(crate) fn ve_has_pending(&self)->bool{
  let u=&self.ve_state;
  let entered=!u.materials.is_empty()||u.support.is_some()||u.load_kind.is_some()||u.gravity.is_some()||[&u.depths,&u.uniform,&u.point,&u.deflection,&u.screen_factor,&u.engineering_basis,&u.budget,&u.carbon,&u.limits_basis].iter().any(|s|!s.trim().is_empty());
  if !entered{return false;}
  !(self.ve_report_current()&&self.doc.ve_records.iter().any(|v|v["body"]["source_sha256"].as_str()==u.report_source.as_deref()&&v["sha256"].as_str()==Some(sha(&v["body"]).as_str())))
 }
 fn ve_freeze(&mut self)->Result<(),String>{
  if self.sketch_has_draft()||self.pending_sketch_edit()||self.unconfirmed_feature()||self.material_has_pending()||self.price_basis_pending()||self.qto_rule_pending()||self.manager.has_pending_edit(){return Err("先确认或取消当前几何/材料/计价候选".into());}
  if !self.ve_report_current(){return Err("比选输入或来源已变；重新筛查".into());}
  if self.doc.ve_records.len()>=128{return Err("比选档案已达128份上限，旧记录保留".into());}
  let r=self.pareto_report.as_ref().unwrap();
  let body=serde_json::json!({"id":Uuid::new_v4(),"recorded_at":Utc::now().to_rfc3339(),"project_id":self.doc.project_id,"revision":self.doc.revision,"source_sha256":self.ve_state.report_source,"report":r,"status":if r.cost_preferred.is_some(){"SCREENING_ESTIMATE"}else{"NO_ELIGIBLE_OPTION"}});
  if serde_json::to_vec(&body).map_err(|e|e.to_string())?.len()>8*1024*1024{return Err("比选档案超过8MiB；减少候选".into());}
  self.ve_state.selected_archive=body["id"].as_str().map(str::to_owned);self.doc.ve_records.push(serde_json::json!({"sha256":sha(&body),"body":body}));self.doc.updated_at=Utc::now();self.ve_state.page=2;self.ve_state.show_preview=false;self.notify("已冻结比选估算；未改源模型",false);Ok(())
 }
 pub(crate) fn ve_task_summary(&mut self,ui:&mut egui::Ui){
  if crate::icons::action_button(ui,SwIcon::ParetoChart,"配置材料与截面比选",true,false).clicked(){if let Some(id)=self.selected_id{self.open_ve_input(id);}}
  if let Some(r)=&self.pareto_report{
   if !self.ve_report_current(){ui.colored_label(SW_ERR,l(ui,"比选输入或来源已变；重新筛查"));return;}
   ui.label(format!("{}: {}",l(ui,"候选数量"),r.candidates.len()));for c in r.candidates.iter().take(10){ui.label(format!("{} · {} · {} mm · {} {} · {} kg",c.option_id,c.material_name,c.section_height_mm,r.currency,money(c.direct_cost,ui),money(c.embodied_carbon_kgco2e,ui)));}
  }
 }
 pub(crate) fn ve_panel(&mut self,ui:&mut egui::Ui){
  if self.ve_state.error_form.as_ref().is_some_and(|s|s!=&self.ve_state.form_sha()){self.ve_state.set_error(None);}
  ui.horizontal_wrapped(|ui|{for (i,name) in [(0,"比选参数"),(1,"候选结果"),(2,"比选档案")]{if ui.selectable_label(self.ve_state.page==i,l(ui,name)).clicked(){self.ve_state.page=i;if i!=1{self.ve_state.show_preview=false;}}}});
  ui.small(l(ui,"仅实心矩形单跨钢梁解析；非专业认证"));
  if self.ve_state.page==0{
   let source=self.ve_state.target.and_then(|id|self.doc.entities.iter().find(|e|e.id==id));
   if let Some(e)=source{ui.strong(&e.name);ui.small(format!("L {} × B {} × H {} mm",e.dims.length.to_decimal_mm(),e.dims.width.to_decimal_mm(),e.dims.height.to_decimal_mm()));}
   else{ui.small(l(ui,"请选择比选目标"));}
   if self.ve_state.target.is_none()&&crate::icons::action_button(ui,SwIcon::TreePart,"配置当前构件",true,false).clicked(){if let Some(id)=self.selected_id{self.open_ve_input(id);}}
   if self.ve_state.target.is_some()&&crate::icons::action_button(ui,SwIcon::RebuildTrafficLight,"重置比选输入",true,false).clicked(){let id=self.selected_id;self.ve_state=Default::default();self.pareto_report=None;if let Some(id)=id{self.open_ve_input(id);}}
   if self.ve_state.target.is_none(){return;}
   let u=&mut self.ve_state;
   egui::ComboBox::from_id_salt("ve-support").selected_text(u.support.map(|v|l(ui,match v{Support::Simple=>"简支",Support::Cantilever=>"悬臂",Support::FixedEnds=>"两端固定"})).unwrap_or_else(||l(ui,"请选择支承"))).show_ui(ui,|ui|{
    for (v,s) in [(Support::Simple,"简支"),(Support::Cantilever,"悬臂"),(Support::FixedEnds,"两端固定")]{ui.selectable_value(&mut u.support,Some(v),l(ui,s));}
   });
   egui::ComboBox::from_id_salt("ve-load-kind").selected_text(u.load_kind.map(|v|match v{StructuralLoadKind::LineKnm=>"kN/m",StructuralLoadKind::PressureKnm2=>"kN/m²"}.to_owned()).unwrap_or_else(||l(ui,"请选择均布载荷单位"))).show_ui(ui,|ui|{for (v,s) in [(StructuralLoadKind::LineKnm,"kN/m"),(StructuralLoadKind::PressureKnm2,"kN/m²")]{ui.selectable_value(&mut u.load_kind,Some(v),s);}});
   number(ui,"均布载荷",&mut u.uniform,match u.load_kind{Some(StructuralLoadKind::LineKnm)=>"kN/m",Some(StructuralLoadKind::PressureKnm2)=>"kN/m²",None=>"—"});
   number(ui,match u.support{Some(Support::Cantilever)=>"自由端集中力",Some(Support::Simple|Support::FixedEnds)=>"跨中集中力",None=>"集中力（先选支承）"},&mut u.point,"kN");
   ui.horizontal(|ui|{ui.label(l(ui,"自重"));for (v,s) in [(true,"计入"),(false,"不计入")]{ui.selectable_value(&mut u.gravity,Some(v),l(ui,s));}});
   number(ui,"挠度 L/n",&mut u.deflection,"n");number(ui,"筛查系数",&mut u.screen_factor,"");
   ui.label(l(ui,"支承与荷载依据"));ui.add(egui::TextEdit::singleline(&mut u.engineering_basis).desired_width(230.));
   ui.label(l(ui,"候选高度（逗号分隔，mm）"));ui.add(egui::TextEdit::singleline(&mut u.depths).desired_width(230.));
   let names=self.doc.property_library.profiles.values().map(|p|(p.id.clone(),p.name.clone())).collect::<Vec<_>>();
   egui::ComboBox::from_id_salt("ve-materials").selected_text(u.material_picker.as_ref().and_then(|id|names.iter().find(|(k,_)|k==id).map(|(_,n)|n.clone())).unwrap_or_else(||l(ui,"选择候选材料"))).show_ui(ui,|ui|{for (id,name) in &names{ui.selectable_value(&mut u.material_picker,Some(id.clone()),name);}});
   if crate::icons::action_button(ui,SwIcon::InsertComponent,"加入候选材料",true,false).clicked(){if let Some(id)=u.material_picker.clone(){if u.materials.len()<8||u.materials.contains_key(&id){u.materials.entry(id.clone()).or_insert_with(||MaterialEvidence{material_id:id.clone(),physical_basis:String::new(),price_basis:String::new(),price_date:String::new(),carbon_basis:String::new()});u.edit_material=Some(id);}else{u.set_error(Some("最多8种候选材料".into()));}}else{u.set_error(Some("选择候选材料".into()));}}
   for id in u.materials.keys(){let name=names.iter().find(|(k,_)|k==id).map(|(_,n)|n.as_str()).unwrap_or(id);if ui.selectable_label(Some(id)==u.edit_material.as_ref(),name).clicked(){u.edit_material=Some(id.clone());}}
   if let Some(id)=u.edit_material.clone(){if let Some(m)=u.materials.get_mut(&id){
    ui.label(l(ui,"材料性能依据"));ui.add(egui::TextEdit::singleline(&mut m.physical_basis).desired_width(230.));
    ui.label(l(ui,"价格来源"));ui.add(egui::TextEdit::singleline(&mut m.price_basis).desired_width(230.));
    ui.label(l(ui,"报价日期 YYYY-MM-DD"));ui.add(egui::TextEdit::singleline(&mut m.price_date).desired_width(150.));
    ui.label(l(ui,"碳因子依据"));ui.add(egui::TextEdit::singleline(&mut m.carbon_basis).desired_width(230.));
    if crate::icons::action_button(ui,SwIcon::Trash,"移除候选材料",true,false).clicked(){u.materials.remove(&id);u.edit_material=None;}
   }}
   if u.valuation_currency!=Some(self.cost.currency){
    ui.colored_label(SW_ERR,l(ui,"比选估价币种已变；确认新币种后再运行"));
    if crate::icons::action_button(ui,SwIcon::CurrencyFx,"采用当前币种并清空旧预算上限",true,false).clicked(){u.valuation_currency=Some(self.cost.currency);u.budget.clear();}
   }
   number(ui,"直接费上限（可空）",&mut u.budget,u.valuation_currency.map(|v|v.code()).unwrap_or("—"));number(ui,"碳量上限（可空）",&mut u.carbon,"kgCO2e");
   if !u.budget.trim().is_empty()||!u.carbon.trim().is_empty(){ui.label(l(ui,"目标限值依据"));ui.text_edit_singleline(&mut u.limits_basis);}
   if crate::icons::action_button(ui,SwIcon::Play,"运行帕累托材料比选 (选中构件)",true,false).clicked(){let err=self.run_ve_screening().err();self.ve_state.set_error(err);}
  }else if self.ve_state.page==1{
   let current=self.ve_report_current();
   if let Some(r)=&self.pareto_report{
    if !current{ui.colored_label(SW_ERR,l(ui,"比选输入或来源已变；重新筛查"));}
    ui.label(format!("{}: {} / {}",l(ui,"可排名候选"),r.candidates.iter().filter(|c|c.feasible).count(),r.candidates.len()));
    ui.label(format!("{}: {}",l(ui,"成本优先候选"),r.cost_preferred.as_deref().unwrap_or("—")));
    ui.label(format!("{}: {}",l(ui,"低碳优先候选"),r.carbon_preferred.as_deref().unwrap_or("—")));
    let mut sort=None;ui.horizontal(|ui|{if crate::icons::action_button(ui,SwIcon::CostingBoq,"成本优先",true,false).clicked(){sort=Some(false);}if crate::icons::action_button(ui,SwIcon::CarbonLeaf,"低碳优先",true,false).clicked(){sort=Some(true);}});
    egui::ScrollArea::vertical().id_salt("ve-candidates").max_height(220.).show(ui,|ui|{for c in &r.candidates{ui.push_id(&c.option_id,|ui|{let s=if c.feasible{if c.is_pareto_optimal{"非支配候选"}else{"可排名"}}else{"待核/不满足"};if ui.selectable_label(self.ve_state.selected_option.as_ref()==Some(&c.option_id),format!("{} · {} mm · {}",c.option_id,c.section_height_mm,l(ui,s))).clicked(){self.ve_state.selected_option=Some(c.option_id.clone());self.vp.fit_next=true;}});}});
    if let Some(c)=self.selected_ve().cloned(){
     ui.separator();ui.strong(&c.material_name);
     ui.label(format!("{}: {}",l(ui,"物理质量"),money(c.physical_mass_kg,ui))+" kg");
     ui.label(format!("{}: {} {}",l(ui,"商业量"),money(c.commercial_quantity,ui),c.unit.as_deref().unwrap_or("—")));
     ui.label(format!("{}: {} {}",l(ui,"直接费"),r.currency,money(c.direct_cost,ui)));
     ui.label(format!("{}: {} kgCO2e",l(ui,"碳估算"),money(c.embodied_carbon_kgco2e,ui)));
     if let (Some(currency),Some(rate))=(&c.source_currency,c.source_rate){ui.small(format!("{}: {} {} · FX {}",l(ui,"源费率"),currency,rate,money(c.applied_fx,ui)));}
     if let Some(f)=c.carbon_factor{ui.small(format!("{}: {} kg/{} × {}",l(ui,"碳因子"),f,c.unit.as_deref().unwrap_or(""),money(c.carbon_quantity,ui)));}
     if let Some(t)=&c.structural{ui.colored_label(if c.structural_passed{SW_OK}else{SW_ERR},l(ui,if c.structural_passed{"解析筛查通过"}else{"解析筛查未通过"}));
      ui.small(format!("{}: {} / {} MPa",l(ui,"弯曲应力"),money(Some(t.peak_bending_mpa),ui),money(Some(t.allowable_bending_mpa),ui)));
      ui.small(format!("{}: {} / {} MPa",l(ui,"剪应力"),money(Some(t.peak_shear_mpa),ui),money(Some(t.allowable_shear_mpa),ui)));
      ui.small(format!("{}: {} / {} mm",l(ui,"最大挠度"),money(Some(t.peak_deflection_mm),ui),money(Some(t.allowable_deflection_mm),ui)));
     }
     ui.add_enabled_ui(current&&c.structural.is_some(),|ui|{ui.checkbox(&mut self.ve_state.show_preview,l(ui,"只读候选预览，未改模型")).on_hover_text(l(ui,"候选仅作显示，不写入原模型"));});
     if !current||c.structural.is_none(){self.ve_state.show_preview=false;}
     for reason in &c.reasons{let e=crate::localize::tr_message(ui.ctx(),reason);let e=if e==*reason{crate::localize::tr_engine(ui.ctx(),reason)}else{e};ui.colored_label(SW_ERR,e);}
    }
    if let Some(sort)=sort{self.sort_ve_options(sort);}
   }else{ui.small(l(ui,"请先配置并运行有效比选"));}
   if crate::icons::action_button(ui,SwIcon::SaveDisk,"冻结比选估算",current,false).clicked(){let err=self.ve_freeze().err();self.ve_state.set_error(err);}
  }else{
   ui.label(format!("{}: {}",l(ui,"比选档案"),self.doc.ve_records.len()));
   for v in &self.doc.ve_records{let id=v["body"]["id"].as_str().unwrap_or("").to_owned();if ui.selectable_label(Some(&id)==self.ve_state.selected_archive.as_ref(),format!("R{} · {}",v["body"]["revision"],id.get(..8).unwrap_or(&id))).clicked(){self.ve_state.selected_archive=Some(id.clone());}}
   if let Some(v)=self.doc.ve_records.iter().find(|v|v["body"]["id"].as_str()==self.ve_state.selected_archive.as_deref()){
    let valid=v["sha256"].as_str()==Some(sha(&v["body"]).as_str());
    let source=serde_json::from_value::<MaterialScreeningRequest>(v["body"]["report"]["request"].clone()).ok().and_then(|r|self.ve_source_for(&r));
    ui.colored_label(if valid{SW_OK}else{SW_ERR},l(ui,if valid{"档案摘要一致"}else{"档案摘要异常"}));ui.small(l(ui,if source.as_deref()==v["body"]["source_sha256"].as_str(){"当前证据一致"}else{"历史版本；来源已变更"}));
    if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出冻结比选 JSON",valid,false).clicked(){if let Some(id)=v["body"]["id"].as_str().and_then(|s|Uuid::parse_str(s).ok()){let bytes=serde_json::to_vec_pretty(v).unwrap();self.save_export_file(&format!("VE-{id}.json"),&bytes);}}
   }
  }
  if let Some(e)=&self.ve_state.error{
   let msg=if let Some(field)=e.strip_suffix(" 必须为明确十进制"){format!("{}: {}",l(ui,field),l(ui,"必须为明确十进制"))}else{crate::localize::tr_message(ui.ctx(),e)};
   ui.colored_label(SW_ERR,msg);
  }
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::compact_ui_tests::{capture,click,full_click};
 use rust_decimal_macros::dec;
 fn fixture()->EngCraftDesktopApp{
  let mut a=EngCraftDesktopApp::blank();let src=seed::build_seed_project();let mut e=src.entities.iter().find(|e|e.property_id.as_deref()==Some("mat-steel-s355")&&e.classification.is_classified()).unwrap_or_else(||src.entities.iter().find(|e|e.category==EntityCategory::BimWall).unwrap()).clone();e.category=EntityCategory::BimBeam;
  e.id=Uuid::new_v4();e.name="Synthetic test beam".into();e.dims=ExactDimension3D::from_mm(4000,200,150);e.origin=FixedPoint3D::ORIGIN;e.cylinder=None;e.openings.clear();e.param_bindings=Default::default();e.property_overrides.clear();
  for (id,price,carbon) in [("synthetic-steel-a",dec!(2),dec!(1.5)),("synthetic-steel-b",dec!(3),dec!(1)),("synthetic-steel-c",dec!(1),dec!(0.5))]{
   let mut m=src.property_library.get("mat-steel-s355").unwrap().clone();m.id=id.into();m.name=id.into();m.physical.density_kg_m3=dec!(7850);m.physical.youngs_modulus_mpa=dec!(210000);m.physical.yield_strength_mpa=dec!(355);m.cost.unit="kg".into();m.cost.currency=Currency::USD;m.cost.labor_rate=Decimal::ZERO;m.cost.material_rate=price;m.cost.plant_rate=Decimal::ZERO;m.cost.subcontract_rate=Decimal::ZERO;m.cost.wastage_pct=Decimal::ZERO;m.carbon.embodied_carbon_kgco2e_per_unit=carbon;m.custom.insert("engos.source.reference".into(),"Synthetic beam acceptance, not product certification".into());a.doc.property_library.profiles.insert(m.id.clone(),m);
  }
  e.property_id=Some("synthetic-steel-a".into());if let TagClassification::Classified{ref mut cbs,..}=e.classification{cbs.unit="kg".into();cbs.composite_recipe=None;}
  a.selected_id=Some(e.id);a.doc.entities=vec![e];a.doc.costing_config.display_currency=Currency::USD;a.doc.costing_config.fee_items.clear();a.recompute_all();a.switch_module(ModuleId::Phase4Vo);a
 }
 fn input(a:&mut EngCraftDesktopApp){
  let u=&mut a.ve_state;u.support=Some(Support::Simple);u.load_kind=Some(StructuralLoadKind::LineKnm);u.uniform="2".into();u.point="4".into();u.gravity=Some(false);u.deflection="2000".into();u.screen_factor="1.5".into();u.engineering_basis="Synthetic simple beam q=2 kN/m, P=4 kN center, no self-weight; screen L/2000".into();u.depths="100,200".into();
  for id in ["synthetic-steel-a","synthetic-steel-b","synthetic-steel-c"]{
   a.ve_state.material_picker=Some(id.into());click(a,"加入候选材料");let m=a.ve_state.materials.get_mut(id).unwrap();m.physical_basis="Synthetic mechanical inputs".into();m.price_basis="Synthetic quote USD/kg".into();m.price_date="2026-12-29".into();if id!="synthetic-steel-c"{m.carbon_basis="Synthetic carbon factor kg/kg, not EPD".into();}
  }
 }
 fn near(a:Decimal,b:Decimal){assert!((a-b).abs()<dec!(0.00001),"{a} vs {b}");}
 #[test]
 fn actual_user_input_material_screening_tradeoff_preview_and_archive(){
  let mut a=fixture();let id=a.doc.entities[0].id;let es=a.doc.entities.clone();let qty=a.qto.lines.clone();let cost=sha(&a.cost.boq_lines);let rev=a.doc.revision;
  click(&mut a,"材料比选");click(&mut a,"配置当前构件");assert_eq!(a.ve_state.target,Some(id));assert!(a.ve_state.uniform.is_empty()&&a.ve_state.screen_factor.is_empty()&&a.ve_state.materials.is_empty());assert!(a.pareto_report.is_none());capture(&mut a,"11B_zh_blank_input");
  click(&mut a,"运行帕累托材料比选 (选中构件)");assert!(a.pareto_report.is_none());assert!(a.ve_state.error.is_some());input(&mut a);assert!(a.ve_has_pending());capture(&mut a,"11B_zh_configured_input");click(&mut a,"运行帕累托材料比选 (选中构件)");
  let r=a.pareto_report.as_ref().unwrap();assert_eq!(r.candidates.len(),6);let ca=r.candidates.iter().find(|c|c.material_id=="synthetic-steel-a"&&c.section_height_mm==dec!(200)).unwrap();let cb=r.candidates.iter().find(|c|c.material_id=="synthetic-steel-b"&&c.section_height_mm==dec!(200)).unwrap();let thin=r.candidates.iter().find(|c|c.material_id=="synthetic-steel-a"&&c.section_height_mm==dec!(100)).unwrap();let unverified=r.candidates.iter().find(|c|c.material_id=="synthetic-steel-c"&&c.section_height_mm==dec!(200)).unwrap();
  assert!(ca.feasible&&cb.feasible&&ca.is_pareto_optimal&&cb.is_pareto_optimal,"{ca:?} {cb:?}");assert_eq!(ca.physical_mass_kg,Some(dec!(1256)));assert_eq!(ca.direct_cost,Some(dec!(2512)));assert_eq!(ca.embodied_carbon_kgco2e,Some(dec!(1884)));assert_eq!(ca.carbon_quantity,Some(dec!(1256)));assert_eq!(ca.carbon_factor,Some(dec!(1.5)));assert!(ca.material_snapshot.is_some());assert_eq!(cb.direct_cost,Some(dec!(3768)));assert_eq!(cb.embodied_carbon_kgco2e,Some(dec!(1256)));
  near(ca.structural.as_ref().unwrap().peak_bending_mpa,dec!(6));near(ca.structural.as_ref().unwrap().peak_deflection_mm,dec!(0.4285714286));near(thin.structural.as_ref().unwrap().peak_deflection_mm,dec!(3.4285714286));assert_eq!(thin.structural.as_ref().unwrap().allowable_deflection_mm,dec!(2));assert!(!thin.feasible&&!thin.structural_passed);assert!(unverified.structural_passed&&unverified.pricing_complete&&!unverified.carbon_complete&&!unverified.feasible);assert!(unverified.embodied_carbon_kgco2e.is_none());assert_eq!(r.cost_preferred.as_ref(),Some(&ca.option_id));assert_eq!(r.carbon_preferred.as_ref(),Some(&cb.option_id));let ca_id=ca.option_id.clone();let cb_id=cb.option_id.clone();let thin_id=thin.option_id.clone();
  capture(&mut a,"11B_zh_results");a.ui_lang=UiLang::EnUs;capture(&mut a,"11B_en_results");a.ui_lang=UiLang::ZhCn;
  click(&mut a,&format!("{thin_id} · 100 mm · 待核/不满足"));capture(&mut a,"11B_zh_thin_fail");
  click(&mut a,&format!("{ca_id} · 200 mm · 非支配候选"));click(&mut a,"只读候选预览，未改模型");assert!(a.ve_preview_active());assert_eq!(a.ve_scene().unwrap()[0].dims.height,FixedLength::from_mm(200));assert_eq!(a.doc.entities,es);assert_eq!(a.qto.lines,qty);assert_eq!(sha(&a.cost.boq_lines),cost);assert_eq!(a.doc.revision,rev);capture(&mut a,"11B_zh_hypothetical_preview");
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"低碳优先");assert_eq!(a.pareto_report.as_ref().unwrap().candidates[0].option_id,cb_id);
  a.ve_state.uniform="3".into();assert!(!a.ve_preview_active());assert!(a.ve_freeze().is_err());a.ve_state.uniform="2".into();assert!(a.ve_report_current());
  click(&mut a,"冻结比选估算");assert_eq!(a.doc.ve_records.len(),1);assert!(!a.ve_has_pending());assert!(!a.ve_preview_active());let archived=a.doc.ve_records[0].clone();assert_eq!(archived["sha256"].as_str(),Some(sha(&archived["body"]).as_str()));assert_eq!(a.doc.entities,es);capture(&mut a,"11B_zh_frozen");
  let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);assert_eq!(b.doc.ve_records[0],archived);assert_eq!(b.doc.entities,es);assert!(b.pareto_report.is_none());assert_eq!(b.doc.revision,rev);
 }
 #[test]
 fn invalid_material_fx_caps_zero_load_and_source_geometry_are_not_ranked(){
  let mut a=fixture();a.open_ve_input(a.doc.entities[0].id);input(&mut a);let mut r=a.ve_request().unwrap();
  r.depths_mm=vec![dec!(200)];r.budget_cap=Some(dec!(3000));r.carbon_cap_kg=Some(dec!(1500));r.limits_basis="Synthetic competing limits".into();
  let src=a.doc.entities[0].clone();let mut wrong_currency=a.doc.costing_config.clone();wrong_currency.display_currency=Currency::EUR;assert!(run_pareto_optimization(&src,&a.doc.property_library,&wrong_currency,&a.fx,&r).is_err());let rep=run_pareto_optimization(&src,&a.doc.property_library,&a.doc.costing_config,&a.fx,&r).unwrap();assert!(rep.cost_preferred.is_none()&&rep.carbon_preferred.is_none());assert!(rep.candidates.iter().all(|c|!c.feasible));
  r.budget_cap=None;r.carbon_cap_kg=None;r.uniform_load=Decimal::ZERO;r.point_load_kn=Decimal::ZERO;r.gravity=false;let rep=run_pareto_optimization(&src,&a.doc.property_library,&a.doc.costing_config,&a.fx,&r).unwrap();assert!(rep.candidates.iter().all(|c|!c.feasible&&c.safety_factor.is_none()));
  r.uniform_load=dec!(2);r.point_load_kn=dec!(4);a.doc.property_library.profiles.get_mut("synthetic-steel-a").unwrap().cost.currency=Currency::EUR;let rep=run_pareto_optimization(&src,&a.doc.property_library,&a.doc.costing_config,&a.fx,&r).unwrap();let ca=&rep.candidates[0];assert!(ca.direct_cost.is_none()&&ca.embodied_carbon_kgco2e==Some(dec!(1884))&&!ca.feasible);
  r.materials[1].price_date="2026-02-31".into();let rep=run_pareto_optimization(&src,&a.doc.property_library,&a.doc.costing_config,&a.fx,&r).unwrap();assert!(rep.candidates[1].direct_cost.is_none()&&rep.candidates[1].carbon_complete);
  let mut stale=src.clone();stale.property_overrides.insert("cad.source_sketch_stale".into(),"true".into());let rep=run_pareto_optimization(&stale,&a.doc.property_library,&a.doc.costing_config,&a.fx,&r).unwrap();assert!(rep.candidates.iter().all(|c|c.structural.is_none()&&!c.feasible));
  let mut layered=src.clone();layered.property_overrides.insert("engcraft.profile.v1".into(),"[]".into());assert!(screening_variant(&layered,"synthetic-steel-a",dec!(200)).is_err());
  r.depths_mm=vec![dec!(200),dec!(200)];assert!(run_pareto_optimization(&src,&a.doc.property_library,&a.doc.costing_config,&a.fx,&r).is_err());
 }
}
