//! Shared two-level command discovery. No command execution is performed here.
//! Explicit registry records only covered actions; later phases add entries.
use egui::{Response,Ui,WidgetInfo,WidgetType};
const DATA:&str=include_str!("../../../docs/UI_ACTION_HELP.tsv");
#[derive(Clone,Copy)]
pub(super) struct Help {
    pub title:&'static str, pub function:&'static str, pub steps:&'static str, pub example:&'static str,
}
fn registry()->&'static std::collections::BTreeMap<&'static str,[&'static str;8]>{
    static MAP:std::sync::OnceLock<std::collections::BTreeMap<&'static str,[&'static str;8]>>=std::sync::OnceLock::new();
    MAP.get_or_init(||DATA.lines().filter_map(|line|{
        let p:[&'static str;8]=line.split('\t').collect::<Vec<_>>().try_into().ok()?;
        Some((p[0],p))
    }).collect())
}
pub(super) fn lookup(key:&str,english:bool)->Option<Help>{
    let p=registry().get(key)?;
    let i=usize::from(english);Some(Help{title:p[i],function:p[2+i],steps:p[4+i],example:p[6+i]})
}
pub(super) fn attach(ui:&Ui,resp:Response,key:&str)->Response {attach_target(ui,resp,key,None,None)}
pub(super) fn attach_target(ui:&Ui,resp:Response,key:&str,target:Option<&str>,_legacy_alias:Option<&str>)->Response {
    let english=crate::localize::english(ui.ctx());
    let label=crate::localize::tr(ui.ctx(),key);
    let help=lookup(key,english);
    let title=help.map(|h|h.title).unwrap_or(label);
    let named=target.filter(|t|!t.is_empty()).map(|t|format!("{title} · {t}")).unwrap_or_else(||title.to_owned());
    resp.widget_info(||WidgetInfo::labeled(WidgetType::Button,resp.enabled(),&named));
    #[cfg(test)]
    if ui.clip_rect().contains(resp.rect.center()){
        // Actual response geometry, never invisible text or a separate mock.
        let frame=ui.ctx().cumulative_pass_nr();
        for name in [key,label,title,named.as_str(),_legacy_alias.unwrap_or(key)]{
            ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("ui04a-action",name)),(frame,resp.rect.center(),resp.enabled())));
        }
    }
    let contents=|u:&mut Ui|{
        u.set_max_width(320.);
        u.strong(&named);
        if let Some(h)=help{
            if u.input(|i|i.modifiers.shift||i.modifiers.alt){
                u.separator();
                for (heading,value) in [
                    (if english{"Function"}else{"功能"},h.function),
                    (if english{"How to use"}else{"操作指南"},h.steps),
                    (if english{"Example"}else{"功能示例"},h.example),
                ]{u.strong(heading);u.label(value);}
                if !resp.enabled(){u.small(if english{"Unavailable until the current prerequisites are met."}else{"当前条件未满足，操作不可用。"});}
            }
        }
    };
    if resp.enabled(){resp.clone().on_hover_ui(contents)}else{resp.clone().on_disabled_hover_ui(contents)}
}
#[cfg(test)]
pub(super) fn test_position(ctx:&egui::Context,label:&str)->Option<egui::Pos2>{
    let f=ctx.cumulative_pass_nr();
    ctx.data(|d|d.get_temp::<(u64,egui::Pos2,bool)>(egui::Id::new(("ui04a-action",label)))).filter(|(last,_,_)|*last==f||last.saturating_add(1)==f).map(|(_,p,_)|p)
}
#[cfg(test)]
#[test]
fn ui04a_registry_is_complete_and_specific(){
    let mut keys=std::collections::BTreeSet::new();
    for line in DATA.lines(){let p:Vec<_>=line.split('\t').collect();assert_eq!(p.len(),8);assert!(p.iter().all(|v|!v.trim().is_empty()));assert!(keys.insert(p[0]),"duplicate {}",p[0]);for en in [false,true]{let h=lookup(p[0],en).unwrap();assert_ne!(h.function,h.steps);assert_ne!(h.steps,h.example);assert_ne!(h.function,h.example);}}
}
