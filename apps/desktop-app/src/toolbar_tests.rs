use super::*;
use egui::{Context, Event, Pos2, RawInput, Rect, Shape};

fn frame(app: &mut EngCraftDesktopApp, ctx: &Context, events: Vec<Event>) -> Vec<(String, Pos2)> {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1024., 680.))),
        events,
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| app.top_bar(ctx));
    output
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
        .collect()
}

fn click(app: &mut EngCraftDesktopApp, ctx: &Context, label: &str) {
    frame(app, ctx, vec![]);
    let labels = frame(app, ctx, vec![]);
    let pos = labels
        .iter()
        .find(|(s, _)| s == label)
        .unwrap_or_else(|| panic!("missing {label}: {labels:?}"))
        .1;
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
        "播放4D",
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
