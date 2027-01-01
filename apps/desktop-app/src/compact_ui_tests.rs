use super::*;
fn panel(a:&mut EngCraftDesktopApp,ui:&mut Ui){match a.active_module{
 ModuleId::Sketch=>a.cad_panel(ui),ModuleId::Features if a.cad_active()=>a.cad_panel(ui),ModuleId::Features=>a.manager_tree(ui),ModuleId::Drawing2D=>a.drawing_palette(ui),ModuleId::Props=>{a.props_dimension_editor(ui);a.props_legacy_assignment_panel(ui);},ModuleId::Simulation=>a.sim_panel(ui),ModuleId::Assembly=>a.assembly_panel(ui),ModuleId::Motion4D=>a.motion4d_panel(ui),ModuleId::Qto=>a.qto_panel(ui),ModuleId::Costing if a.left_tab==LeftTab::CbsCost=>a.cbs_cost_panel(ui),ModuleId::Costing=>a.cost_panel(ui),ModuleId::Audit=>a.audit_panel(ui),ModuleId::Phase4Vo=>a.vo_panel(ui),ModuleId::SyncOperation=>unreachable!(),
}}
pub(crate) fn full_frame(a:&mut EngCraftDesktopApp,ctx:&egui::Context,events:Vec<egui::Event>)->egui::FullOutput{
    full_frame_input(a,ctx,events,Default::default(),None)
}
fn full_frame_input(a:&mut EngCraftDesktopApp,ctx:&egui::Context,events:Vec<egui::Event>,modifiers:egui::Modifiers,time:Option<f64>)->egui::FullOutput{
    ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,1100.))),events,modifiers,time,..Default::default()},|ctx|{
        a.top_bar(ctx);
        if a.active_module==ModuleId::SyncOperation{a.sync_panel(ctx);}else{egui::SidePanel::left("compact-panel").exact_width(276.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|panel(a,ui));});}
        egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx,|ui|{
            if a.active_module==ModuleId::Drawing2D{a.drawing_canvas(ui);}else if a.cad_canvas(ui){}else{let preview=a.model_scene();let preview_id=a.cad_preview().map(|e|e.id).or(a.selected_id);let items=preview.as_deref().unwrap_or(&a.doc.entities);let empty=HashSet::new();show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,items,if preview.is_some(){&empty}else{&a.hidden_ids},&a.transparent_ids,items.len(),preview_id,None,None,None,None,true);}
        });if a.guide_open{a.user_guide_window(ctx);}if a.manager.review.is_some(){a.review_window(ctx);}a.manager_windows(ctx);a.box_girder_window(ctx);a.vertical_tank_window(ctx);a.proposal_window(ctx);a.workspace_guard_window(ctx);a.delivery_window(ctx);a.welcome_window(ctx);
    })
}
pub(crate) fn capture(a:&mut EngCraftDesktopApp,name:&str){
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);ctx.set_pixels_per_point(1.);
    for _ in 0..8{let _=full_frame(a,&ctx,vec![]);}let out=full_frame(a,&ctx,vec![]);dump(&ctx,out,name);
}
pub(crate) fn capture_context(a:&mut EngCraftDesktopApp,ctx:&egui::Context,name:&str){
    for _ in 0..8{let _=full_frame(a,ctx,vec![]);}let o=full_frame(a,ctx,vec![]);dump(ctx,o,name);
}
pub(crate) fn dump(ctx:&egui::Context,out:egui::FullOutput,name:&str){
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
    let p=o.shapes.iter().find_map(|s|find(&s.shape,label)).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing UI label {label}"));let _=render(a,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed:true,modifiers:Default::default()}]);let _=render(a,vec![egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed:false,modifiers:Default::default()}]);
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
// A floating dialog can still move as its measured contents settle. Use actual
// response positions after several timed frames rather than clicking stale geometry.
pub(crate) fn stable_dialog_click(a:&mut EngCraftDesktopApp,ctx:&egui::Context,label:&str){
    let mut time=ctx.input(|i|i.time);
    let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|{time+=0.7;full_frame_input(a,ctx,events,Default::default(),Some(time))};
    for _ in 0..8{let _=step(a,vec![]);}let o=step(a,vec![]);
    let mut p=crate::action_help::test_position(ctx,label).or_else(||label_pos(&o,label)).unwrap_or_else(||panic!("missing dialog control {label}"));
    for _ in 0..3{let o=step(a,vec![egui::Event::PointerMoved(p)]);p=crate::action_help::test_position(ctx,label).or_else(||label_pos(&o,label)).unwrap_or(p);}
    for pressed in [true,false]{let _=step(a,vec![egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
}
pub(crate) fn full_click(a:&mut EngCraftDesktopApp,ctx:&egui::Context,label:&str){
    for _ in 0..3{let _=full_frame(a,ctx,vec![]);}let out=full_frame(a,ctx,vec![]);let p=crate::action_help::test_position(ctx,label).or_else(||label_pos(&out,label)).unwrap_or_else(||panic!("missing full-window control {label}"));let _=full_frame(a,ctx,vec![egui::Event::PointerMoved(p)]);for pressed in [true,false]{let _=full_frame(a,ctx,vec![egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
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
 assert!(crate::action_help::test_position(&ctx,"Create recovery copy now").is_some());assert!(label_pos(&o,"No recovery copies yet").is_some());dump(&ctx,o,"UI02F_en_recovery");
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

#[test]
fn r13_invalid_real_viewport_has_finite_mesh_and_visible_error(){
    let mut a=EngCraftDesktopApp::initial();
    a.doc.entities.truncate(1);
    a.doc.entities[0].dims.length=eng_core::FixedLength::ZERO;
    a.doc.entities[0].name="R13 invalid zero length".into();
    a.recompute_all();a.switch_module(ModuleId::Features);
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    for _ in 0..8{let _=full_frame(&mut a,&ctx,vec![]);}
    let o=full_frame(&mut a,&ctx,vec![]);
    let count=ctx.tessellate(o.shapes.clone(),o.pixels_per_point).iter().filter_map(|m|match &m.primitive{egui::epaint::Primitive::Mesh(v)=>Some(v.vertices.iter().filter(|v|!v.pos.x.is_finite()||!v.pos.y.is_finite()).count()),_=>None}).sum::<usize>();
    assert_eq!(count,0,"actual egui viewport generated nonfinite vertices");
    assert!(o.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("无效几何"))));
    assert!(eng_qto::measurement_trace(&a.doc.entities[0]).is_err());
    dump(&ctx,o,"R13_zh_invalid");
    a.ui_lang=UiLang::EnUs;let o=full_frame(&mut a,&ctx,vec![]);
    assert!(o.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("Invalid geometry"))));
    dump(&ctx,o,"R13_en_invalid");
    let before=a.doc.entities[0].clone();
    assert!(a.doc.entities[0].dims.length==eng_core::FixedLength::ZERO);
    let mut repaired=before.clone();repaired.dims.length=eng_core::FixedLength::from_mm(1000);
    a.doc.entities[0]=repaired.clone();a.recompute_all();a.vp.fit_next=true;
    let o=full_frame(&mut a,&ctx,vec![]);
    assert!(!o.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("Invalid geometry"))));
    assert_eq!(a.doc.entities[0],repaired);
}

#[test]
fn r13_actual_wall_and_slab_views_with_openings_and_reference_boundaries(){
    use eng_core::{FixedLength,FixedPoint3D,ExactDimension3D,ExactOpening,OpeningOrientation};
    let mut a=EngCraftDesktopApp::initial();
    let mut wall=a.doc.entities[0].clone();wall.id=Uuid::new_v4();wall.name="R13 Wall / 1m x 2m opening".into();wall.category=EntityCategory::BimWall;
    wall.origin=FixedPoint3D::from_mm(1000,2000,0);wall.dims=ExactDimension3D::from_mm(4000,300,3000);wall.cylinder=None;wall.property_overrides.clear();
    wall.openings=vec![ExactOpening{id:"W1".into(),label:"Window".into(),orientation:Some(OpeningOrientation::WallXzThroughY),width:FixedLength::from_mm(1000),height:FixedLength::from_mm(2000),offset_x:FixedLength::from_mm(500),sill_height:FixedLength::from_mm(500)}];
    let mut slab=wall.clone();slab.id=Uuid::new_v4();slab.name="R13 Slab / 1m x 0.5m opening".into();slab.category=EntityCategory::BimSlab;slab.origin=FixedPoint3D::from_mm(6500,1500,1000);slab.dims=ExactDimension3D::from_mm(4000,3000,250);
    slab.openings[0].orientation=Some(OpeningOrientation::SlabXyThroughZ);slab.openings[0].height=FixedLength::from_mm(500);slab.openings[0].offset_x=FixedLength::from_mm(1000);
    let mut reference=wall.clone();reference.id=Uuid::new_v4();reference.name="Legacy DXF".into();reference.assembly_group="2D-DXF-Reconstructed".into();reference.openings.clear();reference.origin=FixedPoint3D::from_mm(6000,6000,0);reference.dims=ExactDimension3D::from_mm(2000,1000,1500);
    let mut unknown=wall.clone();unknown.id=Uuid::new_v4();unknown.name="MEP equipment".into();unknown.category=EntityCategory::MepEquipment;unknown.openings.clear();unknown.origin=FixedPoint3D::from_mm(1000,6000,0);unknown.dims=ExactDimension3D::from_mm(2000,1000,1500);
    let mut corrupt=wall.clone();corrupt.id=Uuid::new_v4();corrupt.name="Damaged profile".into();corrupt.openings.clear();corrupt.origin=FixedPoint3D::from_mm(4000,6000,0);corrupt.property_overrides.insert("engcraft.profile.v1".into(),"[{\"lo\":NaN}]".into());
    a.doc.entities=vec![wall.clone(),slab.clone(),reference.clone(),unknown.clone(),corrupt.clone()];
    let before=a.doc.entities.clone();a.recompute_all();a.switch_module(ModuleId::Features);
    assert_eq!(eng_qto::measurement_trace(&wall).unwrap().physical_net_volume_m3,Some(dec!(3)));
    assert_eq!(eng_qto::measurement_trace(&slab).unwrap().physical_net_volume_m3,Some(dec!(2.875)));
    assert!(eng_qto::measurement_trace(&reference).is_err());assert!(eng_qto::measurement_trace(&corrupt).is_err());
    assert!(eng_qto::measurement_trace(&unknown).unwrap().physical_net_volume_m3.is_none());
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);a.vp.fit_next=true;
    for _ in 0..8{let _=full_frame(&mut a,&ctx,vec![]);}let o=full_frame(&mut a,&ctx,vec![]);
    let labels=o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text()),_=>None}).collect::<Vec<_>>();
    for label in ["参照 · 非实体","仅包络 · 非真实轮廓","无效几何"]{assert!(labels.iter().any(|v|v.contains(label)),"missing {label}");}
    assert!(ctx.tessellate(o.shapes.clone(),o.pixels_per_point).iter().all(|m|match &m.primitive{egui::epaint::Primitive::Mesh(v)=>v.vertices.iter().all(|v|v.pos.x.is_finite()&&v.pos.y.is_finite()),_=>true}));
    dump(&ctx,o,"R13_zh_model");
    a.ui_lang=UiLang::EnUs;let o=full_frame(&mut a,&ctx,vec![]);dump(&ctx,o,"R13_en_model");
    // Actual orthogonal viewport, only the real wall then only the real slab.
    a.doc.entities=vec![wall.clone()];a.recompute_all();a.vp.yaw=0.;a.vp.pitch=0.;a.vp.fit_next=true;for _ in 0..4{let _=full_frame(&mut a,&ctx,vec![]);}let o=full_frame(&mut a,&ctx,vec![]);assert!(ctx.tessellate(o.shapes.clone(),o.pixels_per_point).iter().all(|m|match &m.primitive{egui::epaint::Primitive::Mesh(v)=>v.vertices.iter().all(|v|v.pos.x.is_finite()&&v.pos.y.is_finite()),_=>true}));dump(&ctx,o,"R13_en_wall_front");
    a.doc.entities=vec![slab.clone()];a.recompute_all();a.vp.pitch=std::f32::consts::FRAC_PI_2;a.vp.fit_next=true;for _ in 0..4{let _=full_frame(&mut a,&ctx,vec![]);}let o=full_frame(&mut a,&ctx,vec![]);assert!(ctx.tessellate(o.shapes.clone(),o.pixels_per_point).iter().all(|m|match &m.primitive{egui::epaint::Primitive::Mesh(v)=>v.vertices.iter().all(|v|v.pos.x.is_finite()&&v.pos.y.is_finite()),_=>true}));dump(&ctx,o,"R13_en_slab_top");
    a.doc.entities=before.clone();a.recompute_all();assert_eq!(a.doc.entities,before);
}

#[test]
fn r13_invalid_source_reopen_property_and_tree_remove_cancel_confirm(){
    let mut a=EngCraftDesktopApp::initial();a.doc.entities.truncate(1);
    let id=a.doc.entities[0].id;a.doc.entities[0].name="R13 damaged retained".into();
    a.doc.entities[0].dims.length=eng_core::FixedLength::from_mm(-1000);
    a.doc.entities[0].locked_by=None;
    a.recompute_all();let saved=a.doc.entities[0].clone();
    let data=eng_bundle::pack_ecp_bundle(&a.doc).unwrap();
    let root=std::env::temp_dir().join(format!("engos-r13-{}",Uuid::new_v4()));std::fs::create_dir_all(&root).unwrap();std::fs::write(root.join("invalid.ecp"),data).unwrap();
    let mut b=EngCraftDesktopApp::blank();b.export_dir=root.clone();b.open_project("invalid.ecp".into());
    assert_eq!(b.doc.entities[0],saved);assert!(eng_qto::measurement_trace(&b.doc.entities[0]).is_err());assert!(b.qto.lines.iter().all(|l|l.entity_id!=id));
    b.selected_id=Some(id);b.switch_module(ModuleId::Props);let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    for _ in 0..5{let _=full_frame(&mut b,&ctx,vec![]);}let o=full_frame(&mut b,&ctx,vec![]);
    assert!(o.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("实体净量待复核"))));dump(&ctx,o,"R13_zh_quantity_pending");
    b.switch_module(ModuleId::Features);let before=b.doc.entities.clone();
    fn open_delete(b:&mut EngCraftDesktopApp,ctx:&egui::Context){
        for _ in 0..6{let _=full_frame(b,ctx,vec![]);}let o=full_frame(b,ctx,vec![]);
        let p=o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text().starts_with("R13 damaged retained")&&s.clip_rect.contains(t.pos+t.galley.size()*0.5)=>Some(t.pos+t.galley.size()*0.5),_=>None}).unwrap();
        let _=full_frame(b,ctx,vec![egui::Event::PointerMoved(p)]);
        for pressed in [true,false]{let _=full_frame(b,ctx,vec![egui::Event::PointerButton{pos:p,button:egui::PointerButton::Secondary,pressed,modifiers:Default::default()}]);}
        full_click(b,ctx,"删除构件…");assert!(b.manager.has_pending_edit());
    }
    open_delete(&mut b,&ctx);assert_eq!(b.doc.entities,before);full_click(&mut b,&ctx,"取消");assert_eq!(b.doc.entities,before);assert!(!b.manager.has_pending_edit());
    open_delete(&mut b,&ctx);let o=full_frame(&mut b,&ctx,vec![]);dump(&ctx,o,"R13_zh_remove_review");full_click(&mut b,&ctx,"确认删除");assert!(b.doc.entities.is_empty());
    assert_eq!(eng_bundle::unpack_ecp_bundle(&std::fs::read(root.join("invalid.ecp")).unwrap()).unwrap().1.entities,before);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn r13_invalid_float_inputs_and_reference_mesh_never_become_solid(){
    let mut a=EngCraftDesktopApp::initial();a.doc.entities.truncate(1);
    let mut e=a.doc.entities[0].clone();e.cylinder=None;e.openings.clear();e.property_overrides.clear();
    for raw in ["[]","[{\"lo\":NaN}]","[{\"lo\":1e999}]","[{\"lo\":0,\"hi\":3,\"area\":null}]"]{
        e.property_overrides.insert("engcraft.profile.v1".into(),raw.into());assert!(eng_qto::measurement_trace(&e).is_err());
    }
    e.property_overrides.clear();e.property_overrides.insert(crate::exchange::MESH.into(),"{\"points\":[[0,0,0],[1e999,1,1],[1,1,1]],\"faces\":[[0,1,2]]}".into());
    assert!(e.is_reference_geometry());assert!(!crate::exchange::valid_view_mesh(&e));assert!(eng_qto::measurement_trace(&e).is_err());
    let raw=serde_json::to_string(&e.dims).unwrap();let bad=raw.replacen(&e.dims.length.as_nm().to_string(),"NaN",1);
    assert!(serde_json::from_str::<eng_core::ExactDimension3D>(&bad).is_err());
}

#[test]
fn ui04a_actual_hover_shift_option_and_click(){
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);let mut a=EngCraftDesktopApp::initial();a.switch_module(ModuleId::Sketch);
    let mut time=0.0;
    let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
    let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,mods:egui::Modifiers|{time+=0.7;full_frame_input(a,&ctx,events,mods,Some(time))};
    for _ in 0..4{let _=step(&mut a,vec![],Default::default());}
    let o=step(&mut a,vec![],Default::default());assert!(!labels(&o).iter().any(|t|t=="直线"));dump(&ctx,o,"UI04A_01_zh_idle");
    let p=crate::action_help::test_position(&ctx,"直线").unwrap();let doc=serde_json::to_value(&a.doc).unwrap();
    let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());
    for _ in 0..3{let _=step(&mut a,vec![],Default::default());}
    let o=step(&mut a,vec![],Default::default());let l=labels(&o);assert!(l.iter().any(|t|t=="直线"),"{l:?}");assert!(!l.iter().any(|t|t=="操作指南"));dump(&ctx,o,"UI04A_01_zh_hover");
    let shift=egui::Modifiers{shift:true,..Default::default()};
    for _ in 0..3{let _=step(&mut a,vec![],shift);}
    let o=step(&mut a,vec![],shift);let l=labels(&o);for key in ["功能","操作指南","功能示例","绘制连续直线段。","点击起点、后续点；返回起点闭合，右键结束。","绘制四条边组成矩形。"]{assert!(l.iter().any(|t|t==key),"missing detail {key}: {l:?}");}dump(&ctx,o,"UI04A_01_zh_shift");
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc,"hover must not execute command");
    // Release modifier; detailed content closes without click.
    let o=step(&mut a,vec![],Default::default());assert!(!labels(&o).iter().any(|t|t=="操作指南"));
    for pressed in [true,false]{let _=step(&mut a,vec![egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}],Default::default());}
    assert!(a.cad_active());assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc,"opening tool only stages work");
    // New independent model view for Option/Alt help.
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);let mut time=0.;
    let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,mods:egui::Modifiers|{time+=0.7;full_frame_input(a,&ctx,events,mods,Some(time))};
    let mut b=EngCraftDesktopApp::initial();b.switch_module(ModuleId::Features);b.ui_lang=UiLang::EnUs;
    let _=step(&mut b,vec![egui::Event::PointerGone],Default::default());for _ in 0..4{let _=step(&mut b,vec![],Default::default());}
    let o=step(&mut b,vec![],Default::default());dump(&ctx,o,"UI04A_02_en_idle");
    let p=crate::action_help::test_position(&ctx,"拉伸凸台").unwrap();let doc=serde_json::to_value(&b.doc).unwrap();
    let _=step(&mut b,vec![egui::Event::PointerMoved(p)],Default::default());for _ in 0..4{let _=step(&mut b,vec![],Default::default());}
    let o=step(&mut b,vec![],Default::default());assert!(labels(&o).iter().any(|t|t=="Extrude boss"),"normal English help absent at {p:?}");
    let alt=egui::Modifiers{alt:true,..Default::default()};
    for _ in 0..4{let _=step(&mut b,vec![],alt);}
    let o=step(&mut b,vec![],alt);let l=labels(&o);for key in ["Extrude boss","Function","How to use","Example","Create a prismatic layer-body candidate from a closed profile.","Select a sketch, enter positive height, confirm preview.","Extrude 1000×500 mm by 200 mm."]{assert!(l.iter().any(|t|t==key),"missing detail {key}: {l:?}");}dump(&ctx,o,"UI04A_02_en_option");
    assert_eq!(serde_json::to_value(&b.doc).unwrap(),doc);
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);let mut time=0.;
    let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,mods:egui::Modifiers|{time+=0.7;full_frame_input(a,&ctx,events,mods,Some(time))};
    let mut c=EngCraftDesktopApp::blank();c.ui_lang=UiLang::EnUs;c.switch_module(ModuleId::Drawing2D);
    let _=step(&mut c,vec![egui::Event::PointerGone],Default::default());for _ in 0..4{let _=step(&mut c,vec![],Default::default());}
    let o=step(&mut c,vec![],Default::default());dump(&ctx,o,"UI04A_03_en_idle");
    let p=crate::action_help::test_position(&ctx,"新建图纸").unwrap();let doc=serde_json::to_value(&c.doc).unwrap();
    let _=step(&mut c,vec![egui::Event::PointerMoved(p)],Default::default());for _ in 0..4{let _=step(&mut c,vec![],alt);}
    let o=step(&mut c,vec![],alt);assert!(labels(&o).iter().any(|t|t=="New sheet"));assert!(labels(&o).iter().any(|t|t=="Create blank A3 frame without views."));dump(&ctx,o,"UI04A_03_en_option");assert_eq!(serde_json::to_value(&c.doc).unwrap(),doc);
}

#[test]
fn ui04b_secondary_and_module04_primary_no_persistent_action_text(){
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);let mut a=EngCraftDesktopApp::initial();a.switch_module(ModuleId::Sketch);a.sidebar.pages[0]=4;
    for _ in 0..4{let _=full_frame(&mut a,&ctx,vec![]);}let o=full_frame(&mut a,&ctx,vec![]);
    assert!(!o.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="检查闭合轮廓与面积")),"real secondary sketch action still text");
    a.switch_module(ModuleId::Props);for _ in 0..4{let _=full_frame(&mut a,&ctx,vec![]);}let o=full_frame(&mut a,&ctx,vec![]);
    assert!(!o.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="清空Draft")),"real properties action still text");
}

#[test]
fn ui04b_actual_secondary_and_cross_module_context_help(){
    fn run(a:&mut EngCraftDesktopApp,key:&str,name:&str,english:bool,alt:bool,expect:[&str;3],click_action:bool){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);let mut time=0.;
        let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,mods:egui::Modifiers|{time+=0.7;full_frame_input(a,&ctx,events,mods,Some(time))};
        let texts=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        for _ in 0..5{let _=step(a,vec![],Default::default());}
        let o=step(a,vec![],Default::default());assert!(!texts(&o).iter().any(|t|t==key),"persistent action text {key}");dump(&ctx,o,&format!("UI04B_{name}_idle"));
        let target=crate::action_help::test_position(&ctx,key).unwrap_or_else(||panic!("actual response unavailable {key}"));
        let before=serde_json::to_value(&a.doc).unwrap();
        let _=step(a,vec![egui::Event::PointerMoved(target)],Default::default());
        for _ in 0..4{let _=step(a,vec![],Default::default());}
        let o=step(a,vec![],Default::default());let l=texts(&o);let help=crate::action_help::lookup(key,english).unwrap();
        assert!(l.iter().any(|t|t==help.title),"missing normal hover {}",help.title);
        assert!(!l.iter().any(|t|t==if english{"How to use"}else{"操作指南"}));
        let mods=if alt{egui::Modifiers{alt:true,..Default::default()}}else{egui::Modifiers{shift:true,..Default::default()}};
        for _ in 0..4{let _=step(a,vec![],mods);}
        let o=step(a,vec![],mods);let l=texts(&o);
        let headings=if english{["Function","How to use","Example"]}else{["功能","操作指南","功能示例"]};
        for key in headings.into_iter().chain(expect){assert!(l.iter().any(|t|t==key),"missing detail {key}: {l:?}");}
        dump(&ctx,o,&format!("UI04B_{name}_detail"));
        assert_eq!(serde_json::to_value(&a.doc).unwrap(),before,"hover must not commit");
        let o=step(a,vec![],Default::default());assert!(!texts(&o).iter().any(|t|t==headings[1]));
        if click_action{for pressed in [true,false]{let _=step(a,vec![egui::Event::PointerButton{pos:target,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}],Default::default());}}
    }
    let mut sketch=EngCraftDesktopApp::initial();sketch.switch_module(ModuleId::Sketch);sketch.sidebar.pages[0]=4;
    run(&mut sketch,"检查闭合轮廓与面积","01_zh_profile",false,false,["检查草图闭合拓扑和数值净面积，不提交特征。","完成绘制后点击，处理不闭合或相交问题。","100×60mm矩形面积6000mm²。"],true);
    let mut drawing=EngCraftDesktopApp::blank();drawing.ui_lang=UiLang::EnUs;drawing.switch_module(ModuleId::Drawing2D);
    run(&mut drawing,"放大","03_en_zoom",true,true,["Increase sheet display zoom without changing drawing scale.","Click once to zoom in by factor 1.25.","Inspect title-block details."],true);
    let mut props=EngCraftDesktopApp::initial();props.switch_module(ModuleId::Props);let before=props.doc.entities.clone();
    run(&mut props,"清空Draft","04_zh_clear",false,false,["生成移除选中构件双标签的审核候选。","选构件，检查锁及量价变化后确认。","将待复核分类退回草稿。"],true);
    assert_eq!(props.doc.entities,before);assert!(props.manager.rules.is_some(),"actual clearing must stage review, not mutate source");
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut props,&ctx,"取消批配");assert_eq!(props.doc.entities,before);assert!(props.manager.rules.is_none());
    let mut analysis=EngCraftDesktopApp::blank();analysis.ui_lang=UiLang::EnUs;analysis.switch_module(ModuleId::Simulation);
    run(&mut analysis,"▶ 运行算例","05_en_run",true,true,["Run supported analytical screening for current inputs.","Review model, material, boundary/load/limit, run; invalid inputs refused.","Run structural case for a 4 m solid rectangular beam."],true);
    assert!(analysis.sim_result.is_none());assert!(analysis.doc.simulation_cases.is_empty());
    let mut assembly=EngCraftDesktopApp::initial();assembly.switch_module(ModuleId::Assembly);
    run(&mut assembly,"配合","06_zh_mates",false,false,["打开可支持的配合类型选择。","选目标与参考面，预览定位并确认。","建立受支持的单轴面对面配合。"],false);
}

#[test]
fn ui04c_existing_07_09_actions_no_persistent_text(){
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Motion4D);a.sidebar.pages[6]=5;
    for _ in 0..4{let _=full_frame(&mut a,&ctx,vec![]);}let o=full_frame(&mut a,&ctx,vec![]);
    assert!(!o.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="运行动态路径碰撞扫描")),"real dynamic scan still paints action text");
    a.switch_module(ModuleId::Costing);for _ in 0..4{let _=full_frame(&mut a,&ctx,vec![]);}let o=full_frame(&mut a,&ctx,vec![]);
    assert!(!o.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="固定风险加成")),"real cost ribbon still paints action text");
}

#[test]
fn ui04c_real_hover_shift_option_release_and_guarded_clicks(){
    fn run(a:&mut EngCraftDesktopApp,key:&str,name:&str,english:bool,alt:bool,click_action:bool,disabled:bool){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);let mut time=0.;
        let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,mods:egui::Modifiers|{time+=0.7;full_frame_input(a,&ctx,events,mods,Some(time))};
        let texts=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let help=crate::action_help::lookup(key,english).unwrap();
        for _ in 0..5{let _=step(a,vec![],Default::default());}
        let o=step(a,vec![],Default::default());assert!(!texts(&o).iter().any(|t|t==help.title),"persistent action text {key}");dump(&ctx,o,&format!("UI04C_{name}_idle"));
        let target=crate::action_help::test_position(&ctx,key).unwrap_or_else(||panic!("actual response unavailable {key}"));
        let before=serde_json::to_value(&a.doc).unwrap();
        let _=step(a,vec![egui::Event::PointerMoved(target)],Default::default());for _ in 0..4{let _=step(a,vec![],Default::default());}
        let o=step(a,vec![],Default::default());let l=texts(&o);assert!(l.iter().any(|t|t==help.title),"missing normal hover {}",help.title);assert!(!l.iter().any(|t|t==if english{"How to use"}else{"操作指南"}));
        let mods=if alt{egui::Modifiers{alt:true,..Default::default()}}else{egui::Modifiers{shift:true,..Default::default()}};
        for _ in 0..4{let _=step(a,vec![],mods);}
        let o=step(a,vec![],mods);let l=texts(&o);let headings=if english{["Function","How to use","Example"]}else{["功能","操作指南","功能示例"]};
        for key in headings.into_iter().chain([help.function,help.steps,help.example]){assert!(l.iter().any(|t|t==key),"missing detail {key}: {l:?}");}
        if disabled{assert!(l.iter().any(|t|t.contains(if english{"Unavailable until"}else{"当前条件未满足"})));}
        dump(&ctx,o,&format!("UI04C_{name}_detail"));
        assert_eq!(serde_json::to_value(&a.doc).unwrap(),before,"hover must not commit");
        let o=step(a,vec![],Default::default());assert!(!texts(&o).iter().any(|t|t==headings[1]));
        if click_action{for pressed in [true,false]{let _=step(a,vec![egui::Event::PointerButton{pos:target,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}],Default::default());}}
        if disabled{assert_eq!(serde_json::to_value(&a.doc).unwrap(),before,"disabled action must not commit");}
    }
    let mut motion=EngCraftDesktopApp::blank();motion.switch_module(ModuleId::Motion4D);motion.sidebar.pages[6]=5;
    run(&mut motion,"运行动态路径碰撞扫描","07_zh_dynamic",false,false,true,false);
    assert!(motion.doc.imported_motion.current.is_none());assert_eq!(motion.external_audit_evidence()["state"],"no_import");assert!(motion.external_completion_check().is_err());
    let mut qto=EngCraftDesktopApp::initial();qto.ui_lang=UiLang::EnUs;qto.switch_module(ModuleId::Qto);qto.sidebar.pages[7]=6;
    let original=serde_json::to_value(&qto.doc.costing_config).unwrap();run(&mut qto,"编辑项目精度","08_en_precision",true,true,true,false);
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut qto,&ctx,"预览数量精度");assert_eq!(serde_json::to_value(&qto.doc.costing_config).unwrap(),original);
    run(&mut qto,"确认数量精度","08_en_disabled",true,true,true,true);assert_eq!(serde_json::to_value(&qto.doc.costing_config).unwrap(),original);
    full_click(&mut qto,&ctx,"取消精度候选");assert_eq!(serde_json::to_value(&qto.doc.costing_config).unwrap(),original);
    let mut cost=EngCraftDesktopApp::initial();cost.switch_module(ModuleId::Costing);let original=serde_json::to_value(&cost.doc.costing_config).unwrap();
    run(&mut cost,"固定风险加成","09_zh_risk",false,false,true,false);assert_eq!(serde_json::to_value(&cost.doc.costing_config).unwrap(),original);
    let mut fees=EngCraftDesktopApp::initial();fees.ui_lang=UiLang::EnUs;fees.switch_module(ModuleId::Costing);fees.sidebar.pages[8]=4;
    let original=serde_json::to_value(&fees.doc.costing_config).unwrap();run(&mut fees,"编辑费用规则","09_en_fee",true,true,true,false);
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut fees,&ctx,"预览费用规则");assert_eq!(serde_json::to_value(&fees.doc.costing_config).unwrap(),original);assert!(fees.doc.cost_audit.is_empty());
    full_click(&mut fees,&ctx,"取消费用草稿");assert_eq!(serde_json::to_value(&fees.doc.costing_config).unwrap(),original);
}

#[test]
fn ui04d_actual_hover_guards_and_candidate_choice(){
    fn run(a:&mut EngCraftDesktopApp,key:&str,name:&str,english:bool,alt:bool,click_action:bool,disabled:bool){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);let mut time=0.;
        let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,mods:egui::Modifiers|{time+=0.7;full_frame_input(a,&ctx,events,mods,Some(time))};
        let texts=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let help=crate::action_help::lookup(key,english).unwrap();
        for _ in 0..5{let _=step(a,vec![],Default::default());}
        let o=step(a,vec![],Default::default());assert!(!texts(&o).iter().any(|t|t==help.title),"persistent action text {key}");dump(&ctx,o,&format!("UI04D_{name}_idle"));
        let target=crate::action_help::test_position(&ctx,key).unwrap_or_else(||panic!("actual response unavailable {key}"));
        let before=serde_json::to_value(&a.doc).unwrap();
        let _=step(a,vec![egui::Event::PointerMoved(target)],Default::default());for _ in 0..4{let _=step(a,vec![],Default::default());}
        let o=step(a,vec![],Default::default());let l=texts(&o);assert!(l.iter().any(|t|t==help.title),"missing normal hover {}",help.title);assert!(!l.iter().any(|t|t==if english{"How to use"}else{"操作指南"}));
        let mods=if alt{egui::Modifiers{alt:true,..Default::default()}}else{egui::Modifiers{shift:true,..Default::default()}};
        for _ in 0..4{let _=step(a,vec![],mods);}
        let o=step(a,vec![],mods);let l=texts(&o);let headings=if english{["Function","How to use","Example"]}else{["功能","操作指南","功能示例"]};
        for key in headings.into_iter().chain([help.function,help.steps,help.example]){assert!(l.iter().any(|t|t==key),"missing detail {key}: {l:?}");}
        if disabled{assert!(l.iter().any(|t|t.contains(if english{"Unavailable until"}else{"当前条件未满足"})));}
        dump(&ctx,o,&format!("UI04D_{name}_detail"));
        assert_eq!(serde_json::to_value(&a.doc).unwrap(),before,"hover must not commit");
        let o=step(a,vec![],Default::default());assert!(!texts(&o).iter().any(|t|t==headings[1]));
        if click_action{for pressed in [true,false]{let _=step(a,vec![egui::Event::PointerButton{pos:target,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}],Default::default());}}
        if disabled{assert_eq!(serde_json::to_value(&a.doc).unwrap(),before,"disabled action must not commit");}
    }
    let mut audit=EngCraftDesktopApp::blank();audit.switch_module(ModuleId::Audit);audit.sidebar.pages[9]=3;
    let before=serde_json::to_value(&audit.doc).unwrap();run(&mut audit,"编辑项目规则","10_zh_rules",false,false,true,false);
    run(&mut audit,"确认项目规则","10_zh_disabled",false,false,true,true);
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut audit,&ctx,"取消规则编辑");assert_eq!(serde_json::to_value(&audit.doc).unwrap(),before);
    audit.ui_lang=UiLang::EnUs;audit.sidebar.pages[9]=4;run(&mut audit,"冻结审计证据","10_en_frozen_disabled",true,true,true,true);
    let mut vo=EngCraftDesktopApp::initial();vo.ui_lang=UiLang::EnUs;vo.switch_module(ModuleId::Phase4Vo);vo.sidebar.pages[10]=0;
    let before=serde_json::to_value(&vo.doc).unwrap();run(&mut vo,"冻结变更估算","11_en_freeze_disabled",true,true,true,true);
    run(&mut vo,"锁定当前为基准","11_en_baseline",true,true,true,false);assert!(vo.vo_has_pending());
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut vo,&ctx,"确认基准");assert!(vo.doc.vo_baseline.is_none());full_click(&mut vo,&ctx,"取消基准候选");assert_eq!(serde_json::to_value(&vo.doc).unwrap(),before);
    let mut sync=EngCraftDesktopApp::blank();sync.ui_lang=UiLang::EnUs;sync.switch_module(ModuleId::SyncOperation);run(&mut sync,"登录","12_en_login",true,true,false,false);
    let mut p=EngCraftDesktopApp::blank();p.ai_prompt="建一个 5.5米 x 2.2米 x 2.4米 的钢结构模块化水泵撬块".into();p.ai_run_prompt();assert!(p.proposal_has_pending());
    p.ai_prompt="建一道 8米 x 0.3米 x 4.2米 的 PIR 保温外墙".into();p.ai_run_prompt();let before=serde_json::to_value(&p.doc).unwrap();run(&mut p,"确认添加","shared_zh_disabled",false,false,true,true);
    run(&mut p,"保留原候选","shared_zh_keep",false,false,true,false);assert!(p.proposal_has_pending());assert_eq!(serde_json::to_value(&p.doc).unwrap(),before);
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut p,&ctx,"取消");assert!(!p.proposal_has_pending());assert_eq!(serde_json::to_value(&p.doc).unwrap(),before);
}

#[test]
fn ui04e_actual_welcome_and_legacy_flyout_hover_guards(){
 fn hover(a:&mut EngCraftDesktopApp,ctx:&egui::Context,key:&str,name:&str,english:bool,click_action:bool){
  let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,mods:egui::Modifiers|{time+=0.05;full_frame_input(a,ctx,events,mods,Some(time))};
  let texts=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
  let help=crate::action_help::lookup(key,english).unwrap();for _ in 0..8{let _=step(a,vec![],Default::default());}
  let o=step(a,vec![],Default::default());assert!(!texts(&o).iter().any(|t|t==help.title),"persistent action {key}");dump(ctx,o,&format!("UI04E_{name}_idle"));
  let p=crate::action_help::test_position(ctx,key).unwrap_or_else(||panic!("missing actual action {key}"));let before=serde_json::to_value(&a.doc).unwrap();
  let _=step(a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());let _=step(a,vec![egui::Event::PointerMoved(p)],Default::default());for _ in 0..20{let _=step(a,vec![],Default::default());}let o=step(a,vec![],Default::default());let l=texts(&o);assert!(l.iter().any(|t|t==help.title),"missing name {} {l:?}; target {p:?}; current {:?}; pointer {:?}; layer {:?}",help.title,crate::action_help::test_position(ctx,key),ctx.input(|i|i.pointer.hover_pos()),ctx.layer_id_at(p));assert!(!l.iter().any(|t|t==if english{"How to use"}else{"操作指南"}));
  let mods=if english{egui::Modifiers{alt:true,..Default::default()}}else{egui::Modifiers{shift:true,..Default::default()}};
  for _ in 0..8{let _=step(a,vec![],mods);}let o=step(a,vec![],mods);let l=texts(&o);let headings=if english{["Function","How to use","Example"]}else{["功能","操作指南","功能示例"]};for k in headings.into_iter().chain([help.function,help.steps,help.example]){assert!(l.iter().any(|t|t==k),"missing detail {k}: {l:?}");}
  dump(ctx,o,&format!("UI04E_{name}_detail"));assert_eq!(serde_json::to_value(&a.doc).unwrap(),before,"hover changed the project");let o=step(a,vec![],Default::default());assert!(!texts(&o).iter().any(|t|t==headings[1]));
  if click_action{let p=crate::action_help::test_position(ctx,key).unwrap();for pressed in [true,false]{let _=step(a,vec![egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}],Default::default());}}
 }
 let mut a=EngCraftDesktopApp::blank();let ctx=egui::Context::default();install_solidworks_theme(&ctx);stable_dialog_click(&mut a,&ctx,"欢迎对话框 / 新建 (Welcome)");assert!(a.welcome_open);hover(&mut a,&ctx,"2D工程图","welcome_zh_drawings",false,true);assert!(!a.welcome_open);assert_eq!(a.active_module,ModuleId::Drawing2D);assert!(a.doc.entities.is_empty());
 let mut b=EngCraftDesktopApp::blank();b.ui_lang=UiLang::EnUs;let ctx=egui::Context::default();install_solidworks_theme(&ctx);stable_dialog_click(&mut b,&ctx,"欢迎对话框 / 新建 (Welcome)");hover(&mut b,&ctx,"AI 自然语言快速建模","welcome_en_ai",true,true);assert_eq!(b.task_tab,TaskTab::Ai);assert!(!b.welcome_open);
 b.ai_prompt="建一个 5.5米 x 2.2米 x 2.4米 的钢结构模块化水泵撬块".into();b.ai_run_prompt();assert!(b.proposal_has_pending());let before=serde_json::to_value(&b.doc).unwrap();stable_dialog_click(&mut b,&ctx,"欢迎对话框 / 新建 (Welcome)");stable_dialog_click(&mut b,&ctx,"New blank project");stable_dialog_click(&mut b,&ctx,"确认新建空白工程");assert_eq!(serde_json::to_value(&b.doc).unwrap(),before);assert!(b.proposal_has_pending());assert!(!b.welcome_open);for _ in 0..8{let _=full_frame(&mut b,&ctx,vec![]);}let o=full_frame(&mut b,&ctx,vec![]);assert!(label_pos(&o,"Action blocked; current project retained").is_some());dump(&ctx,o,"UI04E_welcome_guard_en");
 let mut t=EngCraftDesktopApp::blank();t.active_industry=IndustrySector::Bridge;let ctx=egui::Context::default();install_solidworks_theme(&ctx);stable_dialog_click(&mut t,&ctx,"行业库");hover(&mut t,&ctx,"新建矩形空心箱梁","industry_zh_box",false,true);assert!(t.doc.entities.is_empty());assert!(t.box_girder_pending());stable_dialog_click(&mut t,&ctx,"取消箱梁参数");assert!(!t.box_girder_pending());assert!(t.doc.entities.is_empty());
 let mut cost=EngCraftDesktopApp::initial();cost.ui_lang=UiLang::EnUs;cost.switch_module(ModuleId::Costing);let before=serde_json::to_value(&cost.doc.costing_config).unwrap();let ctx=egui::Context::default();install_solidworks_theme(&ctx);stable_dialog_click(&mut cost,&ctx,"新增费用");hover(&mut cost,&ctx,"间接与措施费候选 3.5%","fee_en_quick",true,true);assert!(cost.fee_pending());assert_eq!(serde_json::to_value(&cost.doc.costing_config).unwrap(),before);stable_dialog_click(&mut cost,&ctx,"取消费用草稿");assert!(!cost.fee_pending());assert_eq!(serde_json::to_value(&cost.doc.costing_config).unwrap(),before);assert!(cost.doc.cost_audit.is_empty());
}

#[test]
fn ui04e_actual_catalogue_target_and_invalid_save_form(){
 let mut a=EngCraftDesktopApp::blank();a.catalog.query="循环水泵".into();let ctx=egui::Context::default();install_solidworks_theme(&ctx);let before=serde_json::to_value(&a.doc).unwrap();
 let mut time=0.;let mut render=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|{time+=0.05;ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,1100.))),events,time:Some(time),..Default::default()},|ctx|{a.top_bar(ctx);egui::SidePanel::right("actual-library-panel").exact_width(290.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|a.props_library_panel(ui));});egui::CentralPanel::default().show(ctx,|_|{});a.proposal_window(ctx);})};
 for _ in 0..10{let _=render(&mut a,vec![]);}let o=render(&mut a,vec![]);assert!(label_pos(&o,"循环水泵").is_some());assert!(label_pos(&o,"预览设计库占位").is_none());let p=crate::action_help::test_position(&ctx,"预览设计库占位 · 循环水泵").unwrap();
 for pressed in [true,false]{let _=render(&mut a,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}assert!(a.proposal_has_pending());assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
 for _ in 0..10{let _=render(&mut a,vec![]);}let o=render(&mut a,vec![]);dump(&ctx,o,"UI04E_catalogue_zh_preview");let p=crate::action_help::test_position(&ctx,"取消").unwrap();for pressed in [true,false]{let _=render(&mut a,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}assert!(!a.proposal_has_pending());assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
 let mut f=EngCraftDesktopApp::blank();f.ui_lang=UiLang::EnUs;let before=serde_json::to_value(&f.doc).unwrap();let ctx=egui::Context::default();install_solidworks_theme(&ctx);stable_dialog_click(&mut f,&ctx,"File");stable_dialog_click(&mut f,&ctx,"Save as / switch project file");let o=full_frame(&mut f,&ctx,vec![]);dump(&ctx,o,"UI04E_save_form_en_disabled");stable_dialog_click(&mut f,&ctx,"另存为新文件");assert_eq!(serde_json::to_value(&f.doc).unwrap(),before);assert!(!f.export_dir.exists());
}

pub(crate) fn full_has_label(a:&mut EngCraftDesktopApp,ctx:&egui::Context,name:&str)->bool{
    for _ in 0..8{let _=full_frame(a,ctx,vec![]);}
    let o=full_frame(a,ctx,vec![]);label_pos(&o,name).is_some()
}

#[test]
fn r18a_actual_transform_icon_hover_shift_option_release(){
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Sketch);
    let doc=serde_json::to_value(&a.doc).unwrap();
    for en in [false,true]{
        a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        stable_dialog_click(&mut a,&ctx,"草图变换");
        let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
        for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
        let h=crate::action_help::lookup("草图圆周阵列",en).unwrap();
        assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.title.into()));
        let p=crate::action_help::test_position(&ctx,"草图圆周阵列").unwrap();
        let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());
        let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());
        for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
        let normal=step(&mut a,vec![],Default::default());let l=labels(&normal);
        assert!(l.contains(&h.title.into()),"hover en={en}, {p:?}, labels={l:?}; current {:?}; pointer {:?}; layer {:?}",crate::action_help::test_position(&ctx,"草图圆周阵列"),ctx.input(|i|i.pointer.hover_pos()),ctx.layer_id_at(p));
        assert!(!l.contains(&h.steps.into()));
        let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}
        let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);
        for key in [h.function,h.steps,h.example]{assert!(l.contains(&key.into()),"missing tooltip {key}: {l:?}");}
        dump(&ctx,detailed,if en{"R18A_en_option_help"}else{"R18A_zh_shift_help"});
        let l=labels(&step(&mut a,vec![],Default::default()));assert!(!l.contains(&h.steps.into()));
    }
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
}

#[test]
fn r18b_actual_pair_icon_hover_shift_option_release(){
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Sketch);
    let doc=serde_json::to_value(&a.doc).unwrap();
    for en in [false,true]{
        a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        stable_dialog_click(&mut a,&ctx,"直线边界编辑");
        let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
        for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
        let h=crate::action_help::lookup("两线圆角",en).unwrap();
        assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.title.into()));
        let p=crate::action_help::test_position(&ctx,"两线圆角").unwrap();
        let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());
        let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());
        for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
        let normal=step(&mut a,vec![],Default::default());let l=labels(&normal);
        assert!(l.contains(&h.title.into()),"hover en={en}, {p:?}, labels={l:?}; current {:?}; pointer {:?}; layer {:?}",crate::action_help::test_position(&ctx,"两线圆角"),ctx.input(|i|i.pointer.hover_pos()),ctx.layer_id_at(p));
        assert!(!l.contains(&h.steps.into()));
        let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}
        let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);
        for key in [h.function,h.steps,h.example]{assert!(l.contains(&key.into()),"missing tooltip {key}: {l:?}");}
        dump(&ctx,detailed,if en{"R18B_en_option_help"}else{"R18B_zh_shift_help"});
        let l=labels(&step(&mut a,vec![],Default::default()));assert!(!l.contains(&h.steps.into()));
    }
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
}

#[test]
fn r18c_actual_set_icon_hover_shift_option_release(){
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Sketch);
    let doc=serde_json::to_value(&a.doc).unwrap();
    for en in [false,true]{
        a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        stable_dialog_click(&mut a,&ctx,"草图集合编辑");
        let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
        for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
        let h=crate::action_help::lookup("矩形草图阵列",en).unwrap();
        assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.title.into()));
        let p=crate::action_help::test_position(&ctx,"矩形草图阵列").unwrap();
        let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());
        let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());
        for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
        let normal=step(&mut a,vec![],Default::default());let l=labels(&normal);
        assert!(l.contains(&h.title.into()),"hover en={en}, {p:?}, labels={l:?}; current {:?}; pointer {:?}; layer {:?}",crate::action_help::test_position(&ctx,"矩形草图阵列"),ctx.input(|i|i.pointer.hover_pos()),ctx.layer_id_at(p));
        assert!(!l.contains(&h.steps.into()));
        let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}
        let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);
        for key in [h.function,h.steps,h.example]{assert!(l.contains(&key.into()),"missing tooltip {key}: {l:?}");}
        dump(&ctx,detailed,if en{"R18C_en_option_help"}else{"R18C_zh_shift_help"});
        let l=labels(&step(&mut a,vec![],Default::default()));assert!(!l.contains(&h.steps.into()));
    }
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
}

#[test]
fn r18d_actual_intersection_icon_hover_shift_option_release(){
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Features);
    let doc=serde_json::to_value(&a.doc).unwrap();
    for en in [false,true]{
        a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
        for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
        let h=crate::action_help::lookup("实体交集",en).unwrap();
        assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.title.into()));
        let p=crate::action_help::test_position(&ctx,"实体交集").unwrap();
        let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());
        let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());
        for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
        let normal=step(&mut a,vec![],Default::default());let l=labels(&normal);
        assert!(l.contains(&h.title.into()),"hover en={en}, {p:?}, labels={l:?}; current {:?}; pointer {:?}; layer {:?}",crate::action_help::test_position(&ctx,"实体交集"),ctx.input(|i|i.pointer.hover_pos()),ctx.layer_id_at(p));
        assert!(!l.contains(&h.steps.into()));
        let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}
        let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);
        for key in [h.function,h.steps,h.example]{assert!(l.contains(&key.into()),"missing tooltip {key}: {l:?}");}
        dump(&ctx,detailed,if en{"R18D_en_option_help"}else{"R18D_zh_shift_help"});
        let l=labels(&step(&mut a,vec![],Default::default()));assert!(!l.contains(&h.steps.into()));
    }
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
}

#[test]
fn r18e_model_check_action_hover_shift_option_release(){
    let mut a=EngCraftDesktopApp::blank();a.doc=seed::build_seed_project();a.selected_id=Some(a.doc.entities[0].id);a.switch_module(ModuleId::Features);let doc=serde_json::to_value(&a.doc).unwrap();
    for en in [false,true]{a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        full_click(&mut a,&ctx,if en{"Model inspection"}else{"模型检查"});let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
        let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        for _ in 0..8{let _=step(&mut a,vec![],Default::default());}let p=crate::action_help::test_position(&ctx,"实体几何体检").unwrap();let h=crate::action_help::lookup("实体几何体检",en).unwrap();
        let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
        let l=labels(&step(&mut a,vec![],Default::default()));assert!(l.contains(&h.title.into()),"{l:?}");assert!(!l.contains(&h.steps.into()));
        let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);
        for field in [h.function,h.steps,h.example]{assert!(l.contains(&field.into()),"Missing {field}: {l:?}");}dump(&ctx,detailed,if en{"R18E_en_option_help"}else{"R18E_zh_shift_help"});assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.steps.into()));
    }
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
}

#[test]
fn r18g_actual_grid_icon_hover_shift_option_release(){
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Features);
    let doc=serde_json::to_value(&a.doc).unwrap();
    for en in [false,true]{
        a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
        for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
        let h=crate::action_help::lookup("矩形实体阵列",en).unwrap();
        assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.title.into()));
        let p=crate::action_help::test_position(&ctx,"矩形实体阵列").unwrap();
        let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());
        let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());
        for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
        let normal=step(&mut a,vec![],Default::default());let l=labels(&normal);
        assert!(l.contains(&h.title.into()),"hover en={en}, {p:?}, labels={l:?}; current {:?}; pointer {:?}; layer {:?}",crate::action_help::test_position(&ctx,"矩形实体阵列"),ctx.input(|i|i.pointer.hover_pos()),ctx.layer_id_at(p));
        assert!(!l.contains(&h.steps.into()));
        let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}
        let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);
        for key in [h.function,h.steps,h.example]{assert!(l.contains(&key.into()),"missing tooltip {key}: {l:?}");}
        dump(&ctx,detailed,if en{"R18G_en_option_help"}else{"R18G_zh_shift_help"});
        let l=labels(&step(&mut a,vec![],Default::default()));assert!(!l.contains(&h.steps.into()));
    }
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
}

#[test]
fn r18h_actual_independent_layout_icon_hover_shift_option_release(){
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Drawing2D);
    let doc=serde_json::to_value(&a.doc).unwrap();
    for en in [false,true]{
        a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
        for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
        let h=crate::action_help::lookup("独立视图布置",en).unwrap();
        assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.title.into()));
        let p=crate::action_help::test_position(&ctx,"独立视图布置").unwrap();
        let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());
        let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());
        for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
        let normal=step(&mut a,vec![],Default::default());let l=labels(&normal);
        assert!(l.contains(&h.title.into()),"hover en={en}, {p:?}, labels={l:?}; current {:?}; pointer {:?}; layer {:?}",crate::action_help::test_position(&ctx,"独立视图布置"),ctx.input(|i|i.pointer.hover_pos()),ctx.layer_id_at(p));
        assert!(!l.contains(&h.steps.into()));
        let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}
        let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);
        for key in [h.function,h.steps,h.example]{assert!(l.contains(&key.into()),"missing tooltip {key}: {l:?}");}
        dump(&ctx,detailed,if en{"R18H_en_option_help"}else{"R18H_zh_shift_help"});
        let l=labels(&step(&mut a,vec![],Default::default()));assert!(!l.contains(&h.steps.into()));
    }
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
}

#[test]
fn r18i_actual_pdf_group_icon_hover_shift_option_release(){
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Drawing2D);
    let doc=serde_json::to_value(&a.doc).unwrap();
    for en in [false,true]{
        a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
        for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
        let h=crate::action_help::lookup("PDF图纸",en).unwrap();
        assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.title.into()));
        let p=crate::action_help::test_position(&ctx,"PDF图纸").unwrap();
        let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());
        let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());
        for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
        let normal=step(&mut a,vec![],Default::default());let l=labels(&normal);
        assert!(l.contains(&h.title.into()),"hover en={en}, {p:?}, labels={l:?}; current {:?}; pointer {:?}; layer {:?}",crate::action_help::test_position(&ctx,"PDF图纸"),ctx.input(|i|i.pointer.hover_pos()),ctx.layer_id_at(p));
        assert!(!l.contains(&h.steps.into()));
        let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}
        let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);
        for key in [h.function,h.steps,h.example]{assert!(l.contains(&key.into()),"missing tooltip {key}: {l:?}");}
        dump(&ctx,detailed,if en{"R18I_en_option_help"}else{"R18I_zh_shift_help"});
        let l=labels(&step(&mut a,vec![],Default::default()));assert!(!l.contains(&h.steps.into()));
    }
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
}

#[test]
fn r18j_actual_paper_size_icon_hover_shift_option_release(){
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Drawing2D);
    let doc=serde_json::to_value(&a.doc).unwrap();
    for en in [false,true]{
        a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
        for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
        let h=crate::action_help::lookup("图纸幅面",en).unwrap();
        assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.title.into()));
        let p=crate::action_help::test_position(&ctx,"图纸幅面").unwrap();
        let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());
        let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());
        for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
        let normal=step(&mut a,vec![],Default::default());let l=labels(&normal);
        assert!(l.contains(&h.title.into()),"hover en={en}, {p:?}, labels={l:?}; current {:?}; pointer {:?}; layer {:?}",crate::action_help::test_position(&ctx,"图纸幅面"),ctx.input(|i|i.pointer.hover_pos()),ctx.layer_id_at(p));
        assert!(!l.contains(&h.steps.into()));
        let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}
        let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);
        for key in [h.function,h.steps,h.example]{assert!(l.contains(&key.into()),"missing tooltip {key}: {l:?}");}
        dump(&ctx,detailed,if en{"R18J_en_option_help"}else{"R18J_zh_shift_help"});
        let l=labels(&step(&mut a,vec![],Default::default()));assert!(!l.contains(&h.steps.into()));
    }
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
}

#[test]
fn r18k_actual_linked_leader_icon_hover_shift_option_release(){
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Drawing2D);
    let doc=serde_json::to_value(&a.doc).unwrap();
    for en in [false,true]{
        a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
        for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
        let h=crate::action_help::lookup("关联引线",en).unwrap();
        assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.title.into()));
        let p=crate::action_help::test_position(&ctx,"关联引线").unwrap();
        let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());
        let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());
        for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
        let normal=step(&mut a,vec![],Default::default());let l=labels(&normal);
        assert!(l.contains(&h.title.into()),"hover en={en}, {p:?}, labels={l:?}; current {:?}; pointer {:?}; layer {:?}",crate::action_help::test_position(&ctx,"关联引线"),ctx.input(|i|i.pointer.hover_pos()),ctx.layer_id_at(p));
        assert!(!l.contains(&h.steps.into()));
        let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}
        let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);
        for key in [h.function,h.steps,h.example]{assert!(l.contains(&key.into()),"missing tooltip {key}: {l:?}");}
        dump(&ctx,detailed,if en{"R18K_en_option_help"}else{"R18K_zh_shift_help"});
        let l=labels(&step(&mut a,vec![],Default::default()));assert!(!l.contains(&h.steps.into()));
    }
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
}

#[test]
fn r18l_actual_techdraw_icon_hover_shift_option_release(){
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Drawing2D);
    let doc=serde_json::to_value(&a.doc).unwrap();
    for en in [false,true]{
        a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
        for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
        let h=crate::action_help::lookup("FreeCAD TechDraw真实投影",en).unwrap();
        assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.title.into()));
        let p=crate::action_help::test_position(&ctx,"FreeCAD TechDraw真实投影").unwrap();
        let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());
        let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());
        for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
        let normal=step(&mut a,vec![],Default::default());let l=labels(&normal);
        assert!(l.contains(&h.title.into()),"hover en={en}, {p:?}, labels={l:?}; current {:?}; pointer {:?}; layer {:?}",crate::action_help::test_position(&ctx,"FreeCAD TechDraw真实投影"),ctx.input(|i|i.pointer.hover_pos()),ctx.layer_id_at(p));
        assert!(!l.contains(&h.steps.into()));
        let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}
        let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);
        for key in [h.function,h.steps,h.example]{assert!(l.contains(&key.into()),"missing tooltip {key}: {l:?}");}
        dump(&ctx,detailed,if en{"R18L_en_option_help"}else{"R18L_zh_shift_help"});
        let l=labels(&step(&mut a,vec![],Default::default()));assert!(!l.contains(&h.steps.into()));
    }
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
}

#[test]
fn r19a_actual_global_solver_icon_hover_shift_option_release(){
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Sketch);
    let doc=serde_json::to_value(&a.doc).unwrap();
    for en in [false,true]{
        a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
        for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
        let h=crate::action_help::lookup("FreeCAD全局约束",en).unwrap();
        assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.title.into()));
        let p=crate::action_help::test_position(&ctx,"FreeCAD全局约束").unwrap();
        let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());
        let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());
        for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
        let normal=step(&mut a,vec![],Default::default());let l=labels(&normal);
        assert!(l.contains(&h.title.into()),"hover en={en}, {p:?}, labels={l:?}; current {:?}; pointer {:?}; layer {:?}",crate::action_help::test_position(&ctx,"FreeCAD全局约束"),ctx.input(|i|i.pointer.hover_pos()),ctx.layer_id_at(p));
        assert!(!l.contains(&h.steps.into()));
        let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}
        let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);
        for key in [h.function,h.steps,h.example]{assert!(l.contains(&key.into()),"missing tooltip {key}: {l:?}");}
        dump(&ctx,detailed,if en{"R19A_en_option_help"}else{"R19A_zh_shift_help"});
        let l=labels(&step(&mut a,vec![],Default::default()));assert!(!l.contains(&h.steps.into()));
    }
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
}

#[test]
fn r19d_actual_part_assembly_fem_icon_hover_shift_option_release(){
 for (module,key) in [(ModuleId::Features,"FreeCAD真实实体成形"),(ModuleId::Assembly,"FreeCAD固定框架配合"),(ModuleId::Simulation,"FreeCAD FEM真实有限元")]{
    let mut a=EngCraftDesktopApp::blank();a.switch_module(module);if module==ModuleId::Assembly{a.assembly_state.instances.mode=true;a.sidebar.pages[5]=12;a.left_pane_visible=true;a.left_tab=LeftTab::PropertyMgr;}
    let doc=serde_json::to_value(&a.doc).unwrap();
    for en in [false,true]{
        a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
        let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
        for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
        let h=crate::action_help::lookup(key,en).unwrap();let p=crate::action_help::test_position(&ctx,key).unwrap_or_else(||panic!("missing actual icon {key}"));
        let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
        let plain=labels(&step(&mut a,vec![],Default::default()));assert!(plain.contains(&h.title.to_owned()),"{key} actual hover missing");assert!(!plain.contains(&h.steps.to_owned()));
        let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);for field in [h.function,h.steps,h.example]{assert!(l.contains(&field.to_owned()),"{key} actual detailed help missing {field}");}
        let name=format!("R19D_{}_{}_help",match module{ModuleId::Features=>"part",ModuleId::Assembly=>"assembly",_=>"fem"},if en{"en_option"}else{"zh_shift"});dump(&ctx,detailed,&name);assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.steps.to_owned()));
    }
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
 }
}

#[test]
fn r21c_actual_mesh_review_bilingual_icon_hover_shift_option_release(){
 let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Simulation);let doc=serde_json::to_value(&a.doc).unwrap();
 for en in [false,true]{
  a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
  stable_dialog_click(&mut a,&ctx,"FEM冻结历史");stable_dialog_click(&mut a,&ctx,if en{"Two-mesh sensitivity review"}else{"双网格敏感性复核"});
  let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
  let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};
  for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
  let key="预览网格复核";let h=crate::action_help::lookup(key,en).unwrap();let p=crate::action_help::test_position(&ctx,key).unwrap();
  let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
  assert!(labels(&step(&mut a,vec![],Default::default())).contains(&h.title.to_owned()));
  let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);for field in [h.function,h.steps,h.example]{assert!(l.contains(&field.to_owned()),"{field}");}dump(&ctx,detailed,if en{"R21C_en_option_help"}else{"R21C_zh_shift_help"});assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.steps.to_owned()));
 }
 assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
}

#[test]
fn r22c_actual_clearance_icon_bilingual_shift_option_release(){
 let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Assembly);a.assembly_state.instances.mode=true;a.sidebar.pages[5]=14;let doc=serde_json::to_value(&a.doc).unwrap();
 for en in [false,true]{a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"新建全场净空检查");assert!(a.clearance_pending());
 let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
 let key="计算净空候选";let h=crate::action_help::lookup(key,en).unwrap();let p=crate::action_help::test_position(&ctx,key).unwrap();let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());for _ in 0..20{let _=step(&mut a,vec![],Default::default());}assert!(labels(&step(&mut a,vec![],Default::default())).contains(&h.title.to_owned()));let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);for f in [h.function,h.steps,h.example]{assert!(l.contains(&f.to_owned()),"{f}");}dump(&ctx,detailed,if en{"R22C_en_option_help"}else{"R22C_zh_shift_help"});assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.steps.to_owned()));full_click(&mut a,&ctx,"取消净空检查");assert!(!a.clearance_pending());}
 assert_eq!(doc,serde_json::to_value(&a.doc).unwrap());
}
#[test]
fn r24b_actual_ws15_and_bbs_icon_hover_shift_option_release(){
 let mut a=EngCraftDesktopApp::initial();a.switch_module(ModuleId::Qto);let id=a.doc.entities[0].id;let doc=serde_json::to_value(&a.doc).unwrap();
 for (page,key,read) in [(9,"预览WS15加工","读取WS15构件"),(8,"导入BBS表","读取钢筋模板构件")]{for en in [false,true]{
  a.sidebar.pages[7]=page;a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};a.selected_id=Some(id);let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,read);
  let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
  let h=crate::action_help::lookup(key,en).unwrap();let p=crate::action_help::test_position(&ctx,key).unwrap();let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());for _ in 0..20{let _=step(&mut a,vec![],Default::default());}
  assert!(labels(&step(&mut a,vec![],Default::default())).contains(&h.title.to_owned()));let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);for f in [h.function,h.steps,h.example]{assert!(l.contains(&f.to_owned()),"{f}");}dump(&ctx,detailed,&format!("R24B_{}_{}_help",if page==9{"ws15"}else{"bbs"},if en{"en_option"}else{"zh_shift"}));assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.steps.to_owned()));
 }}assert_eq!(doc,serde_json::to_value(&a.doc).unwrap());
}
#[test]
fn r25b_actual_ws15_pricing_icon_hover_shift_option_release(){
 let mut a=EngCraftDesktopApp::initial();a.switch_module(ModuleId::Costing);a.sidebar.pages[8]=7;let doc=serde_json::to_value(&a.doc).unwrap();
 for key in ["预览WS15报价","预览WS15回价"]{for en in [false,true]{
 a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
 let h=crate::action_help::lookup(key,en).unwrap();let p=crate::action_help::test_position(&ctx,key).unwrap();let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());for _ in 0..20{let _=step(&mut a,vec![],Default::default());}assert!(labels(&step(&mut a,vec![],Default::default())).contains(&h.title.to_owned()));let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);for f in [h.function,h.steps,h.example]{assert!(l.contains(&f.to_owned()),"{f}");}dump(&ctx,detailed,&format!("R25B_{}_{}_help",if key=="预览WS15报价"{"direct"}else{"rfq"},if en{"en_option"}else{"zh_shift"}));assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.steps.to_owned()));
 }}assert_eq!(doc,serde_json::to_value(&a.doc).unwrap());
}
#[test]
fn r26a_actual_ws15_review_icon_shift_option_release(){
 let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Audit);a.sidebar.pages[9]=7;let doc=serde_json::to_value(&a.doc).unwrap();
 for key in ["预览WS15审阅范围","核验WS15离线审阅包"]{a.sidebar.pages[9]=if key=="预览WS15审阅范围"{7}else{8};a.steel_delivery_state.verify_dir="local-test-folder".into();a.steel_delivery_state.verify_sha="0".repeat(64);for en in [false,true]{
 a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};for _ in 0..8{let _=step(&mut a,vec![],Default::default());}
 let h=crate::action_help::lookup(key,en).unwrap();let p=crate::action_help::test_position(&ctx,key).unwrap();let _=step(&mut a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());let _=step(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());for _ in 0..20{let _=step(&mut a,vec![],Default::default());}assert!(labels(&step(&mut a,vec![],Default::default())).contains(&h.title.to_owned()));let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(&mut a,vec![],mods);}let detailed=step(&mut a,vec![],mods);let l=labels(&detailed);for f in [h.function,h.steps,h.example]{assert!(l.contains(&f.to_owned()),"{f}");}dump(&ctx,detailed,&format!("R26{}_{}_help",if key=="预览WS15审阅范围"{"A"}else{"B"},if en{"en_option"}else{"zh_shift"}));assert!(!labels(&step(&mut a,vec![],Default::default())).contains(&h.steps.to_owned()));
 }}assert_eq!(doc,serde_json::to_value(&a.doc).unwrap());
}
pub(crate) fn r27_actual_help(a:&mut EngCraftDesktopApp,key:&str,prefix:&str){
 let doc=serde_json::to_value(&a.doc).unwrap();
 for en in [false,true]{
 a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);let labels=|o:&egui::FullOutput|o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();let mut time=ctx.input(|i|i.time);let mut step=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.05;full_frame_input(a,&ctx,events,modifiers,Some(time))};for _ in 0..8{let _=step(a,vec![],Default::default());}
 let h=crate::action_help::lookup(key,en).unwrap();let p=crate::action_help::test_position(&ctx,key).unwrap();let _=step(a,vec![egui::Event::PointerMoved(p-egui::vec2(4.,0.))],Default::default());let _=step(a,vec![egui::Event::PointerMoved(p)],Default::default());for _ in 0..20{let _=step(a,vec![],Default::default());}assert!(labels(&step(a,vec![],Default::default())).contains(&h.title.to_owned()));let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..8{let _=step(a,vec![],mods);}let detailed=step(a,vec![],mods);let l=labels(&detailed);for f in [h.function,h.steps,h.example]{assert!(l.contains(&f.to_owned()),"{f}");}dump(&ctx,detailed,&format!("{}_{}_help",prefix,if en{"en_option"}else{"zh_shift"}));assert!(!labels(&step(a,vec![],Default::default())).contains(&h.steps.to_owned()));
 }assert_eq!(doc,serde_json::to_value(&a.doc).unwrap());
}
