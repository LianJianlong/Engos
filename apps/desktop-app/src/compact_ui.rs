//! Compact, application-native engineering navigation. Tree icons are drawn
//! by Engos' own icon renderer; no third-party brand asset or mock interface.
use super::*;

pub(crate) struct TreeEntry<'a>{pub key:usize,pub label:&'a str,pub icon:SwIcon,pub depth:u8}
impl<'a> TreeEntry<'a>{pub fn new(key:usize,label:&'a str,icon:SwIcon)->Self{Self{key,label,icon,depth:0}}pub fn branch(mut self)->Self{self.depth=1;self}}
#[derive(Debug,Clone)]
pub(crate) struct SidebarState{pub pages:[usize;12],pub guide_page:usize}
impl Default for SidebarState{fn default()->Self{let mut pages=[0;12];pages[0]=1;Self{pages,guide_page:0}}}
/// Native collapsible tree with stable section keys. Whole row (including
/// original Engos icon) selects a page, children retain indentation.
pub(crate) fn tree(ui:&mut Ui,root:&str,entries:&[TreeEntry<'_>],selected:&mut usize)->bool{
    let mut changed=false;
    egui::CollapsingHeader::new(crate::localize::tr(ui.ctx(),root)).id_salt(("compact_tree",root)).default_open(true).show(ui,|ui|{
        ui.spacing_mut().item_spacing.y=2.;
        for entry in entries{
            ui.push_id(entry.key,|ui|{
                ui.horizontal(|ui|{
                    ui.add_space(8.+f32::from(entry.depth)*12.);
                    let (r,icon_hit)=ui.allocate_exact_size(egui::vec2(15.,15.),egui::Sense::click());
                    crate::icons::paint_icon(ui.painter(),r,entry.icon);
                    let hit=ui.selectable_label(*selected==entry.key,crate::localize::tr(ui.ctx(),entry.label));
                    if hit.clicked()||icon_hit.clicked(){changed|=*selected!=entry.key;*selected=entry.key;}
                });
            });
        }
    });
    changed
}
fn section(text:&'static str,index:usize)->&'static str{
    let key=format!("## {index:02}");let Some(i)=text.find(&key)else{return ""};let rest=&text[i..];
    if let Some(end)=rest.get(3..).and_then(|s|s.find("\n## ")){&rest[..end+3]}else{rest}
}
pub(crate) fn guide_text(module:ModuleId,lang:UiLang)->&'static str{
    let s=if lang==UiLang::EnUs{include_str!("../../../docs/MODULE_GUIDES_EN.md")}else{include_str!("../../../docs/MODULE_GUIDES.md")};section(s,ModuleId::ALL.iter().position(|m|*m==module).unwrap_or(0)+1)
}
fn guide_overview(index:usize,lang:UiLang)->&'static str{section(if lang==UiLang::EnUs{include_str!("../../../docs/USER_GUIDE_EN.md")}else{include_str!("../../../docs/USER_GUIDE_ZH.md")},index)}
fn guide_content(ui:&mut Ui,content:&str,lang:UiLang){
    let mut lines=content.lines();ui.heading(lines.next().unwrap_or("").trim_start_matches("## "));
    for line in lines{let sentences=if lang==UiLang::EnUs{line.split_inclusive(". ").collect::<Vec<_>>()}else{line.split_inclusive('。').collect::<Vec<_>>()};for sentence in sentences.into_iter().filter(|v|!v.trim().is_empty()){ui.horizontal_wrapped(|ui|{ui.label("•");ui.label(sentence.trim());});ui.add_space(5.);}}
}
impl EngCraftDesktopApp{
    pub(crate) fn open_user_guide(&mut self){self.sidebar.guide_page=0;self.guide_open=true;}
    pub(crate) fn user_guide_window(&mut self,ctx:&egui::Context){
        if !self.guide_open{return;}
        let lang=self.ui_lang;let mut open=self.guide_open;let page=&mut self.sidebar.guide_page;
        egui::Window::new(lang.text("Engos 软件使用指南","Engos Software User Guide")).id(egui::Id::new("engos-software-user-guide")).open(&mut open).default_width(940.).default_height(590.).show(ctx,|ui|{
            ui.horizontal_top(|ui|{
                ui.allocate_ui_with_layout(egui::vec2(210.,548.),egui::Layout::top_down(egui::Align::Min),|ui|{
                    ui.heading(lang.text("目录","Contents"));ui.separator();
                    for (i,(zh,en)) in [("开始使用","Getting started"),("文件与版本","Files and revisions"),("工程工作流程","Engineering workflow")].into_iter().enumerate(){if ui.selectable_label(*page==i,lang.text(zh,en)).clicked(){*page=i;}}
                    ui.separator();ui.strong(lang.text("12个业务模块","12 engineering modules"));
                    for (i,m) in ModuleId::ALL.into_iter().enumerate(){if ui.selectable_label(*page==i+3,crate::localize::module_label(m,lang)).clicked(){*page=i+3;}}
                    ui.separator();if ui.selectable_label(*page==15,lang.text("原始技术记录","Original technical notes")).clicked(){*page=15;}
                });
                ui.separator();ui.vertical(|ui|{ui.set_min_width(420.);egui::ScrollArea::vertical().id_salt(("full-user-guide",*page)).max_height(560.).show(ui,|ui|{
                    if *page<3{guide_content(ui,guide_overview(*page,lang),lang);}else if *page<15{guide_content(ui,guide_text(ModuleId::ALL[*page-3],lang),lang);}else{
                        ui.heading(lang.text("原始技术记录（中文原文）","Original technical notes (Chinese source)"));ui.label(lang.text("以下为原有完整技术记录，保留原始文本；不是独立指南入口。","The preserved original technical notes below are source text in Chinese, not a separate guide entry. The 12 chapters above are available in English and Chinese."));ui.separator();ui.label(include_str!("../../../LOCAL.md"));
                    }
                });});
            });
        });self.guide_open=open;
    }
}
