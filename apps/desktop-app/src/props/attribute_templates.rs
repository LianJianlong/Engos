//! Typed, reusable descriptive project attribute sets. No geometry, pricing or classification mutation.
use super::*;
use eng_props::attribute_template::{Assignment,Field,Kind,Template};
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
enum Scope{#[default] Current,Storey,Group,Category}
#[derive(Clone,Debug,PartialEq,Eq)]
enum Change{Create(Template),Assign{template:Template,values:Assignment,targets:Vec<(Uuid,Option<String>)>}}
#[derive(Clone,Debug,PartialEq,Eq)]
struct Candidate{revision:u32,fingerprint:String,change:Change}
#[derive(Clone,Debug,Default)]
pub(super) struct State{
 name:String,source:String,fields:Vec<Field>,field_code:String,field_name:String,kind:Kind,unit:String,required:bool,
 selected:String,values:BTreeMap<String,String>,scope:Scope,candidate:Option<Candidate>,
}
impl State{pub(super) fn pending(&self)->bool{self.candidate.is_some()}}
impl EngCraftDesktopApp{
 fn template_guard(&self,own:bool)->Result<(),String>{
  if self.doc.revision==u32::MAX||self.doc.material_audit.len()>=4096||self.material_draft_pending()||self.props_state.catalog_import.candidate.is_some()||self.collaboration_pending().iter().any(|r|!own||*r!="材料草稿"){return Err("Resolve pending work / 请先处理其他候选".into())}Ok(())
 }
 fn template_fingerprint(&self)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value((&self.doc.project_id,&self.doc.entities,&self.doc.property_library)).unwrap()).unwrap())}
 fn template_create_preview(&mut self)->Result<(),String>{
  self.template_guard(false)?;let s=&self.props_state.attribute_templates;
  if !s.field_code.trim().is_empty()||!s.field_name.trim().is_empty(){return Err("Add or clear the unfinished field / 请添加或清空未加入字段".into())}
  if self.doc.property_library.attribute_templates.len()>=128||self.doc.property_library.attribute_templates.values().any(|t|t.name.trim().eq_ignore_ascii_case(s.name.trim())){return Err("Template capacity or duplicate name / 模板上限或重名".into())}
  let t=Template{id:Uuid::new_v4().to_string(),version:1,name:s.name.trim().into(),source:s.source.trim().into(),fields:s.fields.clone()};t.validate()?;
  self.props_state.attribute_templates.candidate=Some(Candidate{revision:self.doc.revision,fingerprint:self.template_fingerprint(),change:Change::Create(t)});Ok(())
 }
 fn template_assign_preview(&mut self)->Result<(),String>{
  self.template_guard(false)?;let s=&self.props_state.attribute_templates;
  let t=self.doc.property_library.attribute_templates.get(&s.selected).ok_or("Select a template / 请选择模板")?.clone();if t.id!=s.selected||Uuid::parse_str(&t.id).is_err(){return Err("Invalid template identity / 模板身份无效".into())}
  let values=t.assignment(&s.values)?;let bytes=serde_json::to_string(&values).map_err(|e|e.to_string())?;
  let a=self.selected_id.and_then(|id|self.doc.entities.iter().find(|e|e.id==id)).ok_or("Select a source entity / 请选择源构件")?;
  if a.is_reference_geometry()||s.scope==Scope::Storey&&a.storey.trim().is_empty()||s.scope==Scope::Group&&a.assembly_group.trim().is_empty(){return Err("Reference or empty scope / 参照或空范围".into())}
  let mut targets=Vec::new();let key=t.storage_key();
  let mut ids=HashSet::new();
  for e in &self.doc.entities{
   if !ids.insert(e.id){return Err("Duplicate source ID / 重复源构件ID".into())}
   let scoped=match s.scope{Scope::Current=>e.id==a.id,Scope::Storey=>e.storey==a.storey,Scope::Group=>e.assembly_group==a.assembly_group,Scope::Category=>e.category==a.category};
   if !scoped{continue;}
   if e.locked_by.is_some()||e.is_reference_geometry(){return Err(format!("Locked or reference in scope / 范围含锁定或参照: {}",e.name))}
   let old=e.property_overrides.get(&key).cloned();
   if old.as_deref()!=Some(&bytes){targets.push((e.id,old));}
  }
  if targets.is_empty()||targets.len()>4096{return Err("No changed targets or scope too large / 无修改或范围超限".into())}
  self.props_state.attribute_templates.candidate=Some(Candidate{revision:self.doc.revision,fingerprint:self.template_fingerprint(),change:Change::Assign{template:t,values,targets}});Ok(())
 }
 fn template_confirm(&mut self)->Result<(),String>{
  self.template_guard(true)?;let c=self.props_state.attribute_templates.candidate.clone().ok_or("Preview first / 请先预览")?;
  if c.revision!=self.doc.revision||c.fingerprint!=self.template_fingerprint(){return Err("Template candidate stale / 模板候选过期".into())}
  match c.change{
   Change::Create(t)=>{self.doc.property_library.attribute_templates.insert(t.id.clone(),t.clone());self.props_state.attribute_templates.candidate=None;self.props_state.attribute_templates.selected=t.id.clone();self.props_state.attribute_templates.values.clear();self.props_state.attribute_templates.name.clear();self.props_state.attribute_templates.source.clear();self.props_state.attribute_templates.fields.clear();self.material_changed("attribute_template_create",serde_json::Value::Null,serde_json::to_value(t).unwrap(),vec![]);}
   Change::Assign{template,values,targets}=>{let key=template.storage_key();let bytes=serde_json::to_string(&values).map_err(|e|e.to_string())?;let ids=targets.iter().map(|(id,_)|*id).collect::<HashSet<_>>();
    for e in &mut self.doc.entities{if ids.contains(&e.id){e.property_overrides.insert(key.clone(),bytes.clone());}}
    self.props_state.attribute_templates.candidate=None;
    self.material_changed("attribute_template_assign",serde_json::json!({"template":template,"entries":targets}),serde_json::json!({"template":template,"values":values,"scope":"descriptive attributes only, no physical or commercial meaning"}),{let mut out=ids.into_iter().collect::<Vec<_>>();out.sort();out});
   }
  }Ok(())
 }
 pub(super) fn component_template_values(&self,e:&EngineeringEntity)->Vec<serde_json::Value>{
  e.property_overrides.iter().filter(|(k,_)|k.starts_with("engos.attributes.")).map(|(key,raw)|{
   let parsed=serde_json::from_str::<Assignment>(raw).ok();
   let t=parsed.as_ref().and_then(|v|self.doc.property_library.attribute_templates.get(&v.template_id));
   let valid=t.zip(parsed.as_ref()).is_some_and(|(t,v)|t.id==v.template_id&&Uuid::parse_str(&t.id).is_ok()&&t.storage_key()==*key&&t.assignment(&v.values).as_ref()==Ok(v));
   if valid{serde_json::json!({"status":"DESCRIPTIVE_ONLY","template":t,"assignment":parsed})}else{serde_json::json!({"status":"REVIEW_REQUIRED","key":key,"raw":raw})}
  }).collect()
 }
 pub(super) fn attribute_template_panel(&mut self,ui:&mut Ui){
  let en=self.ui_lang==UiLang::EnUs;let template_panel=egui::CollapsingHeader::new(if en{"Project attribute templates"}else{"项目属性模板"}).id_salt("project-attribute-templates").show(ui,|ui|{
   let pending=self.props_state.attribute_templates.pending();
   ui.label(if en{"Descriptive metadata only; not NRM2 or physical input"}else{"仅描述性属性，不是NRM2或物性输入"});
   ui.add_enabled_ui(!pending,|ui|{
    let s=&mut self.props_state.attribute_templates;
    ui.add(egui::TextEdit::singleline(&mut s.name).hint_text(if en{"Template name"}else{"模板名称"}));
    ui.add(egui::TextEdit::singleline(&mut s.source).hint_text(if en{"Document reference"}else{"项目文件来源"}));
    ui.add(egui::TextEdit::singleline(&mut s.field_code).hint_text(if en{"Field code (a-z,0-9,_)"}else{"字段编号(a-z,0-9,_)"}));
    ui.add(egui::TextEdit::singleline(&mut s.field_name).hint_text(if en{"Field label"}else{"字段名称"}));
    ui.horizontal_wrapped(|ui|{
     for (kind,zh,eng) in [(Kind::Text,"文字","Text"),(Kind::Decimal,"数值","Decimal"),(Kind::Boolean,"布尔","Boolean")]{ui.selectable_value(&mut s.kind,kind,if en{eng}else{zh});}
     ui.checkbox(&mut s.required,if en{"Required"}else{"必填"});
    });
    if s.kind==Kind::Decimal{ui.add(egui::TextEdit::singleline(&mut s.unit).hint_text(if en{"Unit (1 if dimensionless)"}else{"单位（无量纲1）"}));}
    if crate::icons::action_button(ui,SwIcon::InsertComponent,"添加模板字段",s.fields.len()<16&&!s.field_code.trim().is_empty()&&!s.field_name.trim().is_empty(),false).clicked(){
     let field=Field{code:s.field_code.trim().into(),name:s.field_name.trim().into(),kind:s.kind,unit:if s.kind==Kind::Decimal{s.unit.trim().into()}else{String::new()},required:s.required};
     s.fields.push(field);s.field_code.clear();s.field_name.clear();s.unit.clear();
    }
    let mut remove=None;for(i,f)in s.fields.iter().enumerate(){ui.horizontal_wrapped(|ui|{ui.label(format!("{} · {} · {} {}",f.code,f.name,match (f.kind,en){(Kind::Text,true)=>"Text",(Kind::Text,false)=>"文字",(Kind::Decimal,true)=>"Decimal",(Kind::Decimal,false)=>"数值",(Kind::Boolean,true)=>"Boolean",(Kind::Boolean,false)=>"布尔"},f.unit));if crate::icons::action_button_target(ui,SwIcon::Trash,"移除模板字段",&f.code,"×",true,false).clicked(){remove=Some(i);}});}if let Some(i)=remove{s.fields.remove(i);}
   });
   if crate::icons::action_button(ui,SwIcon::SearchGlass,"预览属性模板创建",!pending,false).clicked(){if let Err(e)=self.template_create_preview(){self.notify(e,true)}}
   ui.separator();
   ui.add_enabled_ui(!pending,|ui|{
    let s=&mut self.props_state.attribute_templates;
    let mut next=s.selected.clone();
    egui::ComboBox::from_id_salt("attribute_template_select").selected_text(self.doc.property_library.attribute_templates.get(&s.selected).map(|t|t.name.as_str()).unwrap_or(if en{"Select template"}else{"选择模板"})).show_ui(ui,|ui|for (id,t) in &self.doc.property_library.attribute_templates{ui.selectable_value(&mut next,id.clone(),&t.name);});
    if next!=s.selected{s.selected=next;s.values.clear();}
    if let Some(t)=self.doc.property_library.attribute_templates.get(&s.selected){for f in &t.fields{ui.label(format!("{} {}{}",f.name,f.unit,if f.required{" *"}else{""}));let v=s.values.entry(f.code.clone()).or_default();if f.kind==Kind::Boolean{egui::ComboBox::from_id_salt(("template_bool",&f.code)).selected_text(if v.is_empty(){"—"}else{v.as_str()}).show_ui(ui,|ui|{ui.selectable_value(v,"true".into(),"true");ui.selectable_value(v,"false".into(),"false");});}else{ui.text_edit_singleline(v);}}}
    ui.horizontal_wrapped(|ui|{for (scope,zh,eng) in [(Scope::Current,"当前","Current"),(Scope::Storey,"同楼层","Storey"),(Scope::Group,"同分组","Group"),(Scope::Category,"同类别","Category")]{ui.selectable_value(&mut s.scope,scope,if en{eng}else{zh});}});
   });
   if crate::icons::action_button(ui,SwIcon::RuleBolt,"预览属性模板赋值",!pending,false).clicked(){if let Err(e)=self.template_assign_preview(){self.notify(e,true)}}
   if let Some(c)=&self.props_state.attribute_templates.candidate{match &c.change{Change::Create(t)=>{ui.label(format!("{} · {} · {} {}",t.name,t.source,t.fields.len(),if en{"fields"}else{"字段"}));},Change::Assign{template,values,targets}=>{ui.label(format!("{} · {} {}",template.name,targets.len(),if en{"targets"}else{"构件"}));for (k,v)in &values.values{ui.label(format!("{k}: {v}"));}for(id,old)in targets.iter().take(6){let name=self.doc.entities.iter().find(|e|e.id==*id).map(|e|e.name.as_str()).unwrap_or("—");ui.label(format!("{name} · {} · {}",id,old.as_deref().unwrap_or("—")));}}}}
   ui.horizontal(|ui|{
    if crate::icons::action_button(ui,SwIcon::CheckOk,"确认属性模板事务",pending,false).clicked(){match self.template_confirm(){Ok(())=>self.notify("Attribute template committed / 属性模板已确认",false),Err(e)=>self.notify(e,true)}}
    if crate::icons::action_button(ui,SwIcon::ClearX,"取消属性模板事务",pending,false).clicked(){self.props_state.attribute_templates.candidate=None;}
   });
  });
  if template_panel.header_response.clicked(){template_panel.header_response.scroll_to_me(Some(egui::Align::TOP));}
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test]
 fn r20b_actual_typed_template_scope_lock_stale_and_ecp(){
  let mut a=EngCraftDesktopApp::blank();let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::new_v4();e.name="Source A".into();e.storey="L01".into();e.property_overrides.clear();e.dims=ExactDimension3D::from_mm(1000,1000,1000);e.openings.clear();e.cylinder=None;
  let mut b=e.clone();b.id=Uuid::new_v4();b.name="Source B".into();b.origin=FixedPoint3D::from_mm(2000,0,0);
  let mut c=b.clone();c.id=Uuid::new_v4();c.name="Other storey".into();c.storey="L02".into();c.origin=FixedPoint3D::from_mm(4000,0,0);
  a.doc.entities=vec![e.clone(),b.clone(),c.clone()];a.selected_id=Some(e.id);a.recompute_all();a.switch_module(ModuleId::Props);a.props_sync_selected_profile();
  let qty=a.qto.total_mass_kg;let geom:Vec<_>=a.doc.entities.iter().map(eng_bundle::model_geometry_sha256).collect();
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);let time=std::cell::Cell::new(0.0);let mods=std::cell::Cell::new(egui::Modifiers::NONE);
  let render=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|{time.set(time.get()+0.05);ctx.run(egui::RawInput{time:Some(time.get()),modifiers:mods.get(),screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,1100.))),events,..Default::default()},|ctx|{a.top_bar(ctx);egui::SidePanel::right("attribute-template-panel-test").exact_width(560.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|a.props_library_panel(ui));});egui::CentralPanel::default().show(ctx,|ui|show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,&a.doc.entities,&a.hidden_ids,&a.transparent_ids,a.rollback_limit,a.selected_id,None,None,None,None,true));})};
  let click=|a:&mut EngCraftDesktopApp,label:&str|{for _ in 0..15{let _=render(a,vec![]);}let o=render(a,vec![]);let p=crate::action_help::test_position(&ctx,label).or_else(||o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None})).unwrap_or_else(||panic!("Missing {label}"));for pressed in [true,false]{let _=render(a,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}};
  click(&mut a,"项目属性模板");
  for en in [false,true]{
   a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};for _ in 0..15{let _=render(&mut a,vec![]);}let p=crate::action_help::test_position(&ctx,"预览属性模板创建").expect("visible template icon");
   let h=crate::action_help::lookup("预览属性模板创建",en).unwrap();let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
   let _=render(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))]);let _=render(&mut a,vec![egui::Event::PointerMoved(p)]);for _ in 0..24{let _=render(&mut a,vec![]);}let o=render(&mut a,vec![]);assert!(labels(&o).contains(&h.title.to_owned()));
   for modifier in [egui::Modifiers{shift:true,..Default::default()},egui::Modifiers{alt:true,..Default::default()}]{mods.set(modifier);for _ in 0..12{let _=render(&mut a,vec![]);}let o=render(&mut a,vec![]);let text=labels(&o);for v in [h.function,h.steps,h.example]{assert!(text.contains(&v.to_owned()));}if modifier.alt{crate::compact_ui_tests::dump(&ctx,o,if en{"R20B_en_option_help"}else{"R20B_zh_option_help"});}mods.set(egui::Modifiers::NONE);for _ in 0..12{let _=render(&mut a,vec![]);}assert!(!labels(&render(&mut a,vec![])).contains(&h.steps.to_owned()));}
  }
  a.ui_lang=UiLang::ZhCn;
  let s=&mut a.props_state.attribute_templates;s.name="Equipment description".into();s.source="Synthetic project attribute specification R1".into();s.field_code="rated_voltage".into();s.field_name="Rated voltage label".into();s.kind=Kind::Decimal;s.unit="V".into();s.required=true;click(&mut a,"添加模板字段");
  let s=&mut a.props_state.attribute_templates;s.field_code="inspection".into();s.field_name="Inspected flag".into();s.kind=Kind::Boolean;s.required=true;click(&mut a,"添加模板字段");
  click(&mut a,"预览属性模板创建");assert!(a.material_has_pending());assert!(a.doc.property_library.attribute_templates.is_empty());click(&mut a,"取消属性模板事务");assert!(!a.material_has_pending());
  click(&mut a,"预览属性模板创建");click(&mut a,"确认属性模板事务");assert_eq!(a.doc.property_library.attribute_templates.len(),1);assert_eq!(a.doc.material_audit.len(),1);let id=a.props_state.attribute_templates.selected.clone();let key=a.doc.property_library.attribute_templates[&id].storage_key();
  let s=&mut a.props_state.attribute_templates;s.scope=Scope::Storey;s.values.insert("rated_voltage".into(),"400.00".into());
  click(&mut a,"预览属性模板赋值");assert!(!a.material_has_pending());
  a.props_state.attribute_templates.values.insert("inspection".into(),"true".into());a.doc.entities[1].locked_by=Some("reviewer".into());click(&mut a,"预览属性模板赋值");assert!(!a.material_has_pending());a.doc.entities[1].locked_by=None;
  click(&mut a,"预览属性模板赋值");assert!(a.material_has_pending());assert!(a.doc.entities.iter().all(|e|!e.property_overrides.contains_key(&key)));
  crate::compact_ui_tests::dump(&ctx,render(&mut a,vec![]),"R20B_zh_attribute_preview");a.ui_lang=UiLang::EnUs;for _ in 0..12{let _=render(&mut a,vec![]);}crate::compact_ui_tests::dump(&ctx,render(&mut a,vec![]),"R20B_en_attribute_preview");a.ui_lang=UiLang::ZhCn;
  a.doc.entities[1].locked_by=Some("reviewer".into());click(&mut a,"确认属性模板事务");assert!(a.material_has_pending());assert!(a.doc.entities.iter().all(|e|!e.property_overrides.contains_key(&key)));a.doc.entities[1].locked_by=None;
  click(&mut a,"取消属性模板事务");click(&mut a,"预览属性模板赋值");click(&mut a,"确认属性模板事务");
  for e in &a.doc.entities[..2]{let ass:Assignment=serde_json::from_str(&e.property_overrides[&key]).unwrap();assert_eq!(ass.values["rated_voltage"],"400");assert_eq!(ass.values["inspection"],"true");assert_eq!(a.component_template_values(e)[0]["status"],"DESCRIPTIVE_ONLY");}
  assert!(!a.doc.entities[2].property_overrides.contains_key(&key));assert_eq!(a.doc.entities.iter().map(eng_bundle::model_geometry_sha256).collect::<Vec<_>>(),geom);assert_eq!(a.qto.total_mass_kg,qty);assert_eq!(a.doc.material_audit.len(),2);
  let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut reopened=EngCraftDesktopApp::blank();reopened.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);assert_eq!(a.doc.property_library.attribute_templates,reopened.doc.property_library.attribute_templates);assert_eq!(a.doc.entities,reopened.doc.entities);assert_eq!(a.doc.material_audit,reopened.doc.material_audit);
  if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){std::fs::write(std::path::PathBuf::from(dir).join("R20B_actual.ecp"),bytes).unwrap();}
 }
}
