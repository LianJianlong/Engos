use super::*;
impl EngCraftDesktopApp {
    pub(super) fn save_as_menu(&mut self, ui: &mut Ui) {
        ui.menu_button(crate::localize::tr(ui.ctx(),"另存为 / 切换工程文件"), |ui| {
            ui.label(self.export_dir.display().to_string());
            let mut name = ui
                .data_mut(|d| d.get_temp::<String>(ui.id()))
                .unwrap_or_default();
            ui.text_edit_singleline(&mut name);
            ui.data_mut(|d| d.insert_temp(ui.id(), name.clone()));
            let base = name.trim().trim_end_matches(".ecp");
            let valid = !base.is_empty()
                && base
                    .chars()
                    .all(|c| c.is_alphanumeric() || "_- ".contains(c));
            let file = format!("{base}.ecp");
            if ui
                .add_enabled(valid, egui::Button::new(crate::localize::tr(ui.ctx(),"另存为新文件")))
                .clicked()
            {
                let result = (|| -> Result<(), String> {
                    use std::io::Write;
                    let bytes =
                        pack_ecp_bundle(&self.export_snapshot()).map_err(|e| e.to_string())?;
                    std::fs::create_dir_all(&self.export_dir).map_err(|e| e.to_string())?;
                    std::fs::File::create_new(self.export_dir.join(&file))
                        .and_then(|mut f| f.write_all(&bytes))
                        .map_err(|e| e.to_string())
                })();
                match result {
                    Ok(()) => {
                        self.project_file = file.clone();
                        if self.sketch_has_draft() {
                            self.notify("已另存已提交工程；未提交草图未纳入，请先应用草图再保存", true);
                        } else if self.ve_has_pending(){self.notify("已另存已提交工程；未冻结比选估算未纳入",true);} else if self.vo_has_pending(){self.notify("已另存已提交工程；未确认VO基准未纳入",true);} else if self.audit_rule_pending(){self.notify("已另存已提交工程；未确认审计规则草稿未纳入",true);} else if self.price_basis_pending(){self.notify("已另存已提交工程；未确认计价依据草稿未纳入",true);} else if self.fee_pending(){self.notify("已另存已提交工程；未确认费用规则草稿未纳入",true);} else if self.unconfirmed_feature(){self.notify("已另存已提交工程；未确认特征/重建预览未纳入",true);} else { self.notify("已另存为新工程文件", false); }
                    }
                    Err(e) => self.notify(e, true),
                }
                ui.close_menu();
            }
            if ui
                .add_enabled(
                    valid && self.export_dir.join(&file).is_file(),
                    egui::Button::new(crate::localize::tr(ui.ctx(),"打开此文件")),
                )
                .clicked()
            {
                self.open_project(file);
                ui.close_menu();
            }
        });
    }
    pub(super) fn module_tabs(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            for (i, (m, label)) in ModuleId::ALL
                .into_iter()
                .zip([
                    "草图",
                    "模型",
                    "工程图",
                    "属性",
                    "仿真",
                    "装配",
                    "4D",
                    "算量",
                    "算价",
                    "审计",
                    "变更",
                    "协同",
                ])
                .enumerate()
            {
                if ui
                    .selectable_label(m == self.active_module, format!("{:02} {}{}", i + 1,crate::localize::tr(ui.ctx(),label),if self.doc.workflow.needs_review[i]{" *"}else{""}))
                    .on_hover_text(if self.doc.workflow.needs_review[i]{crate::localize::tr(ui.ctx(),"几何已变化，需重新复核此步骤")}else{crate::localize::tr(ui.ctx(),workflow::STEPS[i].1)})
                    .clicked()
                {
                    self.navigate(m);
                }
            }
        });
    }
    pub(super) fn navigate(&mut self, m: ModuleId) {
        if self.active_module == m {
            return;
        }
        if self.unconfirmed_feature() || self.pending_sketch_edit() || self.sketch_has_draft() {
            self.notify("请先应用或取消当前草图/特征预览", true);
            return;
        }
        self.switch_module(m);
    }
    pub(super) fn left(&mut self, tab: LeftTab) {
        self.left_pane_visible = true;
        self.left_tab = tab;
    }
    pub(super) fn show_report(&mut self, title: &str, text: String) {
        self.manager.report = Some((title.into(), text));
    }
    pub(super) fn menu_bar(&mut self, ui: &mut Ui) {
        use eng_bundle::StepStatus::*;
        let en = self.ui_lang == UiLang::EnUs;
        macro_rules! action {
            ($ui:expr,$label:expr,$body:expr) => {
                if $ui.button(crate::localize::tr($ui.ctx(),$label)).clicked() {
                    $ui.close_menu();
                    $body;
                }
            };
        }
        ui.menu_button(if en { "File" } else { "文件" }, |ui| {
            ui.menu_button(crate::localize::tr(ui.ctx(),"新建"), |ui| {
                action!(ui, "欢迎对话框", self.welcome_open = true);
                ui.menu_button(crate::localize::tr(ui.ctx(),"新建空白工程"), |ui| {
                    ui.label(crate::localize::tr(ui.ctx(),"当前工程将被替换，请先保存。"));
                    action!(ui, "确认新建", self.start_project());
                });
            });
            ui.menu_button(crate::localize::tr(ui.ctx(),"打开工程包 / 最近文件"), |ui| {
                let mut files = std::fs::read_dir(&self.export_dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|e| e.path().extension().is_some_and(|x| x == "ecp"))
                    .collect::<Vec<_>>();
                files.sort_by_key(|e| {
                    std::cmp::Reverse(e.metadata().and_then(|m| m.modified()).ok())
                });
                ui.small(self.export_dir.display().to_string());
                if files.is_empty() {
                    ui.label(crate::localize::tr(ui.ctx(),"目录中暂无工程包"));
                }
                ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                    for entry in files {
                        let name = entry.file_name().to_string_lossy().to_string();
                        ui.menu_button(&name, |ui| {
                            ui.label(crate::localize::tr(ui.ctx(),"将替换当前工程"));
                            action!(ui, "确认打开", self.open_project(name.clone()));
                        });
                    }
                });
            });
            action!(ui, "保存工程包    Ctrl+S", self.export_format("ecp"));
            self.save_as_menu(ui);
            ui.menu_button(crate::localize::tr(ui.ctx(),"自动备份与恢复"), |ui| self.recovery_menu(ui));
            ui.separator();
            ui.menu_button(crate::localize::tr(ui.ctx(),"导入"), |ui| {
                action!(ui, "导入 2D DXF", self.task_tab = TaskTab::Dxf);
                ui.menu_button(crate::localize::tr(ui.ctx(),"高级 CAD 交换"), |ui| self.exchange_menu(ui));
                ui.menu_button(crate::localize::tr(ui.ctx(),"OBJ 交换"), |ui| self.obj_menu(ui));
                action!(ui, "从设计库插入构件", self.task_tab = TaskTab::Library);
            });
            ui.menu_button(crate::localize::tr(ui.ctx(),"导出"), |ui| {
                action!(ui, "工程图出图检查", self.inspect_sheet());
                action!(ui, "工程图 A3 SVG", self.export_sheet(true));
                action!(ui, "工程图 DXF", self.export_sheet(false));
                ui.menu_button(crate::localize::tr(ui.ctx(),"高级 CAD 交换"), |ui| self.exchange_menu(ui));
                for (label, fmt) in [
                    ("STEP 产品信息（无实体）", "step"),
                    ("IFC 属性（无实体）", "ifc"),
                    ("SolidCraft 脚本", "solidcraft"),
                    ("MuJoCo 动力学场景", "mjcf"),
                    ("QTO 算量报表 CSV", "qto-csv"),
                    ("BOQ 造价明细 CSV", "boq-csv"),
                    ("4D 甘特计划 CSV", "4d-csv"),
                ] {
                    action!(ui, label, self.export_format(fmt));
                }
                action!(ui, "重新核算并导出 VO JSON", self.export_vo());
                action!(ui, "全套工程交付包", self.deliver());
            });
            ui.menu_button(crate::localize::tr(ui.ctx(),"项目设置"), |ui| {
                self.project_settings(ui);
                ui.checkbox(&mut self.snap_grid, crate::localize::tr(ui.ctx(),"栅格捕捉"));
                ui.checkbox(&mut self.osnap_enabled, crate::localize::tr(ui.ctx(),"对象捕捉"));
                ui.checkbox(&mut self.vp.smooth, crate::localize::tr(ui.ctx(),"平滑视角"));
            });
            action!(ui, "语言 · 中文 / English", self.toggle_ui_language(ui.ctx()));
            ui.menu_button(crate::localize::tr(ui.ctx(),"退出"), |ui| {
                ui.label(crate::localize::tr(ui.ctx(),"未保存的更改将丢失"));
                action!(
                    ui,
                    "确认退出",
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close)
                );
            });
        });
        ui.menu_button(if en { "Edit" } else { "编辑" }, |ui| {
            for (redo, name) in [(false, "撤销"), (true, "重做")] {
                action!(ui, name, self.context_history(redo));
            }
            self.proposal_controls(ui);
            self.cad_edit_menu(ui);
            action!(ui, "重建模型    Ctrl+Q", self.rebuild_checked());
            action!(ui, "编辑属性与方程式", self.open_properties());
            action!(ui, "定位未赋码构件", self.props_select_next_draft());
            action!(ui, "清除未确认预览", {
                self.cancel_preview();
                self.discard_feature();
                self.drawing.cancel_tool();
            });
        });
        ui.menu_button(if en { "View" } else { "视图" }, |ui| {
            ui.menu_button(crate::localize::tr(ui.ctx(),"视图方向"), |ui| {
                for (name, dir) in [
                    ("等轴测", [1, -1, 1]),
                    ("前视", [0, -1, 0]),
                    ("后视", [0, 1, 0]),
                    ("左视", [-1, 0, 0]),
                    ("右视", [1, 0, 0]),
                    ("上视", [0, 0, 1]),
                    ("下视", [0, 0, -1]),
                ] {
                    action!(ui, name, self.orient_view(dir));
                }
                action!(ui, "四视图", {
                    self.ensure_3d();
                    self.vp.mode = ViewportMode::QuadView3D;
                });
            });
            ui.menu_button(crate::localize::tr(ui.ctx(),"显示设置"), |ui| {
                ui.checkbox(&mut self.vp.show_grid, crate::localize::tr(ui.ctx(),"绘图网格"));
                ui.checkbox(&mut self.vp.show_ref_planes, crate::localize::tr(ui.ctx(),"基准面"));
                ui.checkbox(&mut self.vp.show_origin, crate::localize::tr(ui.ctx(),"原点"));
                ui.checkbox(&mut self.vp.show_fea_mesh, crate::localize::tr(ui.ctx(),"示意网格"));
                ui.checkbox(&mut self.vp.exploded_view, crate::localize::tr(ui.ctx(),"爆炸视图"));
                ui.checkbox(&mut self.left_pane_visible, crate::localize::tr(ui.ctx(),"左侧管理器"));
                ui.checkbox(&mut self.display_pane_open, crate::localize::tr(ui.ctx(),"显示窗格"));
                action!(ui, "显示全部构件", self.hidden_ids.clear());
            });
            action!(ui, "二维工程图", self.navigate(ModuleId::Drawing2D));
            ui.menu_button(crate::localize::tr(ui.ctx(),"三维剖面视图"), |ui| {
                ui.checkbox(&mut self.vp.section_view_enabled, crate::localize::tr(ui.ctx(),"启用剖切"));
                self.vp.section_settings(ui);
            });
            action!(ui, "局部放大", {
                self.ensure_3d();
                self.vp.zoom = (self.vp.zoom * 1.5).min(5.);
            });
            action!(ui, "适配全部", {
                self.ensure_3d();
                self.vp.fit_next = true;
            });
            action!(ui, "适配选中构件", self.focus_selection());
            ui.checkbox(&mut self.vp.smooth, crate::localize::tr(ui.ctx(),"平滑视角"));
        });
        ui.menu_button(if en { "Insert" } else { "插入" }, |ui| {
            self.cad_insert_menu(ui);
            action!(ui, "新建二维工程图视图", self.navigate(ModuleId::Drawing2D));
            action!(ui, "插入 DXF 图形", self.task_tab = TaskTab::Dxf);
            action!(ui, "AI 自然语言构件", self.task_tab = TaskTab::Ai);
            action!(ui, "设计库与材料", self.task_tab = TaskTab::Library);
        });
        ui.menu_button(if en { "Tools" } else { "工具" }, |ui| {
            action!(ui,"12 模块验收",self.run_review());
            ui.menu_button(crate::localize::tr(ui.ctx(),"草图辅助"), |ui| self.sketch_helpers(ui));
            ui.menu_button(crate::localize::tr(ui.ctx(),"工程校核"), |ui| {
                action!(ui, "尺寸与几何检查", self.geometry_check());
                action!(ui, "最小净距", self.measure_clearance());
                action!(ui, "干涉与时序碰撞", self.clash_report());
                action!(ui, "DfMA 包络校核", self.dfma_report());
                action!(ui, "规则批量配属性", {
                    self.preview_rules();
                });
                action!(ui, "定位待赋码构件", self.props_select_next_draft());
            });
            action!(ui, "四维工期与甘特", self.navigate(ModuleId::Motion4D));
            action!(
                ui,
                "运行当前仿真估算",
                self.sim_run_with_state(self.sim_state.domain)
            );
            action!(ui, "导出求解器文件", self.export_solver());
            action!(ui, "重新算量", {
                self.refresh_document();
                self.drawer_open = true;
                self.drawer_mode = DrawerMode::Qto;
            });
            action!(ui, "切换造价标准", self.left(LeftTab::CbsCost));
            action!(ui, "生成审计报告", self.export_audit());
            action!(ui, "执行 VO 核算", {
                self.vo_compute_now();
                self.drawer_mode = DrawerMode::Vo;
                self.drawer_open = true;
            });
        });
        ui.menu_button(if en { "Modules" } else { "模块" }, |ui| {
            for m in ModuleId::ALL {
                action!(ui, crate::localize::module_label(m,self.ui_lang), self.navigate(m));
            }
            ui.separator();
            action!(ui, "完成并继续", self.mark_and_advance(Done));
            action!(ui, "跳过本步骤", self.mark_and_advance(Skipped));
            action!(ui, "重开本步骤", {
                let i = self.doc.workflow.current;
                self.doc.workflow.steps[i] = Pending;
                self.doc.updated_at = Utc::now();
            });
            action!(ui, "下一待处理步骤", self.next_pending());
        });
        ui.menu_button(if en { "Industry" } else { "行业" }, |ui| {
            for i in IndustrySector::ALL {
                action!(ui, crate::localize::industry_label(i,self.ui_lang), self.switch_industry(i));
            }
        });
        ui.menu_button(if en { "Sync" } else { "协同" }, |ui| self.sync_menu(ui));
        ui.menu_button(if en { "Window" } else { "窗口" }, |ui| {
            action!(ui, "新建工程窗口", self.new_window());
            action!(ui, "显示构件树", self.left(LeftTab::FeaturePbs));
            action!(ui, "显示属性管理器", self.left(LeftTab::PropertyMgr));
            action!(ui, "显示任务窗格", self.task_tab = TaskTab::Tree);
            action!(ui, "显示 AI 助手", self.task_tab = TaskTab::Ai);
            let mut show = !self.manager.hide_status;
            if ui.checkbox(&mut show, crate::localize::tr(ui.ctx(),"显示状态栏")).changed() {
                self.manager.hide_status = !show;
            }
            action!(ui, "重置面板布局", {
                self.left(LeftTab::FeaturePbs);
                self.task_tab = TaskTab::None;
                self.drawer_open = false;
                self.manager.hide_status = false;
                self.display_pane_open = false;
                ui.ctx().memory_mut(|m| m.reset_areas());
            });
            ui.menu_button(crate::localize::tr(ui.ctx(),"关闭当前窗口"), |ui| {
                action!(
                    ui,
                    "确认关闭（不保存）",
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close)
                );
            });
        });
        ui.menu_button(if en{"Help"}else{"帮助"},|ui|{
            action!(ui,"欢迎页",self.welcome_open=true);
            action!(ui,"软件使用指南",self.open_user_guide());
            action!(ui,"快捷键总览",self.show_report("快捷键","Ctrl+S 保存  Ctrl+Q 重算  Ctrl+PageUp / PageDown 切换模块\nL 直线  R 矩形  C 圆  A 圆弧  D 尺寸  Esc 取消\nF 聚焦  F6 等轴测  F3 对象捕捉  Shift+F9 栅格捕捉".into()));
            action!(ui,"AI 指令示例",self.task_tab=TaskTab::Ai);
            action!(ui,"第三方许可",self.show_report("许可",include_str!("../../../ATTRIBUTION.md").into()));
            action!(ui,"关于 Engos / 当前工程",self.show_report("关于 Engos",format!("Engos {}\n{} · {}\nRev {} · {} 件\n{}",env!("CARGO_PKG_VERSION"),self.doc.project_name,self.doc.project_code,self.doc.revision,self.doc.entities.len(),self.export_dir.display())));
        });
    }

    fn new_window(&mut self) {
        match std::env::current_exe().and_then(|p| std::process::Command::new(p).spawn()) {
            Ok(_) => self.notify("已打开独立窗口", false),
            Err(e) => self.notify(e.to_string(), true),
        }
    }
    pub(super) fn open_properties(&mut self) {
        self.navigate(ModuleId::Props);
        if self.active_module == ModuleId::Props {
            self.left(LeftTab::PropertyMgr);
            self.props_sync_selected_profile();
        }
    }
    fn next_pending(&mut self) {
        let now = self.doc.workflow.current;
        if let Some(i) = (1..12)
            .map(|d| (d + now) % 12)
            .find(|&i| self.doc.workflow.steps[i] == eng_bundle::StepStatus::Pending)
        {
            self.navigate(ModuleId::ALL[i]);
        } else {
            self.notify("没有其他待处理步骤", false);
        }
    }
    fn ensure_3d(&mut self) {
        if self.active_module == ModuleId::Drawing2D || cad::sketch_editing(self) {
            self.navigate(ModuleId::Features);
        }
        self.vp.mode = ViewportMode::Single3D;
    }
    pub(super) fn orient_view(&mut self, d: [i8; 3]) {
        self.ensure_3d();
        self.vp.orient(d);
    }
    pub(super) fn focus_selection(&mut self) {
        if let Some(id) = self.selected_id {
            self.hidden_ids.remove(&id);
            self.ensure_3d();
            self.vp.focus_requested = true;
        } else {
            self.notify("请先选择构件", true);
        }
    }
    pub(super) fn deliver(&mut self) {
        let result = (|| -> Result<PathBuf, String> {
            let snapshot = self.export_snapshot();
            let bytes = pack_ecp_bundle(&snapshot).map_err(|e| e.to_string())?;
            let dir = self.export_dir.join(format!(
                "delivery-r{}-{}",
                snapshot.revision,
                Uuid::new_v4().simple()
            ));
            let tmp = dir.with_extension("pending");
            std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
            for (name, data) in [
                ("project.ecp", bytes),
                (
                    "qto.csv",
                    qto_cost::QtoCostState::export_qto_csv(&self.qto).into_bytes(),
                ),
                ("boq.csv", self.project_csv().into_bytes()),
                (
                    "schedule.csv",
                    motion4d::Motion4DState::export_schedule_csv(&snapshot.entities).into_bytes(),
                ),
            ] {
                recovery::write_complete(&tmp.join(name), &data).map_err(|e| e.to_string())?;
            }
            std::fs::rename(tmp, &dir).map_err(|e| e.to_string())?;
            Ok(dir)
        })();
        match result {
            Ok(p) => self.notify(format!("交付包已导出 {}", p.display()), false),
            Err(e) => self.notify(format!("交付包导出失败 {e}"), true),
        }
    }
    pub(super) fn export_solver(&mut self) {
        self.invalidate_case();
        if let Some(sim) = self.sim_result.clone() {
            self.save_export_file(&sim.deck_filename, sim.solver_deck_preview.as_bytes());
        } else {
            self.notify("请先运行有效当前算例，生成未执行的外部复核模板", true);
        }
    }
}
impl EngCraftDesktopApp {
    pub(super) fn measure_clearance(&mut self) {
        if self.instance_mode(){self.instance_clearance_report();return;}
        let Some(a) = self
            .doc
            .entities
            .iter()
            .find(|e| Some(e.id) == self.selected_id)
        else {
            self.notify("请先选择一个构件作为净距测量基准", true);
            return;
        };
        let mut distances = Vec::new();
        for b in self.doc.entities.iter().filter(|e|e.id!=a.id){
            let p=eng_constraints::spatial_pair(a,b);
            distances.push((p.clearance_mm,format!("{} · {} {} mm · {}",b.name,if p.basis==eng_constraints::SpatialBasis::BoundsOnly{"下界"}else{"净距"},p.clearance_mm.round_dp(6),p.basis.label())));
        }
        if distances.is_empty() {
            self.notify("还需要一个构件进行净距对比", true);
            return;
        }
        distances.sort_by_key(|x|x.0);
        self.show_report(
            "模型净距 / 候选下界",
            format!(
                "基准 {} · 最小报告值 {:.3} mm\n按净距或下界排序；包围盒0不代表真实接触，实际层体为数值结果。\n{}",
                a.name,
                distances[0].0,
                distances
                    .iter()
                    .map(|(_, s)| s.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        );
    }
    pub(super) fn clash_report(&mut self) {
        if self.instance_mode(){self.instance_interference_report();return;}
        if self.external_mode(){if let Err(e)=self.external_static(){self.notify(e,true);}return;}
        if self.activity_mode(){self.activity_clash_report();return;}
        self.refresh_document();
        let lines = self
            .constraints
            .clashes
            .iter()
            .map(|c| {
                format!(
                    "{} ↔ {} · {} · {} · {} m³",
                    c.entity_a_name, c.entity_b_name, c.severity,c.basis.label(), c.overlap_volume_m3
                )
            })
            .collect::<Vec<_>>();
        self.show_report(
            "施工时段与碰撞",
            format!(
                "Rev {} · 体积干涉/未证实候选 {} 对\n{}",
                self.doc.revision,
                lines.len(),
                lines.join("\n")
            ),
        );
    }
    pub(super) fn dfma_report(&mut self) {
        if self.instance_mode(){self.notify("独立实例运输/吊装包络尚未实现；不以源构件DfMA代替",true);return;}
        self.refresh_document();
        let rows = self
            .constraints
            .dfma_reports
            .iter()
            .map(|d| {
                format!(
                    "{} · {} × {} × {} mm · {}\n{}",
                    d.assembly_group,
                    d.envelope_length_mm,
                    d.envelope_width_mm,
                    d.envelope_height_mm,
                    if d.fits_40ft_hc_container {
                        "通过"
                    } else {
                        "复核"
                    },
                    d.notes
                )
            })
            .collect::<Vec<_>>();
        self.show_report(
            "DfMA · 40ft 高柜包络",
            if rows.is_empty() {
                "未找到 MEP 装配组".into()
            } else {
                rows.join("\n")
            },
        );
    }
    pub(super) fn geometry_check(&mut self) {
        let mut errors = vec![];
        let mut seen = std::collections::HashSet::new();
        for e in &self.doc.entities {
            if let Err(reason)=cad::check_body(e){errors.push(format!("{} · {reason}",e.name));}
            if !seen.insert(e.id) {
                errors.push(format!("{} · UUID 重复", e.name));
            }
            if [e.dims.length, e.dims.width, e.dims.height]
                .iter()
                .any(|d| d.as_nm() <= 0)
                || eng_core::ExactBBox3D::from_origin_and_dims(e.origin, e.dims).is_err()
            {
                errors.push(format!("{} · 尺寸或范围无效", e.name));
            }
            if e.time.start_day < 1 || e.time.end_day < e.time.start_day {
                errors.push(format!("{} · 排期无效", e.name));
            }
            if !e.openings.is_empty(){if let Err(err)=eng_qto::opening::opening_measure(e){errors.push(format!("{} · 原生洞口：{err}",e.name));}}
        }
        self.show_report("工程完整性检查",format!("Rev {} · {} 件 · {} 项异常\n检查尺寸、包围盒、UUID、洞口与工期。未检查实体拓扑。\n{}",self.doc.revision,self.doc.entities.len(),errors.len(),errors.join("\n")));
    }
    pub(super) fn quantity_breakdown(&mut self) {
        let rows = self
            .qto
            .lines
            .iter()
            .filter(|l| l.line_id.ends_with("-FW") || l.line_id.ends_with("-RB"))
            .map(|l| {
                format!(
                    "{} · {} {}\n{}",
                    l.entity_name, l.billable_quantity, l.unit, l.formula_audit
                )
            })
            .collect::<Vec<_>>();
        self.show_report(
            "模板与钢筋待核",
            if rows.is_empty() {
                format!("模板/钢筋需独立可核工程量及明确单价，不默认套用135kg/m³或估算价格。\n{}",self.qto.geometry_issues.iter().filter(|i|i.contains("composite recipe")).cloned().collect::<Vec<_>>().join("\n"))
            } else {
                rows.join("\n")
            },
        );
    }
    pub(super) fn opening_check(&mut self) {
        let rows=self.doc.entities.iter().filter(|e|!e.openings.is_empty()).map(|e|{
            match eng_qto::measurement_trace(e){
                Ok(t)=>format!("{} · {}洞口 · 物理净量 {:?}m³ · 商业净量 {:?}m³ · 规则 {} v{} · {}",t.entity_name,t.openings.len(),t.physical_net_volume_m3,t.contractual_net_volume_m3,t.rule_id,t.rule_version,t.source),
                Err(err)=>format!("{} · 待核、排除正式工程量：{err}",e.name)
            }
        }).collect::<Vec<_>>();
        self.show_report("洞口计量与项目规则",format!("原生墙/板贯通矩形洞口；物理与商业净量分列。规则须项目依据确认，不声称通用NRM2阈值。
{} 件
{}",rows.len(),rows.join("\n")));
    }
    pub(super) fn rebuild_checked(&mut self) {
        let mut entities = self.doc.entities.clone();
        for e in &mut entities {
            let p = &e.param_bindings;
            for (i, key) in [
                &p.length_expr,
                &p.width_expr,
                &p.height_expr,
                &p.x_expr,
                &p.y_expr,
                &p.z_expr,
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(key) = key {
                    let n = self
                        .doc
                        .params
                        .eval_expr(key)
                        .ok()
                        .and_then(|v| FixedLength::from_decimal_mm(v).ok());
                    if n.is_none_or(|v| i < 3 && v.as_nm() <= 0) {
                        self.notify(format!("{} 的参数无效：{key}，重建已取消", e.name), true);
                        return;
                    }
                }
            }
            e.rebuild_from_params(&self.doc.params);
        }
        if entities != self.doc.entities {
            self.doc.entities = entities;
            self.recompute_all();
        } else {
            self.refresh_document();
        }
        self.notify(
            format!(
                "已重建 {} 件，清单 {} 行",
                self.doc.entities.len(),
                self.qto.lines.len()
            ),
            false,
        );
    }
}
