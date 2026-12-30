use super::*;
fn panel(a:&mut EngCraftDesktopApp,ui:&mut Ui){match a.active_module{
 ModuleId::Sketch=>a.cad_panel(ui),ModuleId::Features if a.cad_active()=>a.cad_panel(ui),ModuleId::Features=>a.manager_tree(ui),ModuleId::Drawing2D=>a.drawing_palette(ui),ModuleId::Props=>{a.props_dimension_editor(ui);a.props_legacy_assignment_panel(ui);},ModuleId::Simulation=>a.sim_panel(ui),ModuleId::Assembly=>a.assembly_panel(ui),ModuleId::Motion4D=>a.motion4d_panel(ui),ModuleId::Qto=>a.qto_panel(ui),ModuleId::Costing if a.left_tab==LeftTab::CbsCost=>a.cbs_cost_panel(ui),ModuleId::Costing=>a.cost_panel(ui),ModuleId::Audit=>a.audit_panel(ui),ModuleId::Phase4Vo=>a.vo_panel(ui),ModuleId::SyncOperation=>unreachable!(),
}}
fn full_frame(a:&mut EngCraftDesktopApp,ctx:&egui::Context,events:Vec<egui::Event>)->egui::FullOutput{
    ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,1100.))),events,..Default::default()},|ctx|{
        a.top_bar(ctx);
        if a.active_module==ModuleId::SyncOperation{a.sync_panel(ctx);}else{egui::SidePanel::left("compact-panel").exact_width(276.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|panel(a,ui));});}
        egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx,|ui|{
            if a.active_module==ModuleId::Drawing2D{a.drawing_canvas(ui);}else if a.cad_canvas(ui){}else{let preview=a.model_scene();let preview_id=a.cad_preview().map(|e|e.id).or(a.selected_id);let items=preview.as_deref().unwrap_or(&a.doc.entities);let empty=HashSet::new();show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,items,if preview.is_some(){&empty}else{&a.hidden_ids},&a.transparent_ids,items.len(),preview_id,None,None,None,None,true);}
        });if a.guide_open{a.user_guide_window(ctx);}if a.manager.review.is_some(){a.review_window(ctx);}if a.manager.report.is_some()||a.manager.rules.is_some(){a.manager_windows(ctx);}a.proposal_window(ctx);a.workspace_guard_window(ctx);a.delivery_window(ctx);
    })
}
pub(crate) fn capture(a:&mut EngCraftDesktopApp,name:&str){
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);ctx.set_pixels_per_point(1.);
    for _ in 0..8{let _=full_frame(a,&ctx,vec![]);}let out=full_frame(a,&ctx,vec![]);dump(&ctx,out,name);
}
pub(crate) fn capture_context(a:&mut EngCraftDesktopApp,ctx:&egui::Context,name:&str){
    for _ in 0..8{let _=full_frame(a,ctx,vec![]);}let o=full_frame(a,ctx,vec![]);dump(ctx,o,name);
}
fn dump(ctx:&egui::Context,out:egui::FullOutput,name:&str){
    let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE")else{return};
    let mesh=ctx.tessellate(out.shapes,out.pixels_per_point);let font=ctx.fonts(|f|f.image());let pixels:Vec<u8>=font.srgba_pixels(None).flat_map(|c|c.to_array()).collect();
    let meshes:Vec<_>=mesh.into_iter().map(|m|{let egui::epaint::Primitive::Mesh(v)=m.primitive else{panic!("capture requires vector mesh");};assert_eq!(v.texture_id,egui::TextureId::Managed(0));let vertices:Vec<_>=v.vertices.iter().map(|v|serde_json::json!([v.pos.x,v.pos.y,v.uv.x,v.uv.y,v.color.to_array()])).collect();serde_json::json!({"clip":[m.clip_rect.min.x,m.clip_rect.min.y,m.clip_rect.max.x,m.clip_rect.max.y],"vertices":vertices,"indices":v.indices})}).collect();let dir=std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();std::fs::write(dir.join(format!("{name}.rgba")),pixels).unwrap();std::fs::write(dir.join(format!("{name}.json")),serde_json::to_vec(&serde_json::json!({"size":[1440,1100],"atlas_size":font.size,"meshes":meshes})).unwrap()).unwrap();
}
pub(crate) fn click(a:&mut EngCraftDesktopApp,label:&str){
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
    let render=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(400.,1100.))),events,..Default::default()},|ctx|{if a.active_module==ModuleId::SyncOperation{a.sync_panel(ctx);}else{egui::CentralPanel::default().show(ctx,|ui|panel(a,ui));}});
    for _ in 0..5{let _=render(a,vec![]);}let o=render(a,vec![]);
    fn find(shape:&egui::Shape,label:&str)->Option<egui::Pos2>{match shape{egui::Shape::Text(t) if t.galley.text()==label=>Some(t.pos+t.galley.rect.center().to_vec2()),egui::Shape::Vec(v)=>v.iter().find_map(|s|find(s,label)),_=>None}}
    let p=o.shapes.iter().find_map(|s|find(&s.shape,label)).unwrap_or_else(||panic!("missing UI label {label}"));let _=render(a,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed:true,modifiers:Default::default()}]);let _=render(a,vec![egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed:false,modifiers:Default::default()}]);
}
#[test]
fn compact_drawing_tree_and_guide(){
 let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Drawing2D);assert!(a.left_pane_visible);assert_eq!(a.left_tab,LeftTab::PropertyMgr);assert_eq!(a.task_tab,TaskTab::None);
 capture(&mut a,"UI01R_after_03");click(&mut a,"标注");capture(&mut a,"UI01R_after_03_dims");click(&mut a,"图纸");assert_no_sidebar_guide(&mut a);assert!(!a.guide_open);
}

#[test]
fn compact_other_module_pages_without_guide_button(){
 for (module,select,index,n) in [
 (ModuleId::Features,"特征历史",1,"02"), (ModuleId::Props,"物理",1,"04"), (ModuleId::Simulation,"边界与荷载",1,"05"), (ModuleId::Assembly,"干涉检查",1,"06"), (ModuleId::Costing,"费率与导出",2,"09"), (ModuleId::Audit,"量价核对",2,"10"), (ModuleId::Phase4Vo,"材料比选",1,"11")]{
  let mut a=EngCraftDesktopApp::initial();a.switch_module(module);let rev=a.doc.revision;let snapshot=a.doc.entities.clone();click(&mut a,select);let mid=ModuleId::ALL.iter().position(|m|*m==module).unwrap();assert_eq!(a.sidebar.pages[mid],index,"{module:?}");assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.entities,snapshot);capture(&mut a,&format!("UI01R_after_{n}"));assert_no_sidebar_guide(&mut a);assert!(!a.guide_open);assert!(crate::compact_ui::guide_text(module,UiLang::ZhCn).len()>90);
 }
 let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::SyncOperation);assert!(!a.left_pane_visible);capture(&mut a,"UI01R_after_12");assert_no_sidebar_guide(&mut a);assert!(!a.guide_open);
}

fn label_pos(out:&egui::FullOutput,name:&str)->Option<egui::Pos2>{out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==name&&s.clip_rect.contains(t.pos+t.galley.size()*0.5)=>Some(t.pos+t.galley.size()*0.5),_=>None})}
pub(crate) fn assert_no_sidebar_guide(a:&mut EngCraftDesktopApp){
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
    let render=|a:&mut EngCraftDesktopApp|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(400.,1100.))),..Default::default()},|ctx|{if a.active_module==ModuleId::SyncOperation{a.sync_panel(ctx);}else{egui::CentralPanel::default().show(ctx,|ui|panel(a,ui));}});
    for _ in 0..3{let _=render(a);}let o=render(a);for s in ["指南","帮助","Guide","Help","软件使用指南","Software user guide"]{assert!(label_pos(&o,s).is_none(),"sidebar unexpectedly exposes {s}: {:?}",a.active_module);}
}
pub(crate) fn full_right_click(a:&mut EngCraftDesktopApp,ctx:&egui::Context,label:&str){
    for _ in 0..3{let _=full_frame(a,ctx,vec![]);}let out=full_frame(a,ctx,vec![]);let p=label_pos(&out,label).unwrap_or_else(||panic!("missing full-window context control {label}"));let _=full_frame(a,ctx,vec![egui::Event::PointerMoved(p)]);for pressed in [true,false]{let _=full_frame(a,ctx,vec![egui::Event::PointerButton{pos:p,button:egui::PointerButton::Secondary,pressed,modifiers:Default::default()}]);}
}
pub(crate) fn full_click(a:&mut EngCraftDesktopApp,ctx:&egui::Context,label:&str){
    for _ in 0..3{let _=full_frame(a,ctx,vec![]);}let out=full_frame(a,ctx,vec![]);let p=label_pos(&out,label).unwrap_or_else(||panic!("missing full-window control {label}"));let _=full_frame(a,ctx,vec![egui::Event::PointerMoved(p)]);for pressed in [true,false]{let _=full_frame(a,ctx,vec![egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
}
#[test]
fn compact_global_guide_from_help_menu_both_languages(){
 let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Drawing2D);let doc=serde_json::to_value(&a.doc).unwrap();let ctx=egui::Context::default();install_solidworks_theme(&ctx);
 full_click(&mut a,&ctx,"帮助");for _ in 0..15{let _=full_frame(&mut a,&ctx,vec![]);}let out=full_frame(&mut a,&ctx,vec![]);assert!(label_pos(&out,"软件使用指南").is_some());assert!(label_pos(&out,"当前模块帮助").is_none());dump(&ctx,out,"UI01R_zh_help_menu");
 full_click(&mut a,&ctx,"软件使用指南");assert!(a.guide_open);assert_eq!(a.sidebar.guide_page,0);capture(&mut a,"UI01R_zh_global_guide");
 full_click(&mut a,&ctx,ModuleId::Motion4D.label());assert_eq!(a.sidebar.guide_page,9);assert_eq!(a.active_module,ModuleId::Drawing2D);capture(&mut a,"UI01R_zh_4d_guide");
 a.guide_open=false;full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"语言 · 中文 / English");assert_eq!(a.ui_lang,UiLang::EnUs);
 let en=full_frame(&mut a,&ctx,vec![]);assert!(label_pos(&en,"03 Drawings").is_some());assert!(label_pos(&en,"Sheet").is_some());dump(&ctx,en,"UI01R_en_drawing_tree_partial");
 full_click(&mut a,&ctx,"Help");for _ in 0..15{let _=full_frame(&mut a,&ctx,vec![]);}let out=full_frame(&mut a,&ctx,vec![]);assert!(label_pos(&out,"Software user guide").is_some());dump(&ctx,out,"UI01R_en_help_menu");
 full_click(&mut a,&ctx,"Software user guide");assert_eq!(a.sidebar.guide_page,0);capture(&mut a,"UI01R_en_global_guide");
 full_click(&mut a,&ctx,"08 Quantities (QTO)");assert_eq!(a.sidebar.guide_page,10);capture(&mut a,"UI01R_en_quantities_guide");
 for m in ModuleId::ALL{let s=crate::compact_ui::guide_text(m,UiLang::EnUs);assert!(s.len()>70&&!s.chars().any(|c|('\u{4e00}'..='\u{9fff}').contains(&c)),"{m:?} guide not fully translated");}
 assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);assert_eq!(a.active_module,ModuleId::Drawing2D);
}
#[test]
fn compact_all_twelve_no_sidebar_guide_in_zh_or_en(){
 for m in ModuleId::ALL{let mut a=EngCraftDesktopApp::blank();a.switch_module(m);assert_no_sidebar_guide(&mut a);a.ui_lang=UiLang::EnUs;assert_no_sidebar_guide(&mut a);}
}

#[test]
fn shared_dialogs_bilingual_preview_confirmation_and_recovery_menu(){
 let mut a=EngCraftDesktopApp::blank();a.ui_lang=UiLang::EnUs;let ctx=egui::Context::default();install_solidworks_theme(&ctx);
 let root=std::env::temp_dir().join(format!("engos-ui-recovery-{}",Uuid::new_v4()));a.export_dir=root.clone();std::fs::create_dir_all(&root).unwrap();
 let before=serde_json::to_value(&a.doc).unwrap();
 full_click(&mut a,&ctx,"File");full_click(&mut a,&ctx,"Automatic backup / recovery");
 for _ in 0..10{let _=full_frame(&mut a,&ctx,vec![]);}let o=full_frame(&mut a,&ctx,vec![]);
 assert!(label_pos(&o,"Create recovery copy now").is_some());assert!(label_pos(&o,"No recovery copies yet").is_some());dump(&ctx,o,"UI02F_en_recovery");
 assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
 let mut b=EngCraftDesktopApp::blank();b.ui_lang=UiLang::EnUs;b.ai_prompt="建一个 5.5米 x 2.2米 x 2.4米 的钢结构模块化水泵撬块".into();b.ai_run_prompt();assert!(b.doc.entities.is_empty());
 capture(&mut b,"UI02F_en_model_preview");b.ui_lang=UiLang::ZhCn;capture(&mut b,"UI02F_zh_model_preview");b.ui_lang=UiLang::EnUs;
 let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut b,&ctx,"Confirm add");assert!(!b.doc.entities.is_empty());
 std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn dynamic_actual_insert_menu_and_candidate_status_bilingual(){
 for (lang,top,features,op,tag) in [
  (UiLang::ZhCn,"插入","建模特征","拉伸凸台","zh"),
  (UiLang::EnUs,"Insert","Model features","Extrude boss","en"),
 ]{
  let mut a=EngCraftDesktopApp::blank();a.ui_lang=lang;a.switch_module(ModuleId::Features);
  assert_eq!(a.workspace_status_label(),"工程工作区");
  let doc=serde_json::to_value(&a.doc).unwrap();
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);
  full_click(&mut a,&ctx,top);full_click(&mut a,&ctx,features);
  for _ in 0..10{let _=full_frame(&mut a,&ctx,vec![]);}let o=full_frame(&mut a,&ctx,vec![]);
  assert!(label_pos(&o,op).is_some());dump(&ctx,o,&format!("UI03_{tag}_insert_menu"));
  full_click(&mut a,&ctx,op);
  assert!(a.unconfirmed_feature());assert_eq!(a.workspace_status_label(),"特征候选未提交");
  assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
 }
}

#[test]
fn dynamic_actual_tree_context_menu_preserves_names_and_stages_only(){
 for (lang,copy,tag) in [(UiLang::ZhCn,"创建副本","zh"),(UiLang::EnUs,"Create copy","en")]{
  let mut a=EngCraftDesktopApp::initial();a.ui_lang=lang;a.switch_module(ModuleId::Features);
  let name="RAW 客户构件-A";a.doc.entities[0].name=name.into();
  let id=a.doc.entities[0].id;
  let before=serde_json::to_value(&a.doc).unwrap();
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);
  for _ in 0..6{let _=full_frame(&mut a,&ctx,vec![]);}
  let o=full_frame(&mut a,&ctx,vec![]);
  let p=o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text().starts_with(name)&&s.clip_rect.contains(t.pos+t.galley.size()*0.5)=>Some(t.pos+t.galley.size()*0.5),_=>None}).expect("raw user name visible in real component tree");
  let _=full_frame(&mut a,&ctx,vec![egui::Event::PointerMoved(p)]);
  for pressed in [true,false]{let _=full_frame(&mut a,&ctx,vec![egui::Event::PointerButton{pos:p,button:egui::PointerButton::Secondary,pressed,modifiers:Default::default()}]);}
  for _ in 0..8{let _=full_frame(&mut a,&ctx,vec![]);}let o=full_frame(&mut a,&ctx,vec![]);
  assert!(label_pos(&o,copy).is_some());dump(&ctx,o,&format!("UI03_{tag}_actual_tree_menu"));
  full_click(&mut a,&ctx,copy);assert!(a.manager.has_pending_edit());assert_eq!(a.selected_id,Some(id));assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
 }
}
