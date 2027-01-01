//! Strict additive or explicitly reviewed source-version material catalog import. Source metadata is a declaration, not certification.
use super::*;
use std::io::Read;
const MAX_BYTES:usize=1024*1024;
const MAX_ROWS:usize=128;
const SOURCE_KEY:&str="engos.source.import_catalog_source";
const VERSION_KEY:&str="engos.source.import_catalog_version";
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
enum ImportMode{#[default] Add,Revision}
#[derive(Clone,Debug,Default)]
pub(super) struct State{
    path:String,
    query:String,
    mode:ImportMode,
    pub(super) candidate:Option<Candidate>,
}
#[derive(Clone,Debug,PartialEq,Eq,serde::Deserialize,serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Catalog{
    schema:String,
    source:String,
    version:String,
    profiles:Vec<PropertyProfile>,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Candidate{
    path:String, filename:String, sha:String, revision:u32, source_fingerprint:String,
    catalog:Catalog,mode:ImportMode,before:Vec<PropertyProfile>,after:Vec<PropertyProfile>,targets:Vec<Uuid>,
    old_totals:[Decimal;3],new_totals:[Decimal;3],issues:Vec<String>,
}
fn diff_values(path:&str,a:&serde_json::Value,b:&serde_json::Value,out:&mut Vec<(String,serde_json::Value,serde_json::Value)>){
    if a==b{return}
    if let (Some(a),Some(b))=(a.as_object(),b.as_object()){let keys=a.keys().chain(b.keys()).collect::<std::collections::BTreeSet<_>>();for key in keys{diff_values(&format!("{path}/{key}"),a.get(key).unwrap_or(&serde_json::Value::Null),b.get(key).unwrap_or(&serde_json::Value::Null),out);}}
    else{out.push((path.to_owned(),a.clone(),b.clone()));}
}
fn read(path:&str)->Result<(String,Vec<u8>),String>{
    let p=std::path::Path::new(path);
    let name=p.file_name().and_then(|x|x.to_str()).ok_or("Select a local JSON catalog")?;
    if !name.to_ascii_lowercase().ends_with(".json")||!std::fs::metadata(p).is_ok_and(|m|m.is_file()&&m.len()<=MAX_BYTES as u64){return Err("Regular JSON catalog ≤1 MiB required / 请选不超过1MiB的材料JSON".into())}
    let file=std::fs::File::open(p).map_err(|e|e.to_string())?;
    if !file.metadata().is_ok_and(|m|m.is_file()){return Err("Invalid catalog file".into())}
    let mut bytes=Vec::new();file.take((MAX_BYTES+1)as u64).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len()>MAX_BYTES{return Err("Catalog too large".into())}Ok((name.into(),bytes))
}
fn check_profile_fields(input:&serde_json::Value,expected:&serde_json::Value,path:&str)->Result<(),String>{
    if let Some(fields)=expected.as_object(){
        let actual=input.as_object().ok_or_else(||format!("Expected object: {path}"))?;
        if actual.len()!=fields.len()||fields.keys().any(|k|!actual.contains_key(k)){return Err(format!("Missing or unknown catalog field / 材料字段缺失或未知: {path}"))}
        for (k,v) in fields{if k!="custom"{check_profile_fields(&actual[k],v,&format!("{path}.{k}"))?;}}
    }else if expected.is_string()&&!input.is_string()||expected.is_number()&&!input.is_number(){
        return Err(format!("Field type differs; exact decimal inputs are strings / 字段类型不符，精确小数用字符串: {path}"))
    }
    Ok(())
}
#[cfg(test)]
fn parse(bytes:&[u8],lib:&eng_props::PropertyLibrary)->Result<Catalog,String>{parse_mode(bytes,lib,ImportMode::Add)}
fn parse_mode(bytes:&[u8],lib:&eng_props::PropertyLibrary,mode:ImportMode)->Result<Catalog,String>{
    let c:Catalog=serde_json::from_slice(bytes).map_err(|e|format!("Invalid catalog JSON / 材料文件无效: {e}"))?;
    if c.schema!="engos.material.catalog.v1"||c.profiles.is_empty()||c.profiles.len()>MAX_ROWS||c.source.trim().is_empty()||c.version.trim().is_empty()||c.source.chars().count()>500||c.version.chars().count()>80{return Err("Schema, source, version and 1–128 complete profiles required / 须提供格式、来源、版本与完整材料".into())}
    let raw:serde_json::Value=serde_json::from_slice(bytes).map_err(|e|e.to_string())?;
    let incoming:HashSet<_>=c.profiles.iter().map(|p|p.id.as_str()).collect();
    let mut ids:HashSet<_>=lib.profiles.keys().filter(|id|mode==ImportMode::Add||!incoming.contains(id.as_str())).map(|s|s.trim().to_lowercase()).collect();
    let mut names:HashSet<_>=lib.profiles.values().filter(|p|mode==ImportMode::Add||!incoming.contains(p.id.as_str())).map(|p|p.name.trim().to_lowercase()).collect();
    for (i,p) in c.profiles.iter().enumerate(){
        let expected=serde_json::to_value(p).map_err(|e|e.to_string())?;check_profile_fields(&raw["profiles"][i],&expected,"profile")?;
        p.validate()?;
        if p.id.len()>96||p.name.chars().count()>160||p.category.trim().is_empty()||p.id.trim()!=p.id||p.name.trim()!=p.name||!p.id.chars().all(|c|c.is_ascii_alphanumeric()||matches!(c,'-'|'_'|'.')){return Err("Invalid profile identity/category / 材料编号、名称或类别无效".into())}
        if !ids.insert(p.id.to_lowercase())||!names.insert(p.name.to_lowercase()){return Err(format!("Duplicate material id or name / 材料编号或名称重复: {}",p.id))}
        if p.custom.keys().any(|k|k.to_ascii_lowercase().starts_with("engos.")){return Err("Reserved source/authority fields not accepted / 不接受导入预置权威或保留字段".into())}
        if mode==ImportMode::Revision{
            let old=lib.get(&p.id).ok_or("Revision requires existing imported profile / 修订需为已有导入材料")?;
            if old.custom.get(SOURCE_KEY).map(String::as_str)!=Some(c.source.trim())||old.custom.get(VERSION_KEY).is_none_or(|v|v==c.version.trim())||old.category!=p.category||old.cost.unit!=p.cost.unit{return Err(format!("Source, distinct version, category and unit must match scope / 来源或版本、类别、计价单位不符: {}",p.id))}
        }
    }
    Ok(c)
}
impl EngCraftDesktopApp{
    fn import_fingerprint(&self)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value((&self.doc.project_id,&self.doc.entities,&self.doc.property_library,&self.doc.costing_config,&self.fx)).unwrap()).unwrap())}
    fn import_guard(&self,own:bool)->Result<(),String>{
        if self.doc.revision==u32::MAX||self.doc.material_audit.len()>=4096||self.material_draft_pending()||self.props_state.attribute_templates.pending()||self.collaboration_pending().iter().any(|r|!own||*r!="材料草稿"){return Err("Resolve other drafts and pending work / 请先处理其他候选".into())}
        Ok(())
    }
    fn make_catalog_candidate(&self,path:String,mode:ImportMode)->Result<Candidate,String>{
        let (filename,bytes)=read(&path)?;let sha=eng_bundle::sha256_bytes(&bytes);
        let catalog=parse_mode(&bytes,&self.doc.property_library,mode)?;
        let mut before=Vec::new();let mut after=Vec::new();let mut targets=Vec::new();
        let mut lib=self.doc.property_library.clone();
        let ids=catalog.profiles.iter().map(|p|p.id.as_str()).collect::<HashSet<_>>();
        if mode==ImportMode::Revision{
            for p in &catalog.profiles{
                let old=self.doc.property_library.get(&p.id).unwrap();
                // Only records with actual earlier import audit evidence are revision candidates.
                let old_version=old.custom.get(VERSION_KEY).unwrap();
                let source=catalog.source.trim();
                let prior_sha=old.custom.get("engos.source.import_catalog_sha256").filter(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())).ok_or("Missing prior catalog SHA / 缺少旧版本源SHA")?;
                let audited=self.doc.material_audit.iter().any(|r|matches!(r["operation"].as_str(),Some("additive_catalog_import"|"catalog_version_update"))&&r["after"]["source"].as_str()==Some(source)&&r["after"]["version"].as_str()==Some(old_version.as_str())&&r["after"]["sha256"].as_str()==Some(prior_sha.as_str())&&r["after"]["profiles"].as_array().is_some_and(|ps|ps.iter().any(|v|v["id"].as_str()==Some(p.id.as_str()))));
                let reused=self.doc.material_audit.iter().any(|r|matches!(r["operation"].as_str(),Some("additive_catalog_import"|"catalog_version_update"))&&r["after"]["source"].as_str()==Some(source)&&r["after"]["version"].as_str()==Some(catalog.version.trim())&&r["after"]["profiles"].as_array().is_some_and(|ps|ps.iter().any(|v|v["id"].as_str()==Some(p.id.as_str()))));
                if !audited||reused{return Err(format!("Missing prior import or already-used version / 来源记录缺失或版本已使用: {}",p.id))}
                before.push(old.clone());
            }
            let mut entity_ids=HashSet::new();for e in &self.doc.entities{if !entity_ids.insert(e.id){return Err("Duplicate source entity ID / 重复源构件ID".into())}if e.property_id.as_deref().is_some_and(|id|ids.contains(id)){
                if e.locked_by.is_some()||e.is_reference_geometry(){return Err(format!("Locked or reference assignment / 已锁定或参照关联: {}",e.name))}
                targets.push(e.id);
            }}
        }
        for mut p in catalog.profiles.clone(){
            p.custom.insert("engos.source.reference".into(),format!("Declared catalog: {} (version {})",catalog.source.trim(),catalog.version.trim()));
            p.custom.insert(SOURCE_KEY.into(),catalog.source.trim().to_owned());
            p.custom.insert("engos.source.import_catalog_sha256".into(),sha.clone());
            p.custom.insert(VERSION_KEY.into(),catalog.version.trim().to_owned());
            // Never inherit a prior authority declaration across data version changes.
            lib.profiles.insert(p.id.clone(),p.clone());after.push(p);
        }
        let q=eng_qto::run_qto_with_policy(&self.doc.entities,&lib,self.doc.costing_config.quantity_precision.as_ref());let cost=evaluate_costing(&q,&lib,&self.doc.costing_config,&self.fx);
        let mut issues=cost.pricing_issues.clone();issues.extend(q.material_issues.clone());issues.extend(q.carbon_basis_issues.clone());
        Ok(Candidate{path,filename,sha,revision:self.doc.revision,source_fingerprint:self.import_fingerprint(),catalog,mode,before,after,targets,old_totals:Self::material_summary(&self.qto,&self.cost),new_totals:Self::material_summary(&q,&cost),issues})
    }
    fn import_preview(&mut self)->Result<(),String>{
        self.import_guard(false)?;
        let path=self.props_state.catalog_import.path.trim().to_owned();let mode=self.props_state.catalog_import.mode;
        self.props_state.catalog_import.candidate=Some(self.make_catalog_candidate(path,mode)?);Ok(())
    }
    fn import_confirm(&mut self)->Result<(),String>{
        self.import_guard(true)?;
        let c=self.props_state.catalog_import.candidate.clone().ok_or("Preview first / 请先预览")?;
        if c.revision!=self.doc.revision||c.source_fingerprint!=self.import_fingerprint()||c.path!=self.props_state.catalog_import.path.trim()||c.mode!=self.props_state.catalog_import.mode{return Err("Import candidate stale / 材料导入候选过期".into())}
        if self.make_catalog_candidate(c.path.clone(),c.mode)?!=c{return Err("Source or revision changed / 导入源或版本已变化".into())}
        let old_size=self.doc.property_library.profiles.len();
        for p in &c.after{self.doc.property_library.profiles.insert(p.id.clone(),p.clone());}
        self.props_state.catalog_import.candidate=None;
        let operation=if c.mode==ImportMode::Add{"additive_catalog_import"}else{"catalog_version_update"};
        self.material_changed(operation,serde_json::json!({"library_size":old_size,"profiles":c.before}),serde_json::json!({"source":c.catalog.source.trim(),"version":c.catalog.version.trim(),"file":c.filename,"sha256":c.sha,"profiles":c.after,"authority":"declared input, not verified product, EPD or NRM2 rate; prior binding not inherited","projected_summary":c.new_totals,"issues":c.issues}),c.targets);
        // Keep a selected shared-material editor synchronized with the explicit revision.
        if let Some(p)=self.props_state.loaded_profile_id.as_ref().and_then(|id|self.doc.property_library.get(id)).cloned(){self.props_state.load_from_profile(&p);}
        Ok(())
    }
    fn component_attribute_rows(&self)->Vec<serde_json::Value>{
        let mut rows:Vec<_>=self.doc.entities.iter().map(|e|{
            let p=e.property_id.as_ref().and_then(|id|self.doc.property_library.get(id));
            let valid=p.is_some_and(|p|p.validate().is_ok())&&!e.is_reference_geometry();
            let trace=self.qto.measurement_traces.iter().find(|t|t.entity_id==e.id);
            serde_json::json!({"uuid":e.id,"name":e.name,"storey":e.storey,"group":e.assembly_group,"category":e.category.as_str(),
                "geometry_sha256":eng_bundle::model_geometry_sha256(e),"locked_by":e.locked_by,"classification":e.classification,
                "reference_only":e.is_reference_geometry(),"property_id":e.property_id,
                "property_name":p.map(|p|&p.name),"material_source":p.map(|p|p.source_description()),
                "material_profile_sha256":p.map(|p|eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(p).unwrap()).unwrap())),
                "density_kg_m3":p.filter(|_|valid).map(|p|p.physical.density_kg_m3),
                "physical_net_volume_m3":trace.filter(|_|valid).and_then(|t|t.physical_net_volume_m3),
                "carbon_authority_bound":valid&&p.and_then(eng_props::carbon_source::evidence).is_some(),
                "descriptive_attributes":self.component_template_values(e),
                "status":if e.is_reference_geometry(){"REFERENCE_ONLY"}else if valid{"INPUT_PRESENT_NOT_CERTIFIED"}else{"MATERIAL_REVIEW_REQUIRED"}})
        }).collect();rows.sort_by_key(|r|r["uuid"].as_str().unwrap_or("").to_owned());rows
    }
    fn export_catalog_template(&self)->Result<std::path::PathBuf,String>{
        use std::io::Write;
        let sample=eng_props::PropertyLibrary::default().get("mat-steel-s355").cloned().ok_or("Template schema unavailable")?;
        let mut profile=serde_json::to_value(sample).map_err(|e|e.to_string())?;
        // A structural template, not an engineering data example: every field
        // is deliberately blank, with no numerical material assumptions.
        for value in profile.as_object_mut().ok_or("Invalid template schema")?.values_mut(){
            if let Some(fields)=value.as_object_mut(){for v in fields.values_mut(){*v=serde_json::Value::Null;}}
            else{*value=serde_json::Value::Null;}
        }
        profile["custom"]=serde_json::json!({});
        let value=serde_json::json!({"schema":"engos.material.catalog.v1","source":null,"version":null,"profiles":[profile]});
        let bytes=serde_json::to_vec_pretty(&value).map_err(|e|e.to_string())?;
        std::fs::create_dir_all(&self.export_dir).map_err(|e|e.to_string())?;
        let path=self.export_dir.join(format!("material-catalog-template-{}.json",Uuid::new_v4()));
        let mut f=std::fs::OpenOptions::new().create_new(true).write(true).open(&path).map_err(|e|e.to_string())?;
        f.write_all(&bytes).map_err(|e|e.to_string())?;Ok(path)
    }
    fn export_component_attributes(&self)->Result<std::path::PathBuf,String>{
        use std::io::Write;
        if !self.collaboration_pending().is_empty(){return Err("Resolve pending work before exporting / 请先处理工作候选".into())}
        let body=serde_json::json!({"schema":"engos.component.attributes.v1","status":"WORKING_REGISTER_NOT_BOQ_OR_CERTIFICATION",
            "project_id":self.doc.project_id,"revision":self.doc.revision,"scope":"All design source entities, not assembly occurrences. Source-declared materials; physical trace where available. No commercial quantity or NRM2 compliance assertion.","rows":self.component_attribute_rows()});
        let sha=eng_bundle::sha256_bytes(&serde_json::to_vec(&body).map_err(|e|e.to_string())?);
        let bytes=serde_json::to_vec_pretty(&serde_json::json!({"body":body,"sha256":sha})).map_err(|e|e.to_string())?;
        std::fs::create_dir_all(&self.export_dir).map_err(|e|e.to_string())?;
        let path=self.export_dir.join(format!("component-attributes-R{}-{}.json",self.doc.revision,Uuid::new_v4()));
        let mut f=std::fs::OpenOptions::new().create_new(true).write(true).open(&path).map_err(|e|e.to_string())?;
        f.write_all(&bytes).map_err(|e|e.to_string())?;Ok(path)
    }
    fn component_attribute_panel(&mut self,ui:&mut Ui){
        let en=self.ui_lang==UiLang::EnUs;
        let register=egui::CollapsingHeader::new(if en{"Component attribute register"}else{"构件属性台账"}).id_salt("component-attribute-register").show(ui,|ui|{
            ui.text_edit_singleline(&mut self.props_state.catalog_import.query);
            let rows=self.component_attribute_rows();let q=self.props_state.catalog_import.query.trim().to_lowercase();
            if crate::icons::action_button(ui,SwIcon::SaveDisk,"导出构件属性台账",self.collaboration_pending().is_empty(),false).clicked(){match self.export_component_attributes(){Ok(p)=>self.notify(p.display().to_string(),false),Err(e)=>self.notify(e,true)}}
            ui.label(if en{"Working register, not a BOQ"}else{"工作台账，不是工程量清单"});
            let mut selected=None;
            egui::ScrollArea::both().max_height(240.).show(ui,|ui|{
                egui::Grid::new("component_attribute_register").striped(true).show(ui,|ui|{
                    for label in if en{["Locate","Name","Storey","Group","Material","Density kg/m³","Status"]}else{["定位","名称","楼层","分组","材料","密度 kg/m³","状态"]}{ui.label(label);}
                    ui.end_row();
                    for r in rows.iter().filter(|r|r.to_string().to_lowercase().contains(&q)){
                        if crate::icons::action_button_target(ui,SwIcon::SearchGlass,"定位台账构件",r["uuid"].as_str().unwrap_or(""),"⌖",true,false).clicked(){selected=r["uuid"].as_str().and_then(|x|Uuid::parse_str(x).ok());}
                        for k in ["name","storey","group","property_name","density_kg_m3","status"]{ui.label(r[k].as_str().unwrap_or("—"));}
                        ui.end_row();
                    }
                });
            });
            if selected.is_some(){self.selected_id=selected;self.props_sync_selected_profile();}
        });
        if register.header_response.clicked(){register.header_response.scroll_to_me(Some(egui::Align::TOP));}
    }
    pub(super) fn catalog_import_panel(&mut self,ui:&mut Ui){
        self.component_attribute_panel(ui);
        let en=self.ui_lang==UiLang::EnUs;
        egui::CollapsingHeader::new(if en{"Material catalog import"}else{"材料库批量导入"}).id_salt("material-catalog-import").show(ui,|ui|{
            let pending=self.props_state.catalog_import.candidate.is_some();
            ui.add_enabled(!pending,egui::TextEdit::singleline(&mut self.props_state.catalog_import.path).hint_text(if en{"Local JSON path"}else{"本地JSON完整路径"}));
            ui.add_enabled_ui(!pending,|ui|{ui.horizontal_wrapped(|ui|{
                ui.selectable_value(&mut self.props_state.catalog_import.mode,ImportMode::Add,if en{"Add only"}else{"仅新增"});
                ui.selectable_value(&mut self.props_state.catalog_import.mode,ImportMode::Revision,if en{"Review source revision"}else{"来源版本复核"});
            });});
            ui.label(if en{"1–128 full profiles · No authority inheritance"}else{"1–128完整材料 · 不自动继承权威依据"});
            ui.horizontal(|ui|{
                if crate::icons::action_button(ui,SwIcon::SaveDisk,"导出材料库空白模板",true,false).clicked(){match self.export_catalog_template(){Ok(p)=>self.notify(p.display().to_string(),false),Err(e)=>self.notify(e,true)}}
                if crate::icons::action_button(ui,SwIcon::OpenFolder,"预览材料库导入",!pending,false).clicked(){if let Err(e)=self.import_preview(){self.notify(e,true)}}
                if crate::icons::action_button(ui,SwIcon::CheckOk,"确认材料库导入",pending,false).clicked(){match self.import_confirm(){Ok(())=>self.notify("材料库已新增并记录审计 / Catalog imported and audited",false),Err(e)=>self.notify(e,true)}}
                if crate::icons::action_button(ui,SwIcon::ClearX,"取消材料库导入",pending,false).clicked(){self.props_state.catalog_import.candidate=None;}
            });
            if let Some(c)=&self.props_state.catalog_import.candidate{
                ui.label(format!("{} · {} · {}",c.catalog.source,c.catalog.version,c.catalog.profiles.len()));
                ui.label(format!("SHA256: {}",c.sha));
                if c.mode==ImportMode::Revision{
                    ui.label(format!("{} {} · {} → {} kg",c.targets.len(),if en{"assigned sources"}else{"关联源构件"},c.old_totals[0],c.new_totals[0]));
                    ui.label(format!("{}: {} → {} · CO₂e(t): {} → {}",if en{"Direct estimate"}else{"内部直接费"},c.old_totals[1],c.new_totals[1],c.old_totals[2],c.new_totals[2]));
                    ui.colored_label(SW_ERR,if en{"Previous carbon authority not inherited; review required"}else{"旧权威碳绑定不继承，需重新确认"});
                    for (old,new) in c.before.iter().zip(&c.after){ui.collapsing(format!("{} · {} → {}",old.id,old.custom.get(VERSION_KEY).map(String::as_str).unwrap_or("—"),c.catalog.version),|ui|{
                        let a=serde_json::to_value(old).unwrap();let b=serde_json::to_value(new).unwrap();let mut diffs=Vec::new();diff_values("",&a,&b,&mut diffs);
                        for (k,v1,v2) in diffs{ui.label(format!("{k}: {v1} → {v2}"));}
                    });}
                    for issue in &c.issues{ui.colored_label(SW_ERR,issue);}
                }
                for p in &c.catalog.profiles{ui.label(format!("{} · {} · {} kg/m³ · {} {}/{}",p.id,p.name,p.physical.density_kg_m3,p.cost.composite_unit_rate(),p.cost.currency.code(),p.cost.unit));}
            }
        });
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn fixture()->Catalog{
        let mut a=eng_props::PropertyLibrary::default().get("mat-steel-s355").unwrap().clone();
        a.id="r20-test-a".into();a.name="Synthetic catalog material A".into();a.custom.clear();a.physical.density_kg_m3=dec!(2500);
        let mut b=a.clone();b.id="r20-test-b".into();b.name="Synthetic catalog material B".into();b.physical.density_kg_m3=dec!(1800);
        Catalog{schema:"engos.material.catalog.v1".into(),source:"Synthetic acceptance case; not a verified product".into(),version:"v1".into(),profiles:vec![a,b]}
    }
    #[test]
    fn catalog_import_actual_preview_cancel_confirm_stale_duplicate_and_reopen(){
        let mut a=EngCraftDesktopApp::blank();
        let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::new_v4();e.name="Synthetic registered slab".into();e.dims=ExactDimension3D::from_mm(1000,1000,1000);e.origin=FixedPoint3D::ORIGIN;e.openings.clear();e.cylinder=None;e.property_overrides.clear();e.param_bindings=Default::default();e.property_id=Some("mat-steel-s355".into());a.selected_id=Some(e.id);a.doc.entities.push(e);a.recompute_all();a.switch_module(ModuleId::Props);a.props_sync_selected_profile();
        let dir=std::env::temp_dir().join(format!("engos-catalog-{}",Uuid::new_v4()));std::fs::create_dir_all(&dir).unwrap();
        let path=dir.join("catalog.json");let c=fixture();let bytes=serde_json::to_vec(&c).unwrap();std::fs::write(&path,&bytes).unwrap();
        a.props_state.catalog_import.path=path.display().to_string();
        a.export_dir=dir.clone();let before=serde_json::to_value(&a.doc).unwrap();
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let time=std::cell::Cell::new(0.0);let mods=std::cell::Cell::new(egui::Modifiers::NONE);let render=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|{time.set(time.get()+0.05);ctx.run(egui::RawInput{time:Some(time.get()),modifiers:mods.get(),screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,1100.))),events,..Default::default()},|ctx|{
            a.top_bar(ctx);egui::SidePanel::right("catalog-register-test").exact_width(560.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|a.props_library_panel(ui));});
            egui::CentralPanel::default().show(ctx,|ui|{show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,&a.doc.entities,&a.hidden_ids,&a.transparent_ids,a.rollback_limit,a.selected_id,None,None,None,None,true);});a.rule_window(ctx);
        })};
        let click=|a:&mut EngCraftDesktopApp,label:&str|{
            for _ in 0..12{let _=render(a,vec![]);}let o=render(a,vec![]);
            let p=crate::action_help::test_position(&ctx,label).or_else(||o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label=>Some(t.pos+t.galley.size()*0.5),_=>None})).unwrap_or_else(||panic!("Missing {label}"));
            for pressed in [true,false]{let _=render(a,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
        };
        click(&mut a,"材料库批量导入");
        for en in [false,true]{
            a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};crate::localize::set_context(&ctx,a.ui_lang);
            for _ in 0..15{let _=render(&mut a,vec![]);}let p=crate::action_help::test_position(&ctx,"导出材料库空白模板").expect("visible catalog template action");
            let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
            let _=render(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))]);let _=render(&mut a,vec![egui::Event::PointerMoved(p)]);
            for _ in 0..24{let _=render(&mut a,vec![]);}let o=render(&mut a,vec![]);assert!(labels(&o).contains(&if en{"Export blank catalog template".to_string()}else{"导出材料库空白模板".to_string()}),"hover at {p:?} labels {:?}",labels(&o));
            for modifier in [egui::Modifiers{shift:true,..Default::default()},egui::Modifiers{alt:true,..Default::default()}]{
                mods.set(modifier);for _ in 0..12{let _=render(&mut a,vec![]);}let o=render(&mut a,vec![]);let text=labels(&o);for heading in if en{["Function","How to use","Example"]}else{["功能","操作指南","功能示例"]}{assert!(text.iter().any(|t|t==heading),"missing help {heading}");}
                if modifier.alt{crate::compact_ui_tests::dump(&ctx,o,if en{"R20A_en_option_help"}else{"R20A_zh_option_help"});}
                mods.set(egui::Modifiers::NONE);for _ in 0..12{let _=render(&mut a,vec![]);}let o=render(&mut a,vec![]);assert!(!labels(&o).contains(&if en{"How to use".to_string()}else{"操作指南".to_string()}));
            }
        }
        a.ui_lang=UiLang::ZhCn;crate::localize::set_context(&ctx,a.ui_lang);
        click(&mut a,"导出材料库空白模板");let template=std::fs::read_dir(&dir).unwrap().filter_map(Result::ok).find(|e|e.file_name().to_string_lossy().starts_with("material-catalog-template-")).unwrap().path();assert!(parse(&std::fs::read(template).unwrap(),&a.doc.property_library).is_err());click(&mut a,"预览材料库导入");assert!(a.material_has_pending());crate::compact_ui_tests::dump(&ctx,render(&mut a,vec![]),"R20A_zh_catalog_preview");a.ui_lang=UiLang::EnUs;crate::localize::set_context(&ctx,a.ui_lang);crate::compact_ui_tests::dump(&ctx,render(&mut a,vec![]),"R20A_en_catalog_preview");a.ui_lang=UiLang::ZhCn;crate::localize::set_context(&ctx,a.ui_lang);assert!(a.export_component_attributes().is_err());assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
        click(&mut a,"取消材料库导入");assert!(!a.material_has_pending());assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
        click(&mut a,"预览材料库导入");std::fs::write(&path,b"{}").unwrap();click(&mut a,"确认材料库导入");assert!(a.material_has_pending());assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
        std::fs::write(&path,&bytes).unwrap();click(&mut a,"确认材料库导入");assert!(!a.material_has_pending());assert_eq!(a.doc.material_audit.len(),1);assert_eq!(a.doc.material_audit[0]["after"]["sha256"],eng_bundle::sha256_bytes(&bytes));assert_eq!(a.doc.property_library.get("r20-test-a").unwrap().physical.density_kg_m3,dec!(2500));assert!(eng_props::carbon_source::evidence(a.doc.property_library.get("r20-test-a").unwrap()).is_none());
        let snapshot=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&snapshot).unwrap().1);assert_eq!(a.doc.material_audit,b.doc.material_audit);assert_eq!(a.doc.property_library.get("r20-test-b"),b.doc.property_library.get("r20-test-b"));
        click(&mut a,"预览材料库导入");assert!(!a.material_has_pending());assert_eq!(a.doc.material_audit.len(),1);
        let count=std::fs::read_dir(&dir).unwrap().count();click(&mut a,"构件属性台账");
        for _ in 0..15{let _=render(&mut a,vec![]);}let _=render(&mut a,vec![egui::Event::PointerMoved(egui::pos2(1150.,320.)),egui::Event::MouseWheel{unit:egui::MouseWheelUnit::Point,delta:egui::vec2(0.,400.),modifiers:Default::default()}]);for _ in 0..15{let _=render(&mut a,vec![]);}
        click(&mut a,"导出构件属性台账");assert_eq!(std::fs::read_dir(&dir).unwrap().count(),count+1);
        let file=std::fs::read_dir(&dir).unwrap().filter_map(Result::ok).find(|e|e.file_name().to_string_lossy().starts_with("component-attributes-")).unwrap().path();
        let exported_bytes=std::fs::read(file).unwrap();let data:serde_json::Value=serde_json::from_slice(&exported_bytes).unwrap();assert_eq!(data["sha256"],eng_bundle::sha256_bytes(&serde_json::to_vec(&data["body"]).unwrap()));assert_eq!(data["body"]["rows"].as_array().unwrap().len(),a.doc.entities.len());assert_eq!(data["body"]["rows"][0]["density_kg_m3"],"7850");crate::compact_ui_tests::dump(&ctx,render(&mut a,vec![]),"R20A_zh_register_export");
        let mut invalid=serde_json::to_value(fixture()).unwrap();invalid["profiles"][0]["physical"]["density_unit"]=serde_json::json!("lb/ft3");assert!(parse(&serde_json::to_vec(&invalid).unwrap(),&eng_props::PropertyLibrary::default()).is_err());
        let mut c=fixture();c.profiles[0].custom.insert(eng_props::carbon_source::KEY.into(),"forged".into());assert!(parse(&serde_json::to_vec(&c).unwrap(),&eng_props::PropertyLibrary::default()).is_err());
        // The newly imported profile is usable through the original audited
        // assignment UI, but import itself never changed geometry or quantities.
        assert_eq!(a.qto.total_mass_kg,dec!(7850));
        a.catalog.query="r20-test-a".into();let prior=a.doc.entities[0].clone();let geometry=eng_bundle::model_geometry_sha256(&prior);
        click(&mut a,"构件属性台账");click(&mut a,"材料库批量导入");for _ in 0..15{let _=render(&mut a,vec![]);}
        click(&mut a,"赋予");assert!(a.manager.rules.is_some());assert_eq!(a.doc.entities[0],prior);
        click(&mut a,"确认批配");assert!(a.manager.rules.is_none());assert_eq!(a.doc.entities[0].property_id.as_deref(),Some("r20-test-a"));assert_eq!(eng_bundle::model_geometry_sha256(&a.doc.entities[0]),geometry);assert_eq!(a.qto.total_mass_kg,dec!(2500));
        assert_eq!(a.doc.material_audit.len(),2);assert!(!a.cost.carbon_authority_complete());
        let snapshot=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&snapshot).unwrap().1);assert_eq!(b.qto.total_mass_kg,dec!(2500));assert_eq!(b.doc.material_audit,a.doc.material_audit);
        if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let dir=std::path::PathBuf::from(dir);std::fs::write(dir.join("R20A_catalog_source.json"),&bytes).unwrap();std::fs::write(dir.join("R20A_register_export_data.json"),&exported_bytes).unwrap();std::fs::write(dir.join("R20A_actual_assigned.ecp"),&snapshot).unwrap();}
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn r20c_actual_catalog_revision_lock_scope_diff_recompute_and_reopen(){
        let mut a=EngCraftDesktopApp::blank();let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::new_v4();e.name="Synthetic material revision source".into();e.dims=ExactDimension3D::from_mm(1000,1000,1000);e.origin=FixedPoint3D::ORIGIN;e.openings.clear();e.cylinder=None;e.property_overrides.clear();e.param_bindings=Default::default();e.property_id=Some("mat-steel-s355".into());let pbs=e.classification.pbs().unwrap().clone();e.classification=TagClassification::Classified{pbs,cbs:CbsTag::new("rics-nrm-intl","CBS-TEST-R20C","TEST","Synthetic mass rate", "kg",None).unwrap()};
        a.selected_id=Some(e.id);a.doc.entities.push(e);a.recompute_all();a.switch_module(ModuleId::Props);a.props_sync_selected_profile();
        let dir=std::env::temp_dir().join(format!("engos-catalog-revision-{}",Uuid::new_v4()));std::fs::create_dir_all(&dir).unwrap();let path=dir.join("catalog.json");
        let mut v1=fixture();v1.profiles.truncate(1);v1.profiles[0].cost.unit="kg".into();v1.profiles[0].cost.currency=Currency::USD;v1.profiles[0].cost.material_rate=dec!(2);v1.profiles[0].cost.labor_rate=Decimal::ZERO;v1.profiles[0].cost.plant_rate=Decimal::ZERO;v1.profiles[0].cost.subcontract_rate=Decimal::ZERO;v1.profiles[0].cost.wastage_pct=Decimal::ZERO;v1.profiles[0].carbon.embodied_carbon_kgco2e_per_unit=dec!(3);
        let v1_bytes=serde_json::to_vec(&v1).unwrap();std::fs::write(&path,&v1_bytes).unwrap();a.props_state.catalog_import.path=path.display().to_string();
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);let time=std::cell::Cell::new(0.0);
        let render=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|{time.set(time.get()+0.05);ctx.run(egui::RawInput{time:Some(time.get()),screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,1100.))),events,..Default::default()},|ctx|{a.top_bar(ctx);egui::SidePanel::right("catalog-revision-test").exact_width(560.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|a.props_library_panel(ui));});egui::CentralPanel::default().show(ctx,|ui|show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,&a.doc.entities,&a.hidden_ids,&a.transparent_ids,a.rollback_limit,a.selected_id,None,None,None,None,true));})};
        let click=|a:&mut EngCraftDesktopApp,label:&str|{for _ in 0..15{let _=render(a,vec![]);}let o=render(a,vec![]);let p=crate::action_help::test_position(&ctx,label).or_else(||o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None})).unwrap_or_else(||panic!("Missing {label}"));for pressed in [true,false]{let _=render(a,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}};
        click(&mut a,"材料库批量导入");click(&mut a,"预览材料库导入");click(&mut a,"确认材料库导入");
        let prior_audit=a.doc.material_audit[0].clone();
        // Existing audited assignment path is separately exercised by R20A.
        // Establish an assigned-source fixture and independently scoped old binding.
        a.doc.entities[0].property_id=Some("r20-test-a".into());eng_props::carbon_source::bind(a.doc.property_library.profiles.get_mut("r20-test-a").unwrap(),"FI-SYKE-1.01.012-7000000297","Synthetic acceptance scope; not a product certificate").unwrap();a.recompute_all();a.props_sync_selected_profile();
        let old_profile=a.doc.property_library.get("r20-test-a").unwrap().clone();let old_geom=eng_bundle::model_geometry_sha256(&a.doc.entities[0]);assert_eq!(a.qto.total_mass_kg,dec!(2500));assert_eq!(a.cost.direct_cost_total,dec!(5000));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(7.5));assert!(eng_props::carbon_source::evidence(&old_profile).is_some());
        click(&mut a,"来源版本复核");assert_eq!(a.props_state.catalog_import.mode,ImportMode::Revision);
        click(&mut a,"预览材料库导入");assert!(!a.material_has_pending()); // same version rejected
        let mut v2=v1.clone();v2.version="v2".into();v2.profiles[0].physical.density_kg_m3=dec!(3000);v2.profiles[0].cost.material_rate=dec!(3);v2.profiles[0].carbon.embodied_carbon_kgco2e_per_unit=dec!(0.5);
        let mut bad=v2.clone();bad.source="Unrelated supplier".into();std::fs::write(&path,serde_json::to_vec(&bad).unwrap()).unwrap();click(&mut a,"预览材料库导入");assert!(!a.material_has_pending());
        let v2_bytes=serde_json::to_vec(&v2).unwrap();std::fs::write(&path,&v2_bytes).unwrap();a.doc.entities[0].locked_by=Some("reviewer".into());click(&mut a,"预览材料库导入");assert!(!a.material_has_pending());a.doc.entities[0].locked_by=None;
        click(&mut a,"预览材料库导入");let c=a.props_state.catalog_import.candidate.as_ref().unwrap();
        assert_eq!(c.old_totals,[dec!(2500),dec!(5000),dec!(7.5)]);assert_eq!(c.new_totals,[dec!(3000),dec!(9000),dec!(1.5)]);assert_eq!(c.targets,vec![a.doc.entities[0].id]);assert_eq!(a.doc.property_library.get("r20-test-a").unwrap(),&old_profile);
        crate::compact_ui_tests::dump(&ctx,render(&mut a,vec![]),"R20C_zh_revision_preview");a.ui_lang=UiLang::EnUs;for _ in 0..12{let _=render(&mut a,vec![]);}crate::compact_ui_tests::dump(&ctx,render(&mut a,vec![]),"R20C_en_revision_preview");a.ui_lang=UiLang::ZhCn;
        click(&mut a,"r20-test-a · v1 → v2");for _ in 0..12{let _=render(&mut a,vec![]);}let o=render(&mut a,vec![]);let text=o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text()),_=>None}).collect::<Vec<_>>();assert!(text.iter().any(|t|t.contains("/physical/density_kg_m3")&&t.contains("2500")&&t.contains("3000")));crate::compact_ui_tests::dump(&ctx,o,"R20C_zh_field_diff");
        let _=render(&mut a,vec![egui::Event::PointerMoved(egui::pos2(1160.,300.)),egui::Event::MouseWheel{unit:egui::MouseWheelUnit::Point,delta:egui::vec2(0.,900.),modifiers:Default::default()}]);for _ in 0..15{let _=render(&mut a,vec![]);}
        a.doc.entities[0].locked_by=Some("reviewer".into());click(&mut a,"确认材料库导入");assert!(a.material_has_pending());assert_eq!(a.doc.property_library.get("r20-test-a").unwrap(),&old_profile);a.doc.entities[0].locked_by=None;
        std::fs::write(&path,b"{}").unwrap();click(&mut a,"确认材料库导入");assert!(a.material_has_pending());assert_eq!(a.doc.property_library.get("r20-test-a").unwrap(),&old_profile);
        click(&mut a,"取消材料库导入");std::fs::write(&path,&v2_bytes).unwrap();click(&mut a,"预览材料库导入");click(&mut a,"确认材料库导入");
        assert_eq!(a.doc.material_audit[0],prior_audit);assert_eq!(a.doc.material_audit[1]["operation"],"catalog_version_update");assert_eq!(a.doc.material_audit[1]["before"]["profiles"][0],serde_json::to_value(&old_profile).unwrap());assert_eq!(a.qto.total_mass_kg,dec!(3000));assert_eq!(a.cost.direct_cost_total,dec!(9000));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(1.5));assert!(!a.cost.carbon_authority_complete());assert_eq!(eng_bundle::model_geometry_sha256(&a.doc.entities[0]),old_geom);assert_eq!(a.doc.entities[0].property_id.as_deref(),Some("r20-test-a"));
        std::fs::write(&path,&v1_bytes).unwrap();click(&mut a,"预览材料库导入");assert!(!a.material_has_pending()); // past source version cannot be reused
        let snapshot=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&snapshot).unwrap().1);assert_eq!(b.doc.material_audit,a.doc.material_audit);assert_eq!(b.qto.total_mass_kg,dec!(3000));assert_eq!(b.cost.direct_cost_total,dec!(9000));assert!(!b.cost.carbon_authority_complete());
        if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let dir=std::path::PathBuf::from(dir);std::fs::write(dir.join("R20C_v1.json"),v1_bytes).unwrap();std::fs::write(dir.join("R20C_v2.json"),v2_bytes).unwrap();std::fs::write(dir.join("R20C_actual.ecp"),snapshot).unwrap();}
        std::fs::remove_dir_all(dir).unwrap();
    }

}
