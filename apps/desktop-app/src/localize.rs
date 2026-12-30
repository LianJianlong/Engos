//! UI-owned static label localization. Do not pass names, user-entered values,
//! imported documents, IDs, units, or serialized project records through it.
use super::*;
use std::collections::HashMap;
use std::sync::OnceLock;
const KEY:&str="engos.ui.language";
pub(super) fn set_context(ctx:&egui::Context,lang:UiLang){ctx.data_mut(|d|d.insert_temp(egui::Id::new(KEY),lang==UiLang::EnUs));}
pub(super) fn english(ctx:&egui::Context)->bool{ctx.data(|d|d.get_temp::<bool>(egui::Id::new(KEY)).unwrap_or(false))}
fn labels()->&'static HashMap<&'static str,&'static str>{static MAP:OnceLock<HashMap<&'static str,&'static str>>=OnceLock::new();MAP.get_or_init(||include_str!("../../../docs/UI_LABELS.tsv").lines().chain(include_str!("../../../docs/CAD_DRAWING_UI_EN.tsv").lines()).chain(include_str!("../../../docs/PROPS_ANALYSIS_ASSEMBLY_UI_EN.tsv").lines()).chain(include_str!("../../../docs/MOTION_QTO_UI_EN.tsv").lines()).chain(include_str!("../../../docs/COST_AUDIT_UI_EN.tsv").lines()).chain(include_str!("../../../docs/VO_SYNC_UI_EN.tsv").lines()).chain(include_str!("../../../docs/SHARED_DIALOG_UI_EN.tsv").lines()).chain(include_str!("../../../docs/MANUAL_QTO_UI_EN.tsv").lines()).chain(include_str!("../../../docs/FEE_RULE_UI_EN.tsv").lines()).chain(include_str!("../../../docs/PRICE_BASIS_UI_EN.tsv").lines()).chain(include_str!("../../../docs/PROJECT_AUDIT_UI_EN.tsv").lines()).chain(include_str!("../../../docs/VO_REVIEW_UI_EN.tsv").lines()).chain(include_str!("../../../docs/LOCAL_SYNC_UI_EN.tsv").lines()).chain(include_str!("../../../docs/VE_SCREEN_UI_EN.tsv").lines()).chain(include_str!("../../../docs/UI03_DYNAMIC_UI_EN.tsv").lines()).chain(include_str!("../../../docs/SAFETY_UI_EN.tsv").lines()).chain(include_str!("../../../docs/AUDIT_ISSUE_UI_EN.tsv").lines()).chain(include_str!("../../../docs/SYNC_VERSION_UI_EN.tsv").lines()).chain(include_str!("../../../docs/SYNC_TASK_UI_EN.tsv").lines()).chain(include_str!("../../../docs/COMPOSITE_QTO_UI_EN.tsv").lines()).filter_map(|s|s.split_once('\t')).collect())}
pub(super) fn tr<'a>(ctx:&egui::Context,s:&'a str)->&'a str{if english(ctx){labels().get(s).copied().unwrap_or(s)}else{s}}
/// Dynamic UI-owned diagnostics are translated by complete literal templates.
/// Captures are opaque data (IDs, names, exact quantities) and are never replaced.
/// Only call on app-generated text; raw model names and imported input stay raw.
#[derive(Debug)]
struct Pattern{pieces:Vec<String>,holes:Vec<String>,en:String,score:usize}
fn make_pattern(zh:&str,en:&str)->Option<Pattern>{
    let mut pieces=Vec::new();let mut holes=Vec::new();let mut rest=zh;while let Some(i)=rest.find('{'){
        let j=rest[i+1..].find('}')?+i+1;let key=rest[i+1..j].split(':').next().unwrap_or("");
        if rest.as_bytes().get(i+1)==Some(&b'{')||key.contains('{'){return None;}
        pieces.push(rest[..i].replace("\\n","\n"));holes.push(key.to_owned());rest=&rest[j+1..];
    }
    if holes.is_empty(){return None;}
    pieces.push(rest.replace("\\n","\n"));if pieces.iter().skip(1).take(holes.len().saturating_sub(1)).any(|p|p.is_empty()){return None;}
    let score=pieces.iter().map(|p|p.len()).sum();if score==0{return None;}
    let en=en.replace("\\n","\n");Some(Pattern{pieces,holes,en,score})
}
fn diagnostic_patterns()->&'static Vec<Pattern>{static PATTERNS:OnceLock<Vec<Pattern>>=OnceLock::new();PATTERNS.get_or_init(||{let mut p=labels().iter().filter_map(|(zh,en)|make_pattern(zh,en)).collect::<Vec<_>>();p.sort_by(|a,b|b.score.cmp(&a.score).then(a.pieces.cmp(&b.pieces)));p})}
impl Pattern{
    fn captures<'a>(&self,s:&'a str)->Option<Vec<&'a str>>{
        let mut rest=s.strip_prefix(&self.pieces[0])?;let mut result=Vec::new();
        for (i,p) in self.pieces.iter().skip(1).enumerate(){if i+1==self.holes.len(){result.push(rest.strip_suffix(p)?);rest="";}else{let pos=rest.find(p)?;result.push(&rest[..pos]);rest=&rest[pos+p.len()..];}}
        if rest.is_empty(){Some(result)}else{None}
    }
    fn render(&self,ctx:&egui::Context,values:&[&str],depth:usize)->Option<String>{
        let mut r=self.en.as_str();let mut out=String::new();while let Some(i)=r.find('{'){let j=r[i+1..].find('}')?+i+1;let n=r[i+1..j].parse::<usize>().ok()?;let value=*values.get(n)?;out.push_str(&r[..i]);
            // Nested causes are app-generated diagnostics, unlike names or IDs.
            if self.pieces.first().is_some_and(|p|p=="已完成") && self.pieces.get(1).is_some_and(|p|p==" · 特征 ") && n==0{out.push_str(tr_lang(UiLang::EnUs,value));}
            else if depth<2&&(matches!(self.holes.get(n).map(String::as_str),Some("e"|"err"|"error"|"problem")) || (self.holes.get(n).map(String::as_str)==Some("label") && self.pieces.iter().any(|v|v.contains("必须为精确十进制数字")))){out.push_str(&diagnostic(ctx,value,depth+1));}else{out.push_str(value);}
            r=&r[j+1..];}out.push_str(r);Some(out)
    }
}
fn diagnostic(ctx:&egui::Context,s:&str,depth:usize)->String{
    if !english(ctx){return s.into();}if let Some(v)=labels().get(s){return (*v).into();}
    if depth<3{for p in diagnostic_patterns(){if let Some(values)=p.captures(s){if let Some(v)=p.render(ctx,&values,depth){return v;}}}}
    s.into()
}
pub(super) fn tr_message(ctx:&egui::Context,s:impl AsRef<str>)->String{diagnostic(ctx,s.as_ref(),0)}
pub(super) fn tr_report(ctx:&egui::Context,s:&str)->String{if !english(ctx){return s.into();}let whole=tr_message(ctx,s);if whole!=s{return whole;}s.lines().map(|l|tr_message(ctx,l)).collect::<Vec<_>>().join("\n")}
/// Translate recognized engine-owned cost and audit messages only. Raw captures
/// remain in their exact original form and project records are never changed.
pub(super) fn tr_engine(ctx:&egui::Context,s:&str)->String{
 if english(ctx){
  if let Some((prefix,reason))=s.rsplit_once(": "){if prefix.contains(" / QTO-"){let translated=tr_message(ctx,reason);if translated!=reason{return format!("{prefix}: {translated}");}}}
  return tr_message(ctx,s);
 }
 if let Some(reason)=s.strip_prefix("Fee rules invalid: "){return format!("费用规则无效：{}",tr_engine(ctx,reason));}
 if let Some((rate,rest))=s.split_once("% of Selected Fees (direct: "){if let Some((yes,ids))=rest.strip_suffix(')').and_then(|v|v.split_once("; ids: ")){if matches!(yes,"true"|"false"){return format!("指定费用基数的 {rate}%（直接费：{}；ID：{ids}）",if yes=="true"{"是"}else{"否"});}}}
 static MAP:OnceLock<HashMap<&'static str,&'static str>>=OnceLock::new();
 static PAT:OnceLock<Vec<Pattern>>=OnceLock::new();
 let map=MAP.get_or_init(||include_str!("../../../docs/COST_AUDIT_ENGINE_ZH.tsv").lines().filter_map(|l|l.split_once('\t')).collect());
 if let Some(v)=map.get(s){return (*v).into();}
 let pats=PAT.get_or_init(||{let mut p=map.iter().filter_map(|(a,b)|make_pattern(a,b)).collect::<Vec<_>>();p.sort_by(|a,b|b.score.cmp(&a.score).then(a.pieces.cmp(&b.pieces)));p});
 for p in pats{if let Some(v)=p.captures(s){if let Some(t)=p.render(ctx,&v,0){return t;}}}
 s.into()
}
pub(super) fn module_label(m:ModuleId,lang:UiLang)->&'static str{if lang==UiLang::ZhCn{return m.label()}match m{
 ModuleId::Sketch=>"01 Sketch",ModuleId::Features=>"02 Model / 3D BIM",ModuleId::Drawing2D=>"03 Drawings",ModuleId::Props=>"04 Properties / PBS-CBS",ModuleId::Simulation=>"05 Analysis / Screening",ModuleId::Assembly=>"06 Assembly",ModuleId::Motion4D=>"07 Construction & Collision",ModuleId::Qto=>"08 Quantities (QTO)",ModuleId::Costing=>"09 Costing (BOQ)",ModuleId::Audit=>"10 Audit & Compliance",ModuleId::Phase4Vo=>"11 Variations / Options",ModuleId::SyncOperation=>"12 Collaboration"}}
pub(super) fn industry_label(s:IndustrySector,lang:UiLang)->&'static str{if lang==UiLang::ZhCn{return s.label()}match s{IndustrySector::Comprehensive=>"All industries",IndustrySector::SitePlanning=>"Site planning",IndustrySector::BuildingStructure=>"Building / BIM",IndustrySector::Roadway=>"Roads",IndustrySector::Bridge=>"Bridges",IndustrySector::Manufacturing=>"Manufacturing / MEP"}}
/// Language is a per-user app setting, deliberately outside ECP documents.
pub(super) fn preference_path()->Option<PathBuf>{
    #[cfg(target_os="windows")]{std::env::var_os("APPDATA").map(PathBuf::from).map(|p|p.join("Engos").join("ui-language"))}
    #[cfg(target_os="macos")]{std::env::var_os("HOME").map(PathBuf::from).map(|p|p.join("Library/Application Support/Engos/ui-language"))}
    #[cfg(not(any(target_os="windows",target_os="macos")))]{std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(||std::env::var_os("HOME").map(PathBuf::from).map(|p|p.join(".config"))).map(|p|p.join("Engos/ui-language"))}
}
pub(super) fn read_language(path:&std::path::Path)->UiLang{if std::fs::read_to_string(path).is_ok_and(|s|s.trim()=="en-US"){UiLang::EnUs}else{UiLang::ZhCn}}
pub(super) fn write_language(path:&std::path::Path,lang:UiLang)->std::io::Result<()>{
    let parent=path.parent().ok_or_else(||std::io::Error::other("Invalid preference path"))?;std::fs::create_dir_all(parent)?;
    let value=lang.text("zh-CN","en-US");let tmp=parent.join(format!("ui-language-{}.tmp",Uuid::new_v4()));std::fs::write(&tmp,value)?;
    if let Err(e)=std::fs::rename(&tmp,path){
        // Windows cannot always rename over an existing file. The preference
        // is not project data; replace its tiny text value and clean temp.
        #[cfg(target_os="windows")] {let result=std::fs::write(path,value);let _=std::fs::remove_file(&tmp);return result;}
        #[cfg(not(target_os="windows"))] {let _=std::fs::remove_file(&tmp);return Err(e);}
    }Ok(())
}
impl EngCraftDesktopApp{
    pub(crate) fn toggle_ui_language(&mut self,ctx:&egui::Context){self.ui_lang.toggle();set_context(ctx,self.ui_lang);self.reset_ribbon=true;ctx.request_repaint();if let Some(path)=&self.ui_lang_path{if let Err(err)=write_language(path,self.ui_lang){self.notify(format!("{}: {err}",self.ui_lang.text("语言已切换，但保存偏好失败","Language changed, but preference could not be saved")),true);return;}}self.notify(self.ui_lang.text("界面语言已切换为简体中文","UI language switched to English"),false);}
}
#[cfg(test)]
mod tests{use super::*;#[test]fn ui_language_roundtrip_separate_from_project(){let root=std::env::temp_dir().join(format!("engos-ui-lang-{}",Uuid::new_v4()));let p=root.join("ui-language");assert_eq!(read_language(&p),UiLang::ZhCn);let mut a=EngCraftDesktopApp::blank();a.ui_lang_path=Some(p.clone());let hash=serde_json::to_value(&a.doc).unwrap();let ctx=egui::Context::default();a.toggle_ui_language(&ctx);assert_eq!(read_language(&p),UiLang::EnUs);assert!(english(&ctx));assert_eq!(serde_json::to_value(&a.doc).unwrap(),hash);a.toggle_ui_language(&ctx);assert_eq!(read_language(&p),UiLang::ZhCn);assert!(!english(&ctx));assert_eq!(serde_json::to_value(&a.doc).unwrap(),hash);std::fs::remove_dir_all(root).unwrap();}}

#[cfg(test)]
#[test]
fn cad_diagnostic_localization_preserves_raw_captures(){
 let ctx=egui::Context::default();set_context(&ctx,UiLang::EnUs);
 assert_eq!(tr_message(&ctx,"来源草图 厂房-A v17 已变更或缺失"),"Source sketch 厂房-A v17 changed or missing");
 assert_eq!(tr_message(&ctx,"轮廓待修正：轮廓面积不足"),"Profile requires repair: Profile area is too small");
 assert_eq!(tr_message(&ctx,"净体积 0.000600000 → 0.000720000 m³"),"Net volume 0.000600000 → 0.000720000 m³");
 // A user name may contain a separator; we do not transform captured text.
 assert_eq!(tr_message(&ctx,"目标 · 对象 ABC-原件"),"Target · object ABC-原件");
 set_context(&ctx,UiLang::ZhCn);assert_eq!(tr_message(&ctx,"轮廓面积不足"),"轮廓面积不足");
}

#[test]
fn shared_ui_diagnostics_keep_paths_and_state(){
 let ctx=egui::Context::default();set_context(&ctx,UiLang::EnUs);
 assert_eq!(tr_message(&ctx,"已保存已提交工程（未提交草图未纳入；先应用草图再保存）：工程 A/客户原名.ecp"),"Committed project saved (uncommitted sketch excluded; apply and save): 工程 A/客户原名.ecp");
 assert_eq!(tr_message(&ctx,"F3 对象捕捉 (OSNAP): 开"),"F3 object snap: On");
 assert_eq!(tr_message(&ctx,"新增 3 个构件 · 尺寸与坐标单位 mm"),"3 new components · Dimensions and coordinates in mm");
 assert_eq!(tr_message(&ctx,"清单行数  10 → 11"),"BOQ rows 10 → 11");
 set_context(&ctx,UiLang::ZhCn);assert_eq!(tr_message(&ctx,"工程已变化，请取消后重新预览"),"工程已变化，请取消后重新预览");
}

/// Translate an app-owned enum label without an egui context.
pub(super) fn tr_lang<'a>(lang:UiLang,s:&'a str)->&'a str{if lang==UiLang::EnUs{labels().get(s).copied().unwrap_or(s)}else{s}}
/// Display names only: persisted category discriminants stay unchanged.
pub(super) fn category_label(category:EntityCategory,lang:UiLang)->&'static str{
 let (zh,en)=match category{
  EntityCategory::MepSkidFrame=>("机电撬架","MEP skid frame"),EntityCategory::MepPipe=>("管道","Pipe"),EntityCategory::MepDuct=>("风管","Duct"),
  EntityCategory::MepCableTray=>("电缆桥架","Cable tray"),EntityCategory::MepEquipment=>("机电设备","MEP equipment"),EntityCategory::BimColumn=>("柱","Column"),
  EntityCategory::BimBeam=>("梁","Beam"),EntityCategory::BimSlab=>("板","Slab"),EntityCategory::BimWall=>("墙","Wall"),EntityCategory::BimCurtainWall=>("幕墙","Curtain wall"),
  EntityCategory::SiteEarthworks=>("土方","Earthworks"),EntityCategory::SketchExtrusion=>("常规模型","Generic model"),
 };lang.text(zh,en)
}

#[test]
fn dynamic_category_discriminants_and_diagnostics_do_not_modify_source(){
 let ctx=egui::Context::default();
 let all=[EntityCategory::MepSkidFrame,EntityCategory::MepPipe,EntityCategory::MepDuct,EntityCategory::MepCableTray,EntityCategory::MepEquipment,EntityCategory::BimColumn,EntityCategory::BimBeam,EntityCategory::BimSlab,EntityCategory::BimWall,EntityCategory::BimCurtainWall,EntityCategory::SiteEarthworks,EntityCategory::SketchExtrusion];
 for c in all{let raw=serde_json::to_value(c).unwrap();assert_ne!(category_label(c,UiLang::EnUs),category_label(c,UiLang::ZhCn));assert_eq!(serde_json::to_value(c).unwrap(),raw);}
 set_context(&ctx,UiLang::EnUs);
 assert_eq!(tr_message(&ctx,"已完成拉伸凸台 · 特征 abc-A"),"Completed Extrude boss · feature abc-A");
 set_context(&ctx,UiLang::ZhCn);
 assert_eq!(tr_message(&ctx,"已完成拉伸凸台 · 特征 abc-A"),"已完成拉伸凸台 · 特征 abc-A");
}
