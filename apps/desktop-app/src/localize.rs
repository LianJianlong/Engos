//! UI-owned static label localization. Do not pass names, user-entered values,
//! imported documents, IDs, units, or serialized project records through it.
use super::*;
use std::collections::HashMap;
use std::sync::OnceLock;
const KEY:&str="engos.ui.language";
pub(super) fn set_context(ctx:&egui::Context,lang:UiLang){ctx.data_mut(|d|d.insert_temp(egui::Id::new(KEY),lang==UiLang::EnUs));}
pub(super) fn english(ctx:&egui::Context)->bool{ctx.data(|d|d.get_temp::<bool>(egui::Id::new(KEY)).unwrap_or(false))}
fn labels()->&'static HashMap<&'static str,&'static str>{static MAP:OnceLock<HashMap<&'static str,&'static str>>=OnceLock::new();MAP.get_or_init(||include_str!("../../../docs/UI_LABELS.tsv").lines().filter_map(|s|s.split_once('\t')).collect())}
pub(super) fn tr<'a>(ctx:&egui::Context,s:&'a str)->&'a str{if english(ctx){labels().get(s).copied().unwrap_or(s)}else{s}}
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
