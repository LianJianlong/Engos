use super::*;
use rust_decimal::Decimal;
use eng_sim::StructuralLoadKind;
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
    pub(super) structural_load_kind:StructuralLoadKind,
    pub(super) point_input:String,
    pub(super) screen_factor_input:String,
    error:Option<String>,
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
            load_input: String::new(),
            secondary_input: "250".into(),
            structural_load_kind:StructuralLoadKind::PressureKnm2,
            point_input:"0".into(),
            screen_factor_input:"1.5".into(),
            error:None,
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
            .take(32)
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect();
        if self.history.len()!=doc.simulation_cases.len(){self.error=Some("部分历史算例无法解析；原始ECP记录已保留".into());}
    }
    pub(super) fn set_domain(&mut self, domain: SimulationDomain) {
        if self.domain != domain {
            self.domain = domain;
            let (l, s) = match domain {
                SimulationDomain::PhysicalStructural => ("", "250"),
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
            SimulationDomain::PhysicalStructural => ("均布面载 (kN/m²):", "挠度限值 L/n，n:"),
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
                load_param >= Decimal::ZERO && secondary_param >= dec!(1)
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
            return Err("输入超出估算范围。静力载荷 ≥0、温差 ≥1 K、pH 0–14、频率 ≥0.001 MHz。环境温度 ≥−273.15°C，其余次参数 ≥1，输入上限 10⁶".into());
        }
        let (point,factor)=if self.domain==SimulationDomain::PhysicalStructural{
            let p=Decimal::from_str(self.point_input.trim()).map_err(|_|"集中力须为精确十进制 kN")?;
            let f=Decimal::from_str(self.screen_factor_input.trim()).map_err(|_|"筛查系数须为精确十进制")?;
            if !(Decimal::ZERO..=dec!(1000000)).contains(&p)||!(Decimal::ONE..=dec!(100)).contains(&f){return Err("集中力0–10⁶ kN，筛查系数1–100".into());}
            (p,f)
        }else{(Decimal::ZERO,dec!(1.5))};
        Ok(SimulationRequest {
            entity_id,
            domain: self.domain,
            load_param,
            secondary_param,
            structural_load_kind:self.structural_load_kind,
            structural_point_kn:point,
            structural_screen_factor:factor,
        })
    }
}

impl EngCraftDesktopApp {
    fn sim_error(&mut self,err:impl Into<String>){
        let e=err.into();self.sim_result=None;self.sim_state.error=Some(e.clone());self.vp.show_fea_mesh=false;self.notify(e,true);
    }
    fn sim_input_digest(ent:&EngineeringEntity,mat:&eng_props::PropertyProfile,req:&SimulationRequest,fixture:FixtureKind,mesh:MeshDensity,gravity:bool)->String{
        eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value((ent,mat,req,fixture,mesh,gravity)).expect("serializable case")).expect("serializable case"))
    }
    fn prepare_sim_domain(&mut self,domain:SimulationDomain){
        self.sim_result=None;self.sim_state.error=None;self.sim_state.set_domain(domain);self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;
        self.vp.show_fea_mesh=false;
    }
    pub(super) fn sim_run_with_state(&mut self, domain: SimulationDomain) {
        self.sim_result=None;self.sim_state.error=None;self.sim_state.set_domain(domain);
        if self.cad_active(){self.sim_error("请先确认或取消当前模型/草图操作");return;}
        if self.doc.simulation_cases.len()>=32{self.sim_error("工程已有32份算例记录，未覆盖历史；可另存工程后整理档案");return;}
        let Some(sel_id)=self.selected_id else{self.sim_error("请先选中一个构件再运行解析估算");return;};
        let Some(ent)=self.doc.entities.iter().find(|e|e.id==sel_id).cloned()else{self.sim_error("目标构件已不存在");return;};
        let req=match self.sim_state.parse_request(sel_id){Ok(r)=>r,Err(e)=>{self.sim_error(e);return;}};
        let Some(mat)=ent.property_id.as_ref().and_then(|id|self.doc.property_library.get(id)).cloned()else{self.sim_error("请先在04属性绑定有效材料");return;};
        let support=match self.sim_state.fixture{FixtureKind::FixedGeometry=>eng_sim::Support::FixedEnds,FixtureKind::FixedHinge=>eng_sim::Support::Cantilever,FixtureKind::RollerSlider=>eng_sim::Support::Simple};
        let n=match self.sim_state.mesh{MeshDensity::Coarse=>4,MeshDensity::Standard=>10,MeshDensity::FineCurvature=>40};
        let res=match eng_sim::run_case(&ent,&self.doc.property_library,&req,support,self.sim_state.gravity_enabled,n){Ok(r)=>r,Err(e)=>{self.sim_error(e);return;}};
        self.sim_state.probe_idx=res.contour_samples.len()/2;
        let digest=Self::sim_input_digest(&ent,&mat,&req,self.sim_state.fixture,self.sim_state.mesh,self.sim_state.gravity_enabled);
        let result_digest=eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(&res).unwrap()).unwrap());
        let case=Case{id:Uuid::new_v4(),material:mat,dims:ent.dims,created:Utc::now(),version:env!("CARGO_PKG_VERSION").into(),revision:self.doc.revision,
            request:req,fixture:self.sim_state.fixture,mesh:self.sim_state.mesh,gravity:self.sim_state.gravity_enabled,result:res.clone(),source_digest:Some(digest),source_entity:Some(ent),result_digest:Some(result_digest)};
        let Ok(value)=serde_json::to_value(&case)else{self.sim_error("算例存档失败");return;};
        self.doc.simulation_cases.insert(0,value);self.doc.updated_at=Utc::now();self.sim_state.history.insert(0,case);
        self.notify(format!("解析筛查完成：{} {}；非有限元求解或工程认证",res.primary_value,res.primary_unit),!res.passed);
        self.sim_result=Some(res);self.drawer_open=true;self.drawer_mode=DrawerMode::Sim;
        self.vp.show_fea_mesh=false;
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
                    RichText::new("解析仿真算例类型")
                        .strong()
                        .size(11.0)
                        .color(SW_BLUE),
                );
                ui.separator();
                if ui.button("1. 物理 — 静应力算例 (Static)").clicked() {
                    self.prepare_sim_domain(SimulationDomain::PhysicalStructural);
                }
                if ui.button("2. 物理 — 热力算例 (Thermal)").clicked() {
                    self.prepare_sim_domain(SimulationDomain::PhysicalThermal);
                }
                if ui.button("3. 化学 — 腐蚀耐久性算例 (ISO 12944)").clicked() {
                    self.prepare_sim_domain(SimulationDomain::ChemicalCorrosion);
                }
                if ui.button("4. 电磁 — EMC 屏蔽效能算例").clicked() {
                    self.prepare_sim_domain(SimulationDomain::ElectromagneticEmc);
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
                if ui.button("示例均布压强 8.5 kN/m²（非设计值）").clicked() {
                    self.sim_state
                        .set_domain(SimulationDomain::PhysicalStructural);
                    self.sim_state.structural_load_kind=StructuralLoadKind::PressureKnm2;
                    self.sim_state.load_input = "8.5".into();
                    self.left_pane_visible = true;
                    self.left_tab = LeftTab::PropertyMgr;
                    self.notify("外部载荷: 已设置 8.5 kN/m² 均布活载", false);
                }
                if ui.button("示例均布压强 18.0 kN/m²（非设计值）").clicked() {
                    self.sim_state
                        .set_domain(SimulationDomain::PhysicalStructural);
                    self.sim_state.structural_load_kind=StructuralLoadKind::PressureKnm2;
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
                    self.left_tab=LeftTab::PropertyMgr;self.left_pane_visible=true;
                }
            },
        );
        sw_ribbon_flyout_btn(
            ui,
            "fly_sim_mesh",
            SwIcon::SimMesh,
            "解析采样",
            self.vp.show_fea_mesh,
            is_demo("sim_mesh"),
            |ui| {
                for m in MeshDensity::ALL {
                    if ui
                        .selectable_label(self.sim_state.mesh == m, m.label())
                        .clicked()
                    {
                        self.sim_state.mesh = m;
                        self.vp.show_fea_mesh = false;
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
            self.prepare_sim_domain(SimulationDomain::PhysicalStructural);
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::FeaThermal,
            "物理:热传",
            self.sim_state.domain == SimulationDomain::PhysicalThermal,
        )
        .clicked()
        {
            self.prepare_sim_domain(SimulationDomain::PhysicalThermal);
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::FeaChem,
            "化学:腐蚀",
            self.sim_state.domain == SimulationDomain::ChemicalCorrosion,
        )
        .clicked()
        {
            self.prepare_sim_domain(SimulationDomain::ChemicalCorrosion);
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::FeaEmc,
            "电磁:屏蔽",
            self.sim_state.domain == SimulationDomain::ElectromagneticEmc,
        )
        .clicked()
        {
            self.prepare_sim_domain(SimulationDomain::ElectromagneticEmc);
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
        if sw_ribbon_btn(ui, SwIcon::ClearX, "清除结果", false).clicked() {
            self.sim_result = None;
            self.sim_state.error=None;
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
                        self.sim_run_with_state(d);
                    }
                    if ui.button(RichText::new("× 清除").color(SW_ERR)).clicked() {
                        self.sim_result = None;
                        self.sim_state.error=None;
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
            if let Some(e)=self.selected_id.and_then(|id|self.doc.entities.iter().find(|e|e.id==id)){
                let d=e.dims;
                if [d.length,d.width,d.height].iter().all(|v|v.as_nm()>0&&v.as_nm()<=100_000_000_000){
                    ui.small(format!("模型外形 {} × {} × {} mm（截面须经轮廓校验）",d.length.to_decimal_mm(),d.width.to_decimal_mm(),d.height.to_decimal_mm()));
                }else{ui.colored_label(SW_ERR,"模型尺寸超出本解析范围");}
            }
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
                        self.prepare_sim_domain(d);
                    }
                }
            });
        });

        Self::group_box(ui, "2. 解析估算 · 边界与采样", |ui| {
            ui.label(if self.sim_state.domain==SimulationDomain::PhysicalStructural{"仅水平单跨实心矩形钢梁，Euler–Bernoulli小变形弹性筛查；非通用有限元、不含稳定、连接、疲劳或规范荷载组合。"}else{"旧版简化估算，后续专业复核；非有限元或认证结论。"});
            ui.small("Deck 是未执行的外部复核模板。解析采样只改变取点，不是网格或收敛。3D只标识分析目标，不是应力场。");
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
            if self.sim_state.domain==SimulationDomain::PhysicalStructural{
                ui.horizontal(|ui|{
                    let old=self.sim_state.structural_load_kind;
                    ui.selectable_value(&mut self.sim_state.structural_load_kind,StructuralLoadKind::PressureKnm2,"面荷载 kN/m²");
                    ui.selectable_value(&mut self.sim_state.structural_load_kind,StructuralLoadKind::LineKnm,"线荷载 kN/m");
                    if old!=self.sim_state.structural_load_kind{self.sim_state.load_input.clear();}
                });
            }
            let (mut l_lbl,s_lbl)=SimState::param_labels(self.sim_state.domain);
            if self.sim_state.domain==SimulationDomain::PhysicalStructural&&self.sim_state.structural_load_kind==StructuralLoadKind::LineKnm{l_lbl="均布线载 (kN/m):";}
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
                Self::prop_sim_row(ui,if self.sim_state.fixture==FixtureKind::FixedHinge{"自由端集中力 (kN)"}else{"跨中集中力 (kN)"},&mut self.sim_state.point_input);
                Self::prop_sim_row(ui,"筛查系数（非规范）",&mut self.sim_state.screen_factor_input);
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
        if let Some(error)=&self.sim_state.error{ui.colored_label(SW_ERR,error);}
        if let Some(sim) = self.sim_result.clone() {
            Self::group_box(ui, "3. 解析筛查结果与站位探针", |ui| {
                let status_col = if sim.passed { SW_OK } else { SW_ERR };
                let status_txt=if sim.structural.as_ref().is_some_and(|t|!t.small_deflection||!t.response_elastic){"× 超出线弹性/小变形适用域"}else if sim.passed{"输入筛查限值内（不是认证）"}else{"× 超出筛查限值"};
                ui.label(
                    RichText::new(status_txt)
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
                if let Some(t)=&sim.structural{
                    ui.label(format!("截面 b={} m, h={} m, L={} m",t.width_m,t.depth_m,t.length_m));
                    ui.label(format!("A={} m² · I={} m⁴ · W={} m³",t.area_m2,t.second_moment_m4.round_dp(12),t.section_modulus_m3.round_dp(12)));
                    ui.label(format!("材料 {} · E={} MPa · fy={} MPa",t.material_id,t.youngs_mpa,t.yield_mpa));
                    ui.label(format!("密度 {} kg/m³",t.density_kg_m3));
                    ui.small(format!("来源：{}（未独立核证）",t.material_source));
                    if let Some(c)=self.sim_state.history.first(){if let Some(sha)=&c.source_digest{ui.small(format!("来源 R{} · 输入 SHA-256 {}…",c.revision,&sha[..12]));}}
                    ui.label(format!("外载 {} + 自重 {} = {} N/m",t.applied_line_n_m.round_dp(3),t.self_weight_n_m.round_dp(3),t.total_line_n_m.round_dp(3)));
                    ui.label(format!("集中力 {} N · x={}m",t.point_load_n,t.point_x_m));
                    ui.label(format!("支反力 左 {} / 右 {} N",t.vertical_reaction_left_n.round_dp(3),t.vertical_reaction_right_n.round_dp(3)));
                    ui.label(format!("最大弯矩 {} N·m · 剪力 {} N",t.peak_abs_moment_nm.round_dp(3),t.peak_shear_n.round_dp(3)));
                    ui.label(format!("峰值剪应力 {} / {} MPa",t.peak_shear_mpa.round_dp(4),t.allowable_shear_mpa.round_dp(4)));
                    ui.label(format!("弯曲筛查系数 {} / 剪切 {}",t.bending_factor.map(|v|v.round_dp(3).to_string()).unwrap_or("无荷载 N/A".into()),t.shear_factor.map(|v|v.round_dp(3).to_string()).unwrap_or("无荷载 N/A".into())));
                    ui.collapsing("计算模型及边界",|ui|{for a in &t.assumptions{ui.small(a);}});
                    beam_plots(ui,t);
                }else{ui.small("旧版估算（非本阶段验证方法）");}
                if !sim.contour_samples.is_empty() {
                    ui.separator();
                    let max_idx = sim.contour_samples.len().saturating_sub(1);
                    self.sim_state.probe_idx = self.sim_state.probe_idx.min(max_idx);
                    ui.add(
                        egui::Slider::new(&mut self.sim_state.probe_idx, 0..=max_idx)
                            .text("探针位置 (站位)"),
                    );
                    if let Some(s) = sim.contour_samples.get(self.sim_state.probe_idx) {
                        if let Some(t)=sim.structural.as_ref().and_then(|t|t.stations.get(self.sim_state.probe_idx)){ui.small(format!("x={}m · M={} N·m · 位移={} mm",t.x_m.round_dp(4),t.signed_moment_nm.round_dp(4),t.downward_deflection_mm.round_dp(4)));}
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
                    if ui.small_button("导出未验证Deck").clicked(){self.export_solver();}
                    if ui.small_button("导出完整计算记录 JSON").clicked(){self.export_current_case();}

                });
            });
        }

        if !self.sim_state.history.is_empty() {
            Self::group_box(ui, "4. 算例历史对比", |ui| {
                ui.label("最多32份历史记录，不自动覆盖旧案。复算使用当前构件和材料；JSON保留原输入、来源和结果。");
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
                        if item.structural.as_ref().is_some_and(|t|t.bending_factor.is_none()&&t.shear_factor.is_none()){"N/A".into()}else{item.safety_factor.to_string()}
                    );
                    if ui
                        .selectable_label(
                            false,
                            RichText::new(format!("R{} · {}{label} · 复算", case.revision,if case.legacy(){"旧版历史估算 · "}else if !case.verified(){"档案摘要异常 · "}else{""}))
                                .size(10.0),
                        )
                        .clicked()
                    {
                        self.repeat_case(case);
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(case.legacy()||case.verified(),egui::Button::new("算例 JSON")).clicked() {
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
                                "当前 − 历史（可能不同输入）= {} {}",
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
    #[serde(default)]
    source_digest:Option<String>,
    #[serde(default)]
    source_entity:Option<EngineeringEntity>,
    #[serde(default)]
    result_digest:Option<String>,
}
impl Case{
    fn legacy(&self)->bool{self.source_digest.is_none()&&self.result_digest.is_none()&&self.source_entity.is_none()}
    fn verified(&self)->bool{
        let Some(e)=&self.source_entity else{return false;};
        self.source_digest.as_ref().is_some_and(|sha|sha==&EngCraftDesktopApp::sim_input_digest(e,&self.material,&self.request,self.fixture,self.mesh,self.gravity))&&self.result_digest.as_ref().is_some_and(|sha|sha==&eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(&self.result).unwrap()).unwrap()))
    }
}
impl EngCraftDesktopApp {
    pub(super) fn invalidate_case(&mut self) {
        if self.sim_result.is_none() {
            return;
        }
        let s=&self.sim_state;
        let valid=s.history.first().is_some_and(|c|{
            c.verified()&&c.revision==self.doc.revision&&Some(c.request.entity_id)==self.selected_id&&c.fixture==s.fixture&&c.gravity==s.gravity_enabled&&c.mesh==s.mesh&&
            s.parse_request(c.request.entity_id).is_ok_and(|r|{
                if r!=c.request{return false;}
                let Some(e)=self.doc.entities.iter().find(|e|e.id==c.request.entity_id)else{return false;};
                let Some(m)=e.property_id.as_ref().and_then(|id|self.doc.property_library.get(id))else{return false;};
                c.source_digest.as_ref().is_some_and(|sha|sha==&Self::sim_input_digest(e,m,&r,s.fixture,s.mesh,s.gravity_enabled))
            })
        });
        if !valid{self.sim_result=None;self.sim_state.error=Some("输入或模型/材料来源已变化；旧结果不再作为当前结果，历史保留".into());}
    }
    pub(super) fn export_current_case(&mut self){
        self.invalidate_case();
        if self.sim_result.is_none(){self.notify("没有有效当前算例；请重新运行",true);return;}
        if let Some(c)=self.sim_state.history.first(){let name=format!("case-r{}-{}.json",c.revision,c.id);match serde_json::to_vec_pretty(c){Ok(bytes)=>self.save_export_file(&name,&bytes),Err(e)=>self.notify(e.to_string(),true)}}
    }
    fn prop_sim_row(ui:&mut Ui,label:&str,value:&mut String){
        ui.horizontal(|ui|{ui.label(label);ui.add(egui::TextEdit::singleline(value).desired_width(90.));});
    }

    fn repeat_case(&mut self, c: &Case) {
        if !c.legacy()&&!c.verified(){self.sim_error("历史算例完整性异常，禁止将损坏输入复算为当前结果");return;}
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
        s.structural_load_kind=c.request.structural_load_kind;
        s.point_input=c.request.structural_point_kn.to_string();
        s.screen_factor_input=c.request.structural_screen_factor.to_string();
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
    e.category=EntityCategory::BimBeam;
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


fn beam_plots(ui:&mut Ui,t:&eng_sim::StructuralTrace){
    use rust_decimal::prelude::ToPrimitive as _;
    for (title,vals,color) in [
        ("弯矩图 M(x) · N·m",t.stations.iter().map(|s|s.signed_moment_nm).collect::<Vec<_>>(),SW_BLUE),
        ("挠度图 δ(x) · mm（向下为正）",t.stations.iter().map(|s|s.downward_deflection_mm).collect::<Vec<_>>(),SW_OK)
    ]{
        ui.small(title);
        let (rect,_)=ui.allocate_exact_size(Vec2::new(ui.available_width().max(120.),68.),egui::Sense::hover());
        let painter=ui.painter_at(rect);
        let hi=vals.iter().map(|x|x.abs()).max().unwrap_or(Decimal::ONE).max(dec!(0.000000001));
        let a=rect.left()+8.;let b=rect.right()-8.;let mid=rect.center().y;
        painter.line_segment([egui::pos2(a,mid),egui::pos2(b,mid)],egui::Stroke::new(1_f32,SW_MUTED));
        let pts=t.stations.iter().zip(vals).map(|(s,v)|egui::pos2(a+(b-a)*(s.x_m/t.length_m).to_f32().unwrap_or(0.),mid+(if title.starts_with("挠度"){1.}else{-1.})*(rect.height()*0.43)*(v/hi).to_f32().unwrap_or(0.))).collect::<Vec<_>>();
        painter.add(egui::Shape::line(pts,egui::Stroke::new(2_f32,color)));
        painter.text(egui::pos2(a,rect.bottom()),egui::Align2::LEFT_BOTTOM,"0",egui::FontId::proportional(10.),SW_MUTED);
        painter.text(egui::pos2(b,rect.bottom()),egui::Align2::RIGHT_BOTTOM,"L",egui::FontId::proportional(10.),SW_MUTED);
    }
}

#[cfg(test)]
mod structural_acceptance{
    use super::*;
    fn app()->EngCraftDesktopApp{
        let mut a=EngCraftDesktopApp::blank();
        let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::new_v4();e.name="合成实心钢梁 4m".into();
        e.category=EntityCategory::BimBeam;e.origin=FixedPoint3D::ORIGIN;e.dims=ExactDimension3D::from_mm(4000,200,200);
        e.cylinder=None;e.openings.clear();e.property_overrides.clear();e.param_bindings=Default::default();e.classification=TagClassification::Draft;
        let mut m=a.doc.property_library.get("mat-steel-s355").unwrap().clone();m.id="test-05a-steel".into();m.name="合成钢材参数（非产品资料）".into();
        m.custom.insert("engos.source.reference".into(),"合成验收算例：E=210000 MPa，fy=355 MPa，ρ=7850 kg/m³".into());
        e.property_id=Some(m.id.clone());a.doc.property_library.upsert(m);
        a.selected_id=Some(e.id);a.doc.entities.push(e);a.recompute_all();a.switch_module(ModuleId::Simulation);
        a.sim_state.gravity_enabled=false;a.sim_state.load_input="10".into();a.sim_state.point_input="4".into();a
    }
    fn click(a:&mut EngCraftDesktopApp,label:&str){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1400.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.sim_panel(ui));});
        let _=run(a,vec![]);let out=run(a,vec![]);
        let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).unwrap_or_else(||panic!("missing control {label}"));
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    fn capture(a:&mut EngCraftDesktopApp,name:&str){
        let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE")else{return};
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);ctx.set_pixels_per_point(1.);
        let render=|a:&mut EngCraftDesktopApp|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1920.,1400.))),..Default::default()},|ctx|{
            a.top_bar(ctx);
            egui::SidePanel::left("sim-capture").exact_width(560.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|a.sim_panel(ui));});
            egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx,|ui|{
                show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,&a.doc.entities,&a.hidden_ids,&a.transparent_ids,a.rollback_limit,a.selected_id,None,a.sim_result.as_ref(),None,None,true);
            });
        });
        for _ in 0..10{let _=render(a);}let out=render(a);
        let mesh=ctx.tessellate(out.shapes,out.pixels_per_point);let font=ctx.fonts(|f|f.image());
        let pixels:Vec<u8>=font.srgba_pixels(None).flat_map(|c|c.to_array()).collect();
        let meshes:Vec<_>=mesh.into_iter().map(|m|{
            let egui::epaint::Primitive::Mesh(v)=m.primitive else{panic!("capture requires vector mesh");};
            assert_eq!(v.texture_id,egui::TextureId::Managed(0));
            let vertices:Vec<_>=v.vertices.iter().map(|v|serde_json::json!([v.pos.x,v.pos.y,v.uv.x,v.uv.y,v.color.to_array()])).collect();
            serde_json::json!({"clip":[m.clip_rect.min.x,m.clip_rect.min.y,m.clip_rect.max.x,m.clip_rect.max.y],"vertices":vertices,"indices":v.indices})
        }).collect();let dir=std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.rgba")),pixels).unwrap();
        std::fs::write(dir.join(format!("{name}.json")),serde_json::to_vec(&serde_json::json!({"size":[1920,1400],"atlas_size":font.size,"meshes":meshes})).unwrap()).unwrap();
    }
    #[test]
    fn actual_run_export_reopen_and_stale_material_and_invalid_geometry(){
        let mut a=app();let pid=a.doc.entities[0].property_id.clone().unwrap();
        assert!(a.doc.simulation_cases.is_empty());assert!(a.sim_result.is_none());
        click(&mut a,"▶ 运行算例");
        let s=a.sim_result.as_ref().unwrap();let t=s.structural.as_ref().unwrap();
        assert_eq!(s.primary_value,dec!(6));assert_eq!(s.secondary_value,dec!(0.4286));
        assert_eq!(t.peak_abs_moment_nm,dec!(8000));assert_eq!(t.vertical_reaction_left_n,dec!(6000));
        assert_eq!(t.peak_shear_mpa,dec!(0.225));assert!(s.passed);assert!(a.sim_state.history[0].verified());
        let old=a.sim_state.history[0].clone();
        capture(&mut a,"05A_simple_beam");
        let dir=std::env::temp_dir().join(format!("engos-05a-{}",Uuid::new_v4()));a.export_dir=dir.clone();
        a.export_current_case();let path=dir.join(format!("case-r{}-{}.json",old.revision,old.id));
        let saved=std::fs::read(&path).unwrap();let read:Case=serde_json::from_slice(&saved).unwrap();assert!(read.verified());
        a.export_solver();assert!(std::fs::read_to_string(dir.join(&old.result.deck_filename)).unwrap().contains("NOT EXECUTED"));
        // Direct material mutation without revision advance invalidates digest, not only revision.
        let rev=a.doc.revision;a.doc.property_library.profiles.get_mut(&pid).unwrap().physical.youngs_modulus_mpa=dec!(200000);
        a.invalidate_case();assert_eq!(a.doc.revision,rev);assert!(a.sim_result.is_none());assert!(a.sim_state.history[0].verified());
        a.doc.property_library.profiles.get_mut(&pid).unwrap().physical.youngs_modulus_mpa=dec!(210000);
        a.sim_state.fixture=FixtureKind::FixedHinge;
        click(&mut a,"▶ 运行算例");let s=a.sim_result.as_ref().unwrap();assert_eq!(s.primary_value,dec!(24));assert_eq!(s.secondary_value,dec!(5.3333));
        capture(&mut a,"05A_cantilever");
        // New input changes and unsupported solid geometry never replace history or display results.
        a.doc.entities[0].dims.length=FixedLength::from_mm(1000);
        a.doc.entities[0].name="合成短深梁 1m（拒绝）".into();
        click(&mut a,"▶ 运行算例");assert!(a.sim_result.is_none());assert_eq!(a.doc.simulation_cases.len(),2);
        assert!(a.sim_state.error.as_ref().unwrap().contains("跨长"));
        capture(&mut a,"05A_unsupported_short_beam");
        assert_eq!(std::fs::read(&path).unwrap(),saved);
        let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();a.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);
        assert!(a.sim_result.is_none());assert_eq!(a.sim_state.history.len(),2);
        assert!(a.sim_state.history.iter().all(|c|c.verified()));
        // Tampering stored result is detected; original source remains intact.
        let mut fake=old.clone();fake.result.primary_value=dec!(999);assert!(!fake.verified());a.repeat_case(&fake);assert!(a.sim_result.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
