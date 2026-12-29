use super::*;
use rust_decimal::Decimal;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub(super) enum FixtureKind {
    #[default]
    FixedGeometry,
    RollerSlider,
    FixedHinge,
}

impl FixtureKind {
    pub(super) const ALL: [FixtureKind; 3] = [
        FixtureKind::FixedGeometry,
        FixtureKind::RollerSlider,
        FixtureKind::FixedHinge,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            FixtureKind::FixedGeometry => "双端固支梁",
            FixtureKind::RollerSlider => "简支梁（铰支 + 滚支）",
            FixtureKind::FixedHinge => "悬臂梁（左端固定）",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub(super) enum MeshDensity {
    Coarse,
    #[default]
    Standard,
    FineCurvature,
}

impl MeshDensity {
    pub(super) const ALL: [MeshDensity; 3] = [
        MeshDensity::Coarse,
        MeshDensity::Standard,
        MeshDensity::FineCurvature,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            MeshDensity::Coarse => "粗采样 · 5 点",
            MeshDensity::Standard => "标准采样 · 11 点",
            MeshDensity::FineCurvature => "精细采样 · 41 点",
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct SimState {
    pub(super) domain: SimulationDomain,
    pub(super) fixture: FixtureKind,
    pub(super) mesh: MeshDensity,
    pub(super) gravity_enabled: bool,
    pub(super) load_input: String,
    pub(super) secondary_input: String,
    pub(super) probe_idx: usize,
    history: Vec<Case>,
}

impl Default for SimState {
    fn default() -> Self {
        Self {
            domain: SimulationDomain::PhysicalStructural,
            fixture: FixtureKind::RollerSlider,
            mesh: MeshDensity::Standard,
            gravity_enabled: true,
            load_input: "8.5".into(),
            secondary_input: "250".into(),
            probe_idx: 5,
            history: Vec::new(),
        }
    }
}

impl SimState {
    pub(super) fn restore_cases(&mut self, doc: &ProjectDocument) {
        self.history = doc
            .simulation_cases
            .iter()
            .take(8)
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect();
    }
    pub(super) fn set_domain(&mut self, domain: SimulationDomain) {
        if self.domain != domain {
            self.domain = domain;
            let (l, s) = match domain {
                SimulationDomain::PhysicalStructural => ("8.5", "250"),
                SimulationDomain::PhysicalThermal => ("35.0", "25"),
                SimulationDomain::ChemicalCorrosion => ("6.5", "30"),
                SimulationDomain::ElectromagneticEmc => ("100.0", "60"),
            };
            self.load_input = l.into();
            self.secondary_input = s.into();
        }
    }

    pub(super) fn param_labels(domain: SimulationDomain) -> (&'static str, &'static str) {
        match domain {
            SimulationDomain::PhysicalStructural => ("均布活载 (kN/m²):", "挠度限值 L/n，n:"),
            SimulationDomain::PhysicalThermal => ("温差边界 ΔT (K):", "环境温度 (°C):"),
            SimulationDomain::ChemicalCorrosion => ("环境酸碱度 (pH):", "设计寿命 (年):"),
            SimulationDomain::ElectromagneticEmc => ("干扰频率 (MHz):", "屏蔽目标 (dB):"),
        }
    }

    pub(super) fn domain_label(domain: SimulationDomain) -> &'static str {
        match domain {
            SimulationDomain::PhysicalStructural => "物理: 静应力",
            SimulationDomain::PhysicalThermal => "物理: 热传导",
            SimulationDomain::ChemicalCorrosion => "化学: 腐蚀",
            SimulationDomain::ElectromagneticEmc => "电磁: EMC",
        }
    }

    pub(super) fn parse_request(&self, entity_id: Uuid) -> Result<SimulationRequest, String> {
        let load_param = Decimal::from_str(self.load_input.trim())
            .map_err(|_| format!("主载荷参数必须为精确十进制数字: '{}'", self.load_input))?;
        let secondary_param = Decimal::from_str(self.secondary_input.trim())
            .map_err(|_| format!("次边界参数必须为精确十进制数字: '{}'", self.secondary_input))?;
        let valid = match self.domain {
            SimulationDomain::PhysicalStructural => {
                load_param >= dec!(0.1) && secondary_param >= dec!(1)
            }
            SimulationDomain::PhysicalThermal => {
                load_param >= dec!(1) && secondary_param >= dec!(-273.15)
            }
            SimulationDomain::ChemicalCorrosion => {
                (dec!(0)..=dec!(14)).contains(&load_param) && secondary_param >= dec!(1)
            }
            SimulationDomain::ElectromagneticEmc => {
                load_param >= dec!(0.001) && secondary_param >= dec!(1)
            }
        };
        if !valid || load_param > dec!(1000000) || secondary_param > dec!(1000000) {
            return Err("输入超出估算范围。载荷 ≥0.1、温差 ≥1 K、pH 0–14、频率 ≥0.001 MHz。环境温度 ≥−273.15°C，其余次参数 ≥1，输入上限 10⁶".into());
        }
        Ok(SimulationRequest {
            entity_id,
            domain: self.domain,
            load_param,
            secondary_param,
        })
    }
}

impl EngCraftDesktopApp {
    pub(super) fn sim_run_with_state(&mut self, domain: SimulationDomain) {
        self.sim_result = None;
        self.sim_state.set_domain(domain);
        let Some(sel_id) = self.selected_id else {
            self.notify("请先选中一个构件再运行仿真", true);
            return;
        };
        let Some(ent) = self.doc.entities.iter().find(|e| e.id == sel_id).cloned() else {
            return;
        };
        let req = match self.sim_state.parse_request(sel_id) {
            Ok(r) => r,
            Err(err) => {
                self.notify(err, true);
                return;
            }
        };
        let Some(mat) = ent
            .property_id
            .as_ref()
            .and_then(|id| self.doc.property_library.get(id))
            .cloned()
        else {
            self.notify("请先在 04 属性绑定有效材料", true);
            return;
        };
        let ph = &mat.physical;
        if ent.dims.length.to_decimal_m() < dec!(0.05)
            || ent.dims.width.to_decimal_m() < dec!(0.02)
            || ent.dims.height.to_decimal_m() < dec!(0.02)
        {
            self.notify("当前解析模型最小长宽高为 50 × 20 × 20 mm", true);
            return;
        }
        if match domain {
            SimulationDomain::PhysicalStructural => {
                ph.youngs_modulus_mpa < dec!(100)
                    || ph.yield_strength_mpa < dec!(0.1)
                    || ph.density_kg_m3 <= dec!(0)
            }
            SimulationDomain::PhysicalThermal => ph.thermal_conductivity_w_mk <= dec!(0),
            SimulationDomain::ChemicalCorrosion => mat.chemical.corrosion_rate_mm_yr < dec!(0),
            SimulationDomain::ElectromagneticEmc => {
                mat.electromagnetic.electrical_conductivity_s_m < dec!(0.0001)
                    || mat.electromagnetic.relative_permeability < dec!(1)
            }
        } {
            self.notify("材料参数缺失或超出此解析模型范围，请复核 04 属性", true);
            return;
        }
        let support = match self.sim_state.fixture {
            FixtureKind::FixedGeometry => eng_sim::Support::FixedEnds,
            FixtureKind::FixedHinge => eng_sim::Support::Cantilever,
            FixtureKind::RollerSlider => eng_sim::Support::Simple,
        };
        let n = match self.sim_state.mesh {
            MeshDensity::Coarse => 4,
            MeshDensity::Standard => 10,
            MeshDensity::FineCurvature => 40,
        };
        let res = eng_sim::run_case(
            &ent,
            &self.doc.property_library,
            &req,
            support,
            self.sim_state.gravity_enabled,
            n,
        );
        self.notify(
            format!(
                "解析估算完成 ({}): {} = {} {} | SF={}",
                SimState::domain_label(domain),
                res.primary_metric_name,
                res.primary_value,
                res.primary_unit,
                res.safety_factor
            ),
            !res.passed,
        );
        self.sim_state.probe_idx = res.contour_samples.len() / 2;
        let case = Case {
            id: Uuid::new_v4(),
            material: mat,
            dims: ent.dims,
            created: Utc::now(),
            version: env!("CARGO_PKG_VERSION").into(),
            revision: self.doc.revision,
            request: req,
            fixture: self.sim_state.fixture,
            mesh: self.sim_state.mesh,
            gravity: self.sim_state.gravity_enabled,
            result: res.clone(),
        };
        let Ok(value) = serde_json::to_value(&case) else {
            self.notify("算例存档失败", true);
            return;
        };
        self.doc.simulation_cases.insert(0, value);
        self.doc.simulation_cases.truncate(8);
        self.doc.updated_at = Utc::now();
        self.sim_state.history.insert(0, case);
        if self.sim_state.history.len() > 8 {
            self.sim_state.history.truncate(8);
        }
        self.sim_result = Some(res);
        self.drawer_open = true;
        self.drawer_mode = DrawerMode::Sim;
    }

    pub(super) fn sim_ribbon(&mut self, ui: &mut Ui) {
        let demo_fly = self.demo_flyout_id.clone();
        let is_demo = |id: &str| demo_fly.as_deref() == Some(id);

        sw_ribbon_flyout_btn(
            ui,
            "fly_sim_new",
            SwIcon::NewDoc,
            "新算例",
            false,
            is_demo("sim_new"),
            |ui| {
                ui.label(
                    RichText::new("SOLIDWORKS Simulation 算例类型")
                        .strong()
                        .size(11.0)
                        .color(SW_BLUE),
                );
                ui.separator();
                if ui.button("1. 物理 — 静应力算例 (Static)").clicked() {
                    self.vp.show_fea_mesh = true;
                    self.sim_run_with_state(SimulationDomain::PhysicalStructural);
                }
                if ui.button("2. 物理 — 热力算例 (Thermal)").clicked() {
                    self.sim_run_with_state(SimulationDomain::PhysicalThermal);
                }
                if ui.button("3. 化学 — 腐蚀耐久性算例 (ISO 12944)").clicked() {
                    self.sim_run_with_state(SimulationDomain::ChemicalCorrosion);
                }
                if ui.button("4. 电磁 — EMC 屏蔽效能算例").clicked() {
                    self.sim_run_with_state(SimulationDomain::ElectromagneticEmc);
                }
            },
        );
        if sw_ribbon_btn(
            ui,
            SwIcon::DesignLibraryBooks,
            "应用材料",
            self.task_tab == TaskTab::Library,
        )
        .clicked()
        {
            self.task_tab = TaskTab::Library;
        }
        sw_ribbon_flyout_btn(
            ui,
            "fly_sim_fix",
            SwIcon::SimFixture,
            "夹具顾问",
            false,
            is_demo("sim_fix"),
            |ui| {
                for f in FixtureKind::ALL {
                    if ui
                        .selectable_label(self.sim_state.fixture == f, f.label())
                        .clicked()
                    {
                        self.sim_state.fixture = f;
                        self.left_pane_visible = true;
                        self.left_tab = LeftTab::PropertyMgr;
                        self.notify(format!("夹具已切换为: {}", f.label()), false);
                    }
                }
            },
        );
        sw_ribbon_flyout_btn(
            ui,
            "fly_sim_load",
            SwIcon::SimLoad,
            "外部载荷",
            false,
            is_demo("sim_load"),
            |ui| {
                if ui.button("均布压强 8.5 kN/m² (标准活载)").clicked() {
                    self.sim_state
                        .set_domain(SimulationDomain::PhysicalStructural);
                    self.sim_state.load_input = "8.5".into();
                    self.left_pane_visible = true;
                    self.left_tab = LeftTab::PropertyMgr;
                    self.notify("外部载荷: 已设置 8.5 kN/m² 均布活载", false);
                }
                if ui.button("重载工况 18.0 kN/m² (设备撬块)").clicked() {
                    self.sim_state
                        .set_domain(SimulationDomain::PhysicalStructural);
                    self.sim_state.load_input = "18.0".into();
                    self.left_pane_visible = true;
                    self.left_tab = LeftTab::PropertyMgr;
                    self.notify("外部载荷: 已设置 18.0 kN/m² 重载工况", false);
                }
                if ui.button("切换重力加速度 g=9.81 m/s²").clicked() {
                    self.sim_state.gravity_enabled = !self.sim_state.gravity_enabled;
                    self.notify(
                        format!(
                            "重力场 Z-: {}",
                            if self.sim_state.gravity_enabled {
                                "已启用"
                            } else {
                                "已关闭"
                            }
                        ),
                        false,
                    );
                }
                if ui.button("温度边界 ΔT=45 K (Thermal)").clicked() {
                    self.sim_state.set_domain(SimulationDomain::PhysicalThermal);
                    self.sim_state.load_input = "45.0".into();
                    self.sim_run_with_state(SimulationDomain::PhysicalThermal);
                }
            },
        );
        sw_ribbon_flyout_btn(
            ui,
            "fly_sim_mesh",
            SwIcon::SimMesh,
            "划分网格",
            self.vp.show_fea_mesh,
            is_demo("sim_mesh"),
            |ui| {
                for m in MeshDensity::ALL {
                    if ui
                        .selectable_label(self.sim_state.mesh == m, m.label())
                        .clicked()
                    {
                        self.sim_state.mesh = m;
                        self.vp.show_fea_mesh = true;
                        self.notify(format!("已切换解析结果采样密度: {}", m.label()), false);
                    }
                }
                ui.separator();
                if ui.button("隐藏示意网格").clicked() {
                    self.vp.show_fea_mesh = false;
                }
            },
        );
        ui.separator();
        if sw_ribbon_btn(
            ui,
            SwIcon::FeaStress,
            "物理:静力",
            self.sim_state.domain == SimulationDomain::PhysicalStructural,
        )
        .clicked()
        {
            self.vp.show_fea_mesh = true;
            self.sim_run_with_state(SimulationDomain::PhysicalStructural);
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::FeaThermal,
            "物理:热传",
            self.sim_state.domain == SimulationDomain::PhysicalThermal,
        )
        .clicked()
        {
            self.sim_run_with_state(SimulationDomain::PhysicalThermal);
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::FeaChem,
            "化学:腐蚀",
            self.sim_state.domain == SimulationDomain::ChemicalCorrosion,
        )
        .clicked()
        {
            self.sim_run_with_state(SimulationDomain::ChemicalCorrosion);
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::FeaEmc,
            "电磁:屏蔽",
            self.sim_state.domain == SimulationDomain::ElectromagneticEmc,
        )
        .clicked()
        {
            self.sim_run_with_state(SimulationDomain::ElectromagneticEmc);
        }
        ui.separator();
        self.invalidate_case();
        if sw_ribbon_btn(ui, SwIcon::ProbeSensor, "探测结果", false).clicked() {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            if let Some(sim) = &self.sim_result {
                if let Some(sample) = sim.contour_samples.get(self.sim_state.probe_idx) {
                    self.notify(
                        format!(
                            "探针 x/L={}: {} = {} {} (许用比 {})",
                            sample.normalized_pos,
                            sim.primary_metric_name,
                            sample.value,
                            sim.primary_unit,
                            sample.ratio_to_limit
                        ),
                        false,
                    );
                }
            } else {
                self.notify("请先运行静力/热传/化学/电磁任一算例后再探测", true);
            }
        }
        if sw_ribbon_btn(ui, SwIcon::ExportArrow, "导出Deck", false).clicked() {
            self.export_solver();
        }
        if sw_ribbon_btn(ui, SwIcon::ClearX, "清除云图", false).clicked() {
            self.sim_result = None;
            self.vp.show_fea_mesh = false;
        }
    }

    pub(super) fn sim_panel(&mut self, ui: &mut Ui) {
        Frame::none()
            .fill(Color32::from_rgb(233, 240, 250))
            .inner_margin(Margin::symmetric(6.0, 4.0))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("▶ 运行算例").strong().color(SW_OK))
                        .clicked()
                    {
                        let d = self.sim_state.domain;
                        if d == SimulationDomain::PhysicalStructural {
                            self.vp.show_fea_mesh = true;
                        }
                        self.sim_run_with_state(d);
                    }
                    if ui.button(RichText::new("× 清除").color(SW_ERR)).clicked() {
                        self.sim_result = None;
                        self.vp.show_fea_mesh = false;
                    }
                    ui.label(RichText::new("Simulation 算例").strong().size(11.5));
                });
            });
        ui.add_space(4.0);

        let sel_name = self
            .selected_id
            .and_then(|id| self.doc.entities.iter().find(|e| e.id == id))
            .map(|e| e.name.clone())
            .unwrap_or_else(|| "未选中构件".into());

        Self::group_box(ui, "1. 算例类型与目标构件", |ui| {
            ui.label(
                RichText::new(format!("目标构件: {sel_name}"))
                    .strong()
                    .size(10.5),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
                for d in [
                    SimulationDomain::PhysicalStructural,
                    SimulationDomain::PhysicalThermal,
                    SimulationDomain::ChemicalCorrosion,
                    SimulationDomain::ElectromagneticEmc,
                ] {
                    let active = self.sim_state.domain == d;
                    let btn = egui::Button::new(
                        RichText::new(SimState::domain_label(d))
                            .size(10.5)
                            .color(if active { Color32::WHITE } else { SW_TEXT }),
                    )
                    .fill(if active {
                        SW_BLUE
                    } else {
                        Color32::from_rgb(236, 240, 246)
                    })
                    .rounding(Rounding::same(3.0));
                    if ui.add(btn).clicked() {
                        self.sim_state.set_domain(d);
                    }
                }
            });
        });

        Self::group_box(ui, "2. 解析估算 · 边界与采样", |ui| {
            ui.label("解析估算采用外包尺寸。支承与自重仅用于矩形等截面梁。采样仅改变取点。Deck 为未验证的外部求解器模板。");
            if self.sim_state.domain == SimulationDomain::PhysicalStructural {
                egui::ComboBox::from_id_salt("sim_fixture_cb")
                    .width(235.0)
                    .selected_text(self.sim_state.fixture.label())
                    .show_ui(ui, |ui| {
                        for f in FixtureKind::ALL {
                            ui.selectable_value(&mut self.sim_state.fixture, f, f.label());
                        }
                    });
            }
            let (l_lbl, s_lbl) = SimState::param_labels(self.sim_state.domain);
            ui.horizontal(|ui| {
                ui.label(RichText::new(l_lbl).size(10.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.sim_state.load_input)
                            .desired_width(95.0),
                    );
                });
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(s_lbl).size(10.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.sim_state.secondary_input)
                            .desired_width(95.0),
                    );
                });
            });
            if self.sim_state.domain == SimulationDomain::PhysicalStructural {
                ui.checkbox(
                    &mut self.sim_state.gravity_enabled,
                    "启用自重重力场 (g = 9.81 m/s²)",
                );
            }
            egui::ComboBox::from_id_salt("sim_mesh_cb")
                .width(235.0)
                .selected_text(self.sim_state.mesh.label())
                .show_ui(ui, |ui| {
                    for m in MeshDensity::ALL {
                        ui.selectable_value(&mut self.sim_state.mesh, m, m.label());
                    }
                });
            ui.checkbox(
                &mut self.vp.show_fea_mesh,
                "显示视口示意网格（非有限元求解）",
            );
        });

        self.invalidate_case();
        if let Some(sim) = self.sim_result.clone() {
            Self::group_box(ui, "3. 求解结果与云图探针", |ui| {
                let status_col = if sim.passed { SW_OK } else { SW_ERR };
                let status_txt = if sim.passed {
                    "✓ 校核通过"
                } else {
                    "× 超出许用限值"
                };
                ui.label(
                    RichText::new(format!("{status_txt} · SF = {}", sim.safety_factor))
                        .strong()
                        .color(status_col),
                );
                ui.label(
                    RichText::new(format!(
                        "{}: {} {} (限值 {})",
                        sim.primary_metric_name,
                        sim.primary_value,
                        sim.primary_unit,
                        sim.allowable_limit
                    ))
                    .monospace()
                    .size(10.5),
                );
                ui.label(
                    RichText::new(format!(
                        "{}: {} {}",
                        sim.secondary_metric_name, sim.secondary_value, sim.secondary_unit
                    ))
                    .monospace()
                    .size(10.5)
                    .color(SW_MUTED),
                );
                if !sim.contour_samples.is_empty() {
                    ui.separator();
                    let max_idx = sim.contour_samples.len().saturating_sub(1);
                    self.sim_state.probe_idx = self.sim_state.probe_idx.min(max_idx);
                    ui.add(
                        egui::Slider::new(&mut self.sim_state.probe_idx, 0..=max_idx)
                            .text("探针位置 (站位)"),
                    );
                    if let Some(s) = sim.contour_samples.get(self.sim_state.probe_idx) {
                        ui.label(
                            RichText::new(format!(
                                "x/L = {}  →  {} {}  (许用比 {})",
                                s.normalized_pos, s.value, sim.primary_unit, s.ratio_to_limit
                            ))
                            .monospace()
                            .size(10.5)
                            .color(SW_BLUE),
                        );
                    }
                }
                ui.horizontal(|ui| {
                    if ui
                        .small_button(format!("导出 {}", sim.deck_filename))
                        .clicked()
                    {
                        self.save_export_file(
                            &sim.deck_filename,
                            sim.solver_deck_preview.as_bytes(),
                        );
                    }
                });
            });
        }

        if !self.sim_state.history.is_empty() {
            Self::group_box(ui, "4. 算例历史对比", |ui| {
                ui.label("保留最近 8 次估算。复算使用当前构件和材料，JSON 保留原参数与结果。");
                let hist = self.sim_state.history.clone();
                for case in &hist {
                    let item = &case.result;
                    let badge = if item.passed { "✓" } else { "×" };
                    let label = format!(
                        "{badge} {} · {} = {} {} (SF={})",
                        SimState::domain_label(item.domain),
                        item.entity_name.chars().take(12).collect::<String>(),
                        item.primary_value,
                        item.primary_unit,
                        item.safety_factor
                    );
                    if ui
                        .selectable_label(
                            false,
                            RichText::new(format!("R{} · {label} · 复算", case.revision))
                                .size(10.0),
                        )
                        .clicked()
                    {
                        self.repeat_case(case);
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button("算例 JSON").clicked() {
                            match serde_json::to_vec_pretty(case) {
                                Ok(bytes) => self.save_export_file(
                                    &format!("case-r{}-{}.json", case.revision, case.id),
                                    &bytes,
                                ),
                                Err(e) => self.notify(e.to_string(), true),
                            }
                        }
                        if let Some(current) = self
                            .sim_result
                            .as_ref()
                            .filter(|s| s.entity_id == item.entity_id && s.domain == item.domain)
                        {
                            ui.label(format!(
                                "当前 − 历史 = {} {}",
                                current.primary_value - item.primary_value,
                                item.primary_unit
                            ));
                        }
                    });
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn sim_state_parses_custom_loads_and_updates_domain_defaults() {
        let mut st = SimState::default();
        st.load_input = "18.5".into();
        st.secondary_input = "50".into();
        let req = st.parse_request(Uuid::new_v4()).expect("valid load");
        assert_eq!(req.load_param, dec!(18.5));
        assert_eq!(req.secondary_param, dec!(50));

        st.set_domain(SimulationDomain::ElectromagneticEmc);
        let req2 = st.parse_request(Uuid::new_v4()).expect("valid emc");
        assert_eq!(req2.domain, SimulationDomain::ElectromagneticEmc);
        assert_eq!(req2.load_param, dec!(100.0));
    }

    #[test]
    fn sim_state_rejects_invalid_decimal_load() {
        let mut st = SimState::default();
        st.load_input = "abc".into();
        assert!(st.parse_request(Uuid::new_v4()).is_err());
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Case {
    id: Uuid,
    material: eng_props::PropertyProfile,
    dims: eng_core::ExactDimension3D,
    created: chrono::DateTime<Utc>,
    version: String,
    revision: u32,
    request: SimulationRequest,
    fixture: FixtureKind,
    mesh: MeshDensity,
    gravity: bool,
    result: SimulationResult,
}
impl EngCraftDesktopApp {
    pub(super) fn invalidate_case(&mut self) {
        if self.sim_result.is_none() {
            return;
        }
        let s = &self.sim_state;
        let valid = s.history.first().is_some_and(|c| {
            c.revision == self.doc.revision
                && Some(c.request.entity_id) == self.selected_id
                && c.fixture == s.fixture
                && c.gravity == s.gravity_enabled
                && c.mesh == s.mesh
                && s.parse_request(c.request.entity_id).is_ok_and(|r| {
                    r.domain == c.request.domain
                        && r.load_param == c.request.load_param
                        && r.secondary_param == c.request.secondary_param
                })
        });
        if !valid {
            self.sim_result = None;
        }
    }
    fn repeat_case(&mut self, c: &Case) {
        if !self
            .doc
            .entities
            .iter()
            .any(|e| e.id == c.request.entity_id)
        {
            self.notify("原构件已删除，无法复算", true);
            return;
        }
        self.selected_id = Some(c.request.entity_id);
        let s = &mut self.sim_state;
        s.domain = c.request.domain;
        s.load_input = c.request.load_param.to_string();
        s.secondary_input = c.request.secondary_param.to_string();
        s.fixture = c.fixture;
        s.mesh = c.mesh;
        s.gravity_enabled = c.gravity;
        self.sim_run_with_state(c.request.domain);
    }
}

#[test]
fn beam_case_support_gravity_and_staleness() {
    let mut a = EngCraftDesktopApp::initial();
    let e = &mut a.doc.entities[0];
    e.property_id = Some("mat-steel-s355".into());
    e.dims.length = FixedLength::from_mm(4000);
    e.dims.width = FixedLength::from_mm(200);
    e.dims.height = FixedLength::from_mm(200);
    a.selected_id = Some(e.id);
    a.sim_state.gravity_enabled = false;
    a.sim_state.load_input = "10".into();
    let d = SimulationDomain::PhysicalStructural;
    a.sim_run_with_state(d);
    let case = a.sim_state.history[0].clone();
    assert_eq!(case.result.primary_value, dec!(3));
    a.sim_state.fixture = FixtureKind::FixedHinge;
    a.invalidate_case();
    assert!(a.sim_result.is_none());
    a.sim_run_with_state(d);
    assert_eq!(a.sim_result.as_ref().unwrap().primary_value, dec!(12));
    a.sim_state.fixture = FixtureKind::FixedGeometry;
    a.sim_state.mesh = MeshDensity::FineCurvature;
    a.sim_run_with_state(d);
    assert_eq!(a.sim_result.as_ref().unwrap().primary_value, dec!(2));
    assert_eq!(a.sim_result.as_ref().unwrap().contour_samples.len(), 41);
    a.sim_state.gravity_enabled = true;
    a.sim_run_with_state(d);
    assert!(a.sim_result.as_ref().unwrap().primary_value > dec!(2));
    a.recompute_all();
    a.repeat_case(&case);
    assert_eq!(a.sim_state.history[0].revision, a.doc.revision);
    a.sim_state.load_input = "-1".into();
    a.sim_run_with_state(d);
    assert!(a.sim_result.is_none());
    let saved = pack_ecp_bundle(&a.export_snapshot()).unwrap();
    a.replace_document(unpack_ecp_bundle(&saved).unwrap().1);
    assert!(a.sim_result.is_none());
    assert_eq!(a.sim_state.history.last().unwrap().id, case.id);
    a.replace_document(seed::build_seed_project());
    assert!(a.sim_state.history.is_empty());
}

#[test]
fn secondary_inputs_and_missing_material() {
    let mut a = EngCraftDesktopApp::initial();
    let e = &mut a.doc.entities[0];
    e.property_id = Some("mat-steel-s355".into());
    a.selected_id = Some(e.id);
    let d = SimulationDomain::PhysicalThermal;
    a.sim_state.set_domain(d);
    a.sim_state.load_input = "35".into();
    a.sim_state.secondary_input = "12".into();
    a.sim_run_with_state(d);
    let r = a.sim_result.as_ref().unwrap();
    assert_eq!(r.secondary_value, dec!(47));
    assert_eq!(r.passed, r.primary_value <= r.allowable_limit);
    a.sim_state.set_domain(SimulationDomain::ChemicalCorrosion);
    a.sim_state.load_input = "14.01".into();
    assert!(a.sim_state.parse_request(a.selected_id.unwrap()).is_err());
    let d = SimulationDomain::ElectromagneticEmc;
    a.sim_state.set_domain(d);
    a.sim_state.secondary_input = "130".into();
    a.sim_run_with_state(d);
    assert!(!a.sim_result.as_ref().unwrap().passed);
    a.doc.entities[0].property_id = None;
    a.sim_run_with_state(d);
    assert!(a.sim_result.is_none());
}
