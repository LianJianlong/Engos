use super::*;
use egui::{Context, Event, Pos2, RawInput, Rect, Shape};

fn frame(app: &mut EngCraftDesktopApp, ctx: &Context, events: Vec<Event>) -> Vec<(String, Pos2)> {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1024., 680.))),
        events,
        ..Default::default()
    };
    BUTTONS.with(|buttons|buttons.borrow_mut().clear());
    let output = ctx.run(input, |ctx| app.top_bar(ctx));
    let mut labels:Vec<(String,Pos2)>=output
        .shapes
        .into_iter()
        .filter_map(|s| {
            if let Shape::Text(t) = s.shape {
                let center = t.pos + t.galley.size() * 0.5;
                if s.clip_rect.contains(center) && center.x < 1024. && center.y < 680. {
                    return Some((t.galley.text().to_owned(), center));
                }
            }
            None
        })
        .collect();
    labels.extend(BUTTONS.with(|buttons|buttons.take()).into_iter().map(|(name,pos,_)|(name,pos)));
    labels
}

fn click(app: &mut EngCraftDesktopApp, ctx: &Context, label: &str) {
    frame(app, ctx, vec![]);
    let labels = frame(app, ctx, vec![]);
    let pos=crate::action_help::test_position(ctx,label).or_else(||labels.iter().find(|(s,_)|s==label).map(|(_,p)|*p)).unwrap_or_else(||panic!("missing {label}: {labels:?}"));
    frame(app, ctx, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame(
            app,
            ctx,
            vec![Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }],
        );
    }
}

#[test]
fn dropdowns_change_visible_tools_at_minimum_window_width() {
    let ctx = Context::default();
    install_solidworks_theme(&ctx);
    let mut app = EngCraftDesktopApp::initial();
    for industry in IndustrySector::ALL {
        let old = app.active_industry.label();
        click(&mut app, &ctx, old);
        click(&mut app, &ctx, industry.label());
        assert_eq!(app.active_industry, industry);
        let labels = frame(&mut app, &ctx, vec![]);
        assert!(labels
            .iter()
            .any(|(s, _)| s == industry.special_tool_label().0));
    }
    let tools = [
        "草图绘制",
        "拉伸凸台",
        "标准三视图",
        "成对赋码",
        "新算例",
        "插入部件",
        "施工模拟",
        "测量",
        "国际NRM",
        "重新审计",
        "锁定基准",
        "协同账号",
    ];
    assert_eq!(tools.len(), ModuleId::ALL.len());
    for industry in IndustrySector::ALL {
        app.switch_industry(industry);
        for (module, tool) in ModuleId::ALL.into_iter().zip(tools) {
            if app.active_module == module {
                app.switch_module(module.cycle(1));
            }
            let old = app.active_module.label();
            click(&mut app, &ctx, old);
            click(&mut app, &ctx, module.label());
            assert_eq!(app.active_module, module);
            let labels = frame(&mut app, &ctx, vec![]);
            assert!(labels.iter().any(|(s, _)| s == tool), "{tool}: {labels:?}");
        }
    }
}

#[test]
fn drafts_and_module_state_are_independent() {
    let mut app = EngCraftDesktopApp::initial();
    let rev = app.doc.revision;
    app.switch_industry(IndustrySector::SitePlanning);
    assert_eq!(app.selected_tpl_idx, Some(7));
    app.sketch_w = "9876".into();
    app.switch_module(ModuleId::Costing);
    app.switch_industry(IndustrySector::Bridge);
    assert!(!app.drawer_open);
    assert_eq!(app.sketch_w, "14000");
    app.switch_industry(IndustrySector::SitePlanning);
    assert_eq!(app.sketch_w, "9876");
    assert_eq!(app.active_module, ModuleId::Costing);
    assert!(app.drawer_open);
    app.switch_module(ModuleId::Motion4D);
    app.playing_4d = true;
    app.active_day = Some(12);
    app.switch_module(ModuleId::Drawing2D);
    assert!(!app.playing_4d && !app.drawer_open && app.active_day.is_none());
    app.switch_module(ModuleId::Features);
    assert_eq!(app.vp.mode, ViewportMode::Single3D);
    assert_eq!(app.task_tab, TaskTab::None);
    assert_eq!(app.doc.revision, rev);
}

#[test]
fn cube_and_sketch_clicks_take_priority_over_scene_selection() {
    use super::viewport::{show_viewport, ViewportAction};
    let ctx = Context::default();
    let mut app = EngCraftDesktopApp::initial();
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(900., 620.));
    let frame = |app: &mut EngCraftDesktopApp, events: Vec<Event>| {
        let mut action = ViewportAction::None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(rect),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::none())
                    .show(ctx, |ui| {
                        action = show_viewport(
                            ui,
                            &mut app.vp,
                            "test",
                            &app.doc.sketches,
                            &app.doc.entities,
                            &app.hidden_ids,
                            &app.transparent_ids,
                            app.rollback_limit,
                            app.selected_id,
                            None,
                            None,
                            Some("草图"),
                            None,
                            true,
                        );
                    });
            },
        );
        action
    };
    let click = |app: &mut EngCraftDesktopApp, pos: Pos2| {
        frame(app, vec![Event::PointerMoved(pos)]);
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(app, vec![button(true)]);
        frame(app, vec![button(false)])
    };
    frame(&mut app, vec![]);
    let top = Pos2::new(825., 107. - 138. * 0.202 * (2.0_f32 / 3.).sqrt());
    assert_eq!(click(&mut app, top), ViewportAction::None);
    let start = app.vp.pitch;
    frame(&mut app, vec![]);
    assert!(app.vp.pitch > start && app.vp.pitch < std::f32::consts::FRAC_PI_2);
    for _ in 0..60 {
        frame(&mut app, vec![]);
    }
    assert!((app.vp.pitch - std::f32::consts::FRAC_PI_2).abs() < 0.001);
    for line in [false, true] {
        if line {
            app.begin_line(false);
        } else {
            app.begin_rectangle(false);
        }
        frame(&mut app, vec![]);
        assert_eq!(click(&mut app, Pos2::new(400., 260.)), ViewportAction::None);
        let action = click(&mut app, Pos2::new(480., 340.));
        assert!(
            matches!(
                (line, action),
                (true, ViewportAction::SketchLine(_)) | (false, ViewportAction::SketchBounds(_))
            ),
            "{action:?}"
        );
    }
}

#[test]
fn workflow_bar_clicks_advance_skip_and_return_at_1024px() {
    let ctx = Context::default();
    install_solidworks_theme(&ctx);
    let mut app = EngCraftDesktopApp::initial();
    app.switch_module(ModuleId::Sketch);
    click(&mut app, &ctx, "完成并继续  ›");
    assert_eq!(app.active_module, ModuleId::Features);
    click(&mut app, &ctx, "跳过");
    assert_eq!(app.active_module, ModuleId::Drawing2D);
    click(&mut app, &ctx, "上一步");
    assert_eq!(app.active_module, ModuleId::Features);
    click(&mut app, &ctx, "重开本步");
    assert_eq!(app.doc.workflow.steps[1], eng_bundle::StepStatus::Pending);
    app.switch_module(ModuleId::SyncOperation);
    assert_eq!(app.active_module, ModuleId::SyncOperation);
}

#[test]
fn menus_open_at_minimum_width() {
    for (name, child) in [
        ("文件", "新建"),
        ("编辑", "撤销"),
        ("视图", "视图方向"),
        ("插入", "插入 DXF 图形"),
        ("工具", "草图辅助"),
        ("模块", "完成并继续"),
        ("行业", IndustrySector::ALL[1].label()),
        ("协同", "进入协同工作区"),
        ("窗口", "显示构件树"),
        ("帮助", "软件使用指南"),
    ] {
        let ctx = Context::default();
        install_solidworks_theme(&ctx);
        let mut app = EngCraftDesktopApp::initial();
        click(&mut app, &ctx, name);
        let labels = frame(&mut app, &ctx, vec![]);
        assert!(labels.iter().any(|(s, _)| s == child), "{name} -> {child}");
    }
}

#[test]
fn numbered_tabs_and_qto_output() {
    let ctx = Context::default();
    install_solidworks_theme(&ctx);
    let mut app = EngCraftDesktopApp::initial();
    for (m, name) in ModuleId::ALL.into_iter().zip([
        "01 草图",
        "02 模型",
        "03 工程图",
        "04 属性",
        "05 仿真",
        "06 装配",
        "07 4D",
        "08 算量",
        "09 算价",
        "10 审计",
        "11 变更",
        "12 协同",
    ]) {
        click(&mut app, &ctx, name);
        assert_eq!(app.active_module, m);
    }
    app.export_dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    click(&mut app, &ctx, "08 算量");
    click(&mut app, &ctx, "导出QTO");
    let file = app.export_dir.join("qto_exact_report.csv");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        qto_cost::QtoCostState::export_qto_csv(&app.qto)
    );
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(&app.export_dir).unwrap();
}

thread_local! {
    static BUTTONS: std::cell::RefCell<Vec<(String,Pos2,bool)>> = const {std::cell::RefCell::new(Vec::new())};
}
pub(super) fn record_button(label: &str, pos: Pos2, clicked: bool) {
    BUTTONS.with(|buttons| buttons.borrow_mut().push((label.to_owned(), pos, clicked)));
}
fn ribbon_frame(
    app: &mut EngCraftDesktopApp,
    ctx: &Context,
    events: Vec<Event>,
) -> Vec<(String, Pos2, bool)> {
    BUTTONS.with(|buttons| buttons.borrow_mut().clear());
    let _ = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(3600., 900.))),
            events,
            ..Default::default()
        },
        |ctx| app.top_bar(ctx),
    );
    BUTTONS.with(|buttons| buttons.take())
}
#[test]
fn enabled_ribbon_buttons_receive_clicks() {
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let mut total = 0;
    for m in ModuleId::ALL {
        let init = || {
            let ctx = Context::default();
            install_solidworks_theme(&ctx);
            let mut app = EngCraftDesktopApp::initial();
            app.export_dir = dir.clone();
            app.switch_module(m);
            ribbon_frame(&mut app, &ctx, vec![]);
            (app, ctx)
        };
        let (mut app, ctx) = init();
        let buttons = ribbon_frame(&mut app, &ctx, vec![]);
        assert!(!buttons.is_empty(), "{m:?}");
        for (name, pos, _) in buttons {
            let (mut app, ctx) = init();
            ribbon_frame(&mut app, &ctx, vec![]);
            ribbon_frame(&mut app, &ctx, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let result = ribbon_frame(
                    &mut app,
                    &ctx,
                    vec![Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    }],
                );
                if !pressed {
                    assert!(
                        result.iter().any(|(s, p, c)| *c && s == &name && *p == pos),
                        "{m:?} {name}"
                    );
                }
            }
            total += 1;
        }
    }
    if dir.exists() {
        std::fs::remove_dir_all(dir).unwrap();
    }
    eprintln!("Verified {total} ribbon click targets");
}

#[test]
fn ui04a_ribbon_action_has_no_persistent_text(){
    let ctx=Context::default();install_solidworks_theme(&ctx);let mut a=EngCraftDesktopApp::initial();a.switch_module(ModuleId::Sketch);
    let output=ctx.run(RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,egui::vec2(1440.,1100.))),..Default::default()},|ctx|a.top_bar(ctx));
    assert!(!output.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(t) if t.galley.text()=="直线")),"real ribbon paints persistent Line action text");
}
