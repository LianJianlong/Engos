use super::*;
mod casebook;
mod fem_kernel;
use rust_decimal::Decimal;
use eng_sim::{StructuralLoadKind,PlateAxis,PlateBoundary,PlateRequest,PlateDetail,PlateTrace};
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
    plate_axis: Option<PlateAxis>,
    plate_basis:String,
    plate_first:String,
    plate_second:String,
    plate_limit:String,
    corrosion_faces:u8,
    error:Option<String>,
    pub(super) probe_idx: usize,
    history: Vec<Case>,
    book:Option<casebook::Book>,
    book_error:Option<String>,
    book_name:String,
    session_runs:std::collections::HashSet<Uuid>,
    fem:Option<fem_kernel::Draft>,fem_view:bool,fem_retire_reason:String,fem_retire:Option<(Uuid,String,String)>,fem_mesh_review:fem_kernel::MeshReviewState,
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
            plate_axis:None,plate_basis:String::new(),plate_first:String::new(),plate_second:String::new(),plate_limit:String::new(),corrosion_faces:1,
            error:None,
            probe_idx: 5,
            history: Vec::new(),
            book:None,book_error:None,book_name:String::new(),session_runs:Default::default(),fem:None,fem_view:false,fem_retire_reason:String::new(),fem_retire:None,fem_mesh_review:Default::default(),
        }
    }
}

impl SimState {
    pub(super) fn restore_cases(&mut self, doc: &ProjectDocument) {
        self.history = doc
            .simulation_cases
            .iter()
            .take(if doc.simulation_casebook.is_null(){32}else{casebook::MAX_RUNS})
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect();
        if self.history.len()!=doc.simulation_cases.len(){self.error=Some("部分历史算例无法解析；原始ECP记录已保留".into());}
        self.restore_book(&doc.simulation_casebook);self.fem_view=!doc.fem_records.is_empty();
    }
    pub(super) fn set_domain(&mut self, domain: SimulationDomain) {
        if self.domain != domain {
            self.domain = domain;
            let (l, s) = match domain {
                SimulationDomain::PhysicalStructural => ("", "250"),
                SimulationDomain::PhysicalThermal => ("", ""),
                SimulationDomain::ChemicalCorrosion => ("", ""),
                SimulationDomain::ElectromagneticEmc => ("", ""),
            };
            self.load_input = l.into();
            self.secondary_input = s.into();
            self.plate_axis=None;self.plate_basis.clear();self.plate_first.clear();self.plate_second.clear();self.plate_limit.clear();self.corrosion_faces=1;
        }
    }

    pub(super) fn param_labels(domain: SimulationDomain) -> (&'static str, &'static str) {
        match domain {
            SimulationDomain::PhysicalStructural => ("均布面载 (kN/m²):", "挠度限值 L/n，n:"),
            SimulationDomain::PhysicalThermal => ("A 侧边界温度 (°C):", "B 侧边界温度 (°C):"),
            SimulationDomain::ChemicalCorrosion => ("环境酸碱度 (pH):", "设计寿命 (年):"),
            SimulationDomain::ElectromagneticEmc => ("干扰频率 (MHz):", "吸收衰减目标 (dB):"),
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
            SimulationDomain::PhysicalStructural => load_param>=Decimal::ZERO && secondary_param>=dec!(1),
            SimulationDomain::PhysicalThermal => (-dec!(100)..=dec!(300)).contains(&load_param)&&(-dec!(100)..=dec!(300)).contains(&secondary_param),
            SimulationDomain::ChemicalCorrosion => (dec!(0)..=dec!(14)).contains(&load_param)&&secondary_param>=Decimal::ZERO,
            SimulationDomain::ElectromagneticEmc => load_param>=dec!(0.001)&&secondary_param>Decimal::ZERO,
        };
        if !valid||load_param>dec!(1000000)||secondary_param>dec!(1000000){return Err("边界输入超出解析范围，请检查单位与正负号".into());}
        let plate=if self.domain==SimulationDomain::PhysicalStructural{None}else{
            let axis=self.plate_axis.ok_or("请选择板体法向；不会自动以最小尺寸代替厚度")?;
            if self.plate_basis.trim().is_empty(){return Err("请输入边界及材料适用依据；可以明确标注合成假设".into());}
            let parse=|s:&str|Decimal::from_str(s.trim()).map_err(|_|"板体边界参数须为明确十进制数字".to_string());
            let boundary=match self.domain{
                SimulationDomain::PhysicalThermal=>PlateBoundary::Thermal{resistance_a_m2k_w:parse(&self.plate_first)?,resistance_b_m2k_w:parse(&self.plate_second)?,max_abs_flux_w_m2:parse(&self.plate_limit)?},
                SimulationDomain::ChemicalCorrosion=>PlateBoundary::Corrosion{rate_per_face_mm_year:parse(&self.plate_first)?,faces:self.corrosion_faces,min_residual_mm:parse(&self.plate_limit)?},
                SimulationDomain::ElectromagneticEmc=>PlateBoundary::Emc,
                _=>unreachable!(),
            };
            Some(PlateRequest{axis,boundary,basis:self.plate_basis.trim().into()})
        };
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
            plate,
        })
    }
}

impl EngCraftDesktopApp {
    fn sim_error(&mut self,err:impl Into<String>){
        let e=err.into();self.retire_active_run();self.mark_analysis_review();self.sim_result=None;self.sim_state.error=Some(e.clone());self.vp.show_fea_mesh=false;self.sync_working_book();self.notify(e,true);
    }
    fn sim_input_digest(ent:&EngineeringEntity,mat:&eng_props::PropertyProfile,req:&SimulationRequest,fixture:FixtureKind,mesh:MeshDensity,gravity:bool)->String{
        eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value((ent,mat,req,fixture,mesh,gravity)).expect("serializable case")).expect("serializable case"))
    }
    fn prepare_sim_domain(&mut self,domain:SimulationDomain)->bool{
        if self.sim_state.book.is_some(){return if self.sim_state.domain==domain{true}else{self.create_working_case(domain)};}
        self.retire_active_run();self.mark_analysis_review();self.sim_result=None;self.sim_state.error=None;self.sim_state.set_domain(domain);self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;
        self.vp.show_fea_mesh=false;true
    }
    pub(super) fn new_sim_case(&mut self,domain:SimulationDomain)->bool{
        self.create_working_case(domain)
    }
    pub(super) fn sim_run_with_state(&mut self, domain: SimulationDomain) {
        if self.fem_pending(){self.notify("请先确认或取消FEM候选",true);return;}
        if self.sim_state.book_error.is_some(){self.notify("算例册记录无效；原始ECP数据保留，禁止覆盖或作为当前证据",true);return;}
        self.retire_active_run();self.mark_analysis_review();self.sim_result=None;self.sim_state.error=None;self.sim_state.set_domain(domain);self.sync_working_book();
        if self.cad_active(){self.sim_error("请先确认或取消当前模型/草图操作");return;}
        let limit=if self.sim_state.book.is_some(){casebook::MAX_RUNS}else{32};
        if self.doc.simulation_cases.len()>=limit{self.sim_error(format!("工程已有{limit}份算例记录，未覆盖历史；可另存工程后整理档案"));return;}
        let Some(sel_id)=self.analysis_target() else{self.sim_error("请先选中一个构件再运行解析估算");return;};
        if self.doc.entities.iter().filter(|e|e.id==sel_id).count()>1{self.sim_error("当前算例目标身份重复");return;}
        self.selected_id=Some(sel_id);
        let Some(ent)=self.doc.entities.iter().find(|e|e.id==sel_id).cloned()else{self.sim_error("目标构件已不存在");return;};
        let req=match self.sim_state.parse_request(sel_id){Ok(r)=>r,Err(e)=>{self.sim_error(e);return;}};
        let Some(mat)=ent.property_id.as_ref().and_then(|id|self.doc.property_library.get(id)).cloned()else{self.sim_error("请先在04属性绑定有效材料");return;};
        let support=match self.sim_state.fixture{FixtureKind::FixedGeometry=>eng_sim::Support::FixedEnds,FixtureKind::FixedHinge=>eng_sim::Support::Cantilever,FixtureKind::RollerSlider=>eng_sim::Support::Simple};
        let n=match self.sim_state.mesh{MeshDensity::Coarse=>4,MeshDensity::Standard=>10,MeshDensity::FineCurvature=>40};
        let mut res=match eng_sim::run_case(&ent,&self.doc.property_library,&req,support,self.sim_state.gravity_enabled,n){Ok(r)=>r,Err(e)=>{self.sim_error(e);return;}};
        let case_id=Uuid::new_v4();
        let slot_id=self.active_slot();let slot_run=slot_id.map(|id|self.sim_state.history.iter().filter(|c|c.slot_id==Some(id)).count() as u32+1);
        if res.plate.is_some(){res.deck_filename=format!("plate-r{}-{}-calculation.json",self.doc.revision,case_id);}else if slot_id.is_some(){res.deck_filename=format!("beam-r{}-{}-UNEXECUTED.inp",self.doc.revision,case_id);}
        self.sim_state.probe_idx=res.contour_samples.len()/2;
        let digest=Self::sim_input_digest(&ent,&mat,&req,self.sim_state.fixture,self.sim_state.mesh,self.sim_state.gravity_enabled);
        let result_digest=eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(&res).unwrap()).unwrap());
        let case=Case{id:case_id,slot_id,slot_run,material:mat,dims:ent.dims,created:Utc::now(),version:env!("CARGO_PKG_VERSION").into(),revision:self.doc.revision,
            request:req,fixture:self.sim_state.fixture,mesh:self.sim_state.mesh,gravity:self.sim_state.gravity_enabled,result:res.clone(),source_digest:Some(digest),source_entity:Some(ent),result_digest:Some(result_digest)};
        let Ok(value)=serde_json::to_value(&case)else{self.sim_error("算例存档失败");return;};
        self.doc.simulation_cases.insert(0,value);self.doc.updated_at=Utc::now();self.sim_state.history.insert(0,case);self.record_book_run(case_id);self.sync_working_book();
        self.notify(format!("解析筛查完成：{} {}；非有限元求解或工程认证",res.primary_value,res.primary_unit),!res.passed);
        self.sim_result=Some(res);self.drawer_open=true;self.drawer_mode=DrawerMode::Sim;
        self.vp.show_fea_mesh=false;
    }

    pub(super) fn sim_ribbon(&mut self, ui: &mut Ui) {
        if sw_ribbon_btn(ui,SwIcon::SimMesh,"FreeCAD FEM真实有限元",self.sim_state.fem_view).clicked(){self.begin_fem();}
        if sw_ribbon_btn(ui,SwIcon::TreeFolder,"FEM冻结历史",false).clicked(){if self.fem_pending(){self.notify("请先确认或取消FEM候选",true);}else{self.sim_state.fem_view=true;self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;}}
        if self.sim_state.fem_view{if sw_ribbon_btn(ui,SwIcon::TreePart,"解析算例空间",false).clicked(){if self.fem_pending(){self.notify("请先确认或取消FEM候选",true);}else{self.sim_state.fem_view=false;}}return;}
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
                    RichText::new(crate::localize::tr(ui.ctx(),"解析仿真算例类型"))
                        .strong()
                        .size(11.0)
                        .color(SW_BLUE),
                );
                ui.separator();
                if ui.button(crate::localize::tr(ui.ctx(),"1. 物理 — 静应力算例 (Static)")).clicked() {
                    self.new_sim_case(SimulationDomain::PhysicalStructural);
                }
                if ui.button(crate::localize::tr(ui.ctx(),"2. 物理 — 热力算例 (Thermal)")).clicked() {
                    self.new_sim_case(SimulationDomain::PhysicalThermal);
                }
                if ui.button(crate::localize::tr(ui.ctx(),"3. 化学 — 均匀减薄筛查")).clicked() {
                    self.new_sim_case(SimulationDomain::ChemicalCorrosion);
                }
                if ui.button(crate::localize::tr(ui.ctx(),"4. 电磁 — 材料内部吸收")).clicked() {
                    self.new_sim_case(SimulationDomain::ElectromagneticEmc);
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
                        .selectable_label(self.sim_state.fixture == f, crate::localize::tr(ui.ctx(),f.label()))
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
                if ui.button(crate::localize::tr(ui.ctx(),"示例均布压强 8.5 kN/m²（非设计值）")).clicked() {
                    if !self.prepare_sim_domain(SimulationDomain::PhysicalStructural){return;}
                    self.sim_state.structural_load_kind=StructuralLoadKind::PressureKnm2;
                    self.sim_state.load_input = "8.5".into();
                    self.left_pane_visible = true;
                    self.left_tab = LeftTab::PropertyMgr;
                    self.notify("外部载荷: 已设置 8.5 kN/m² 均布活载", false);
                }
                if ui.button(crate::localize::tr(ui.ctx(),"示例均布压强 18.0 kN/m²（非设计值）")).clicked() {
                    if !self.prepare_sim_domain(SimulationDomain::PhysicalStructural){return;}
                    self.sim_state.structural_load_kind=StructuralLoadKind::PressureKnm2;
                    self.sim_state.load_input = "18.0".into();
                    self.left_pane_visible = true;
                    self.left_tab = LeftTab::PropertyMgr;
                    self.notify("外部载荷: 已设置 18.0 kN/m² 重载工况", false);
                }
                if ui.button(crate::localize::tr(ui.ctx(),"切换重力加速度 g=9.81 m/s²")).clicked() {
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
                if ui.button(crate::localize::tr(ui.ctx(),"温度边界设置（Thermal）")).clicked() {
                    if !self.prepare_sim_domain(SimulationDomain::PhysicalThermal){return;}
                    if self.sim_state.book.is_none(){self.sim_state.load_input.clear();self.sim_state.secondary_input.clear();}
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
                        .selectable_label(self.sim_state.mesh == m, crate::localize::tr(ui.ctx(),m.label()))
                        .clicked()
                    {
                        self.sim_state.mesh = m;
                        self.vp.show_fea_mesh = false;
                        self.notify(format!("已切换解析结果采样密度: {}", m.label()), false);
                    }
                }
                ui.separator();
                if ui.button(crate::localize::tr(ui.ctx(),"隐藏示意网格")).clicked() {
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
            "电磁:吸收",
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
                    let (p,m,u)=sim.plate.as_ref().map(|t|(t.position_label.as_str(),t.sample_metric.as_str(),t.sample_unit.as_str())).unwrap_or(("x/L",sim.primary_metric_name.as_str(),sim.primary_unit.as_str()));
                    self.notify(format!("探针 {p}={}: {m} = {} {u}",sample.normalized_pos.round_dp(4),sample.value),false);
                }
            } else {
                self.notify("请先运行静力/热传/化学/电磁任一算例后再探测", true);
            }
        }
        if sw_ribbon_btn(ui, SwIcon::ExportArrow, "导出计算/Deck", false).clicked() {
            self.export_solver();
        }
        if sw_ribbon_btn(ui, SwIcon::ClearX, "清除结果", false).clicked() {
            self.clear_current_analysis();
        }
    }

    pub(super) fn sim_panel(&mut self, ui: &mut Ui) {
        if self.sim_state.fem_view{self.fem_panel(ui);return;}
        let mut page=self.sidebar.pages[4];
        let nodes=[crate::compact_ui::TreeEntry::new(0,"目标与类型",SwIcon::TreePart),crate::compact_ui::TreeEntry::new(1,"边界与荷载",SwIcon::RuleBolt),crate::compact_ui::TreeEntry::new(2,"结果",SwIcon::ProbeSensor),crate::compact_ui::TreeEntry::new(3,"算例历史",SwIcon::TreeFolder),crate::compact_ui::TreeEntry::new(4,"算例册",SwIcon::TreeFolder)];
        crate::compact_ui::tree(ui,"仿真",&nodes,&mut page);self.sidebar.pages[4]=page;ui.separator();

        Frame::none()
            .fill(Color32::from_rgb(233, 240, 250))
            .inner_margin(Margin::symmetric(6.0, 4.0))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if crate::icons::action_button(ui,SwIcon::Play,"▶ 运行算例",true,false)
                        .clicked()
                    {
                        let d = self.sim_state.domain;
                        self.sim_run_with_state(d);self.sidebar.pages[4]=2;page=2;
                    }
                    if crate::icons::action_button(ui,SwIcon::ClearX,"× 清除",true,false).clicked() {
                        self.clear_current_analysis();
                    }
                    ui.label(RichText::new(crate::localize::tr(ui.ctx(),"Simulation 算例")).strong().size(11.5));
                });
            });
        ui.add_space(4.0);

        let sel_name = self
            .analysis_target()
            .and_then(|id| self.doc.entities.iter().find(|e| e.id == id))
            .map(|e| e.name.clone())
            .unwrap_or_else(|| crate::localize::tr(ui.ctx(),"未选中构件").into());

        if let Some(e)=self.sim_state.book.as_ref().and_then(|b|b.active()){ui.small(format!("{} · {}",e.name,sel_name));}
        if page==0{
        Self::group_box(ui, crate::localize::tr(ui.ctx(),"1. 算例类型与目标构件"), |ui| {
            ui.label(
                RichText::new(crate::localize::tr_message(ui.ctx(),format!("目标构件: {sel_name}")))
                    .strong()
                    .size(10.5),
            );
            if let Some(e)=self.analysis_target().and_then(|id|self.doc.entities.iter().find(|e|e.id==id)){
                let d=e.dims;
                if [d.length,d.width,d.height].iter().all(|v|v.as_nm()>0&&v.as_nm()<=100_000_000_000){
                    ui.small(crate::localize::tr_message(ui.ctx(),format!("模型外形 {} × {} × {} mm（截面须经轮廓校验）",d.length.to_decimal_mm(),d.width.to_decimal_mm(),d.height.to_decimal_mm())));
                }else{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"模型尺寸超出本解析范围"));}
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
                for d in [
                    SimulationDomain::PhysicalStructural,
                    SimulationDomain::PhysicalThermal,
                    SimulationDomain::ChemicalCorrosion,
                    SimulationDomain::ElectromagneticEmc,
                ] {
                    let (key,icon)=match d{
                        SimulationDomain::PhysicalStructural=>("物理:静力",SwIcon::FeaStress),
                        SimulationDomain::PhysicalThermal=>("物理:热传",SwIcon::FeaThermal),
                        SimulationDomain::ChemicalCorrosion=>("化学:腐蚀",SwIcon::FeaChem),
                        SimulationDomain::ElectromagneticEmc=>("电磁:吸收",SwIcon::FeaEmc),
                    };
                    if crate::icons::action_button_target(ui,icon,key,"",crate::localize::tr(ui.ctx(),SimState::domain_label(d)),true,self.sim_state.domain==d).clicked(){
                        self.prepare_sim_domain(d);
                    }
                }
            });
        });
        }

        if page==1{
        Self::group_box(ui, crate::localize::tr(ui.ctx(),"2. 解析估算 · 边界与采样"), |ui| {
            ui.small(crate::localize::tr(ui.ctx(),"解析筛查 · 非有限元")).on_hover_text(crate::localize::tr(ui.ctx(),"适用范围见指南"));

            if self.sim_state.domain == SimulationDomain::PhysicalStructural {
                egui::ComboBox::from_id_salt("sim_fixture_cb")
                    .width(235.0)
                    .selected_text(crate::localize::tr(ui.ctx(),self.sim_state.fixture.label()))
                    .show_ui(ui, |ui| {
                        for f in FixtureKind::ALL {
                            ui.selectable_value(&mut self.sim_state.fixture, f, crate::localize::tr(ui.ctx(),f.label()));
                        }
                    });
            }
            if self.sim_state.domain==SimulationDomain::PhysicalStructural{
                ui.horizontal(|ui|{
                    let old=self.sim_state.structural_load_kind;
                    ui.selectable_value(&mut self.sim_state.structural_load_kind,StructuralLoadKind::PressureKnm2,crate::localize::tr(ui.ctx(),"面荷载 kN/m²"));
                    ui.selectable_value(&mut self.sim_state.structural_load_kind,StructuralLoadKind::LineKnm,crate::localize::tr(ui.ctx(),"线荷载 kN/m"));
                    if old!=self.sim_state.structural_load_kind{self.sim_state.load_input.clear();}
                });
            }
            if self.sim_state.domain!=SimulationDomain::PhysicalStructural{
                ui.label(crate::localize::tr(ui.ctx(),"板体法向：A为负侧，B为正侧（按模型轴）"));
                ui.horizontal(|ui|{
                    for (axis,label) in [(PlateAxis::X,"X 长度"),(PlateAxis::Y,"Y 宽度"),(PlateAxis::Z,"Z 高度")]{ui.selectable_value(&mut self.sim_state.plate_axis,Some(axis),crate::localize::tr(ui.ctx(),label));}
                });
                match self.sim_state.domain{
                    SimulationDomain::PhysicalThermal=>ui.small(crate::localize::tr(ui.ctx(),"稳态单层导热；两侧热阻=0为固定表面温度，正值为介质与表面间热阻。")),
                    SimulationDomain::ChemicalCorrosion=>ui.small(crate::localize::tr(ui.ctx(),"仅钢板恒定均匀减薄；pH仅兼容性筛查，速率须独立给定。")),
                    _=>ui.small(crate::localize::tr(ui.ctx(),"仅良导体内吸收衰减；不等于设备/建筑屏蔽效能或EMC合规。")),
                };
            }
            let (mut l_lbl,s_lbl)=SimState::param_labels(self.sim_state.domain);
            if self.sim_state.domain==SimulationDomain::PhysicalStructural&&self.sim_state.structural_load_kind==StructuralLoadKind::LineKnm{l_lbl="均布线载 (kN/m):";}
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::localize::tr(ui.ctx(),l_lbl)).size(10.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.sim_state.load_input)
                            .desired_width(95.0),
                    );
                });
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::localize::tr(ui.ctx(),s_lbl)).size(10.5));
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
                    crate::localize::tr(ui.ctx(),"启用自重重力场 (g = 9.81 m/s²)"),
                );
            }
            match self.sim_state.domain{
                SimulationDomain::PhysicalThermal=>{
                    Self::prop_sim_row(ui,"A侧面热阻 (m²K/W)",&mut self.sim_state.plate_first);
                    Self::prop_sim_row(ui,"B侧面热阻 (m²K/W)",&mut self.sim_state.plate_second);
                    Self::prop_sim_row(ui,"绝对热流限值 (W/m²)",&mut self.sim_state.plate_limit);
                }
                SimulationDomain::ChemicalCorrosion=>{
                    Self::prop_sim_row(ui,"单面减薄率 (mm/年)",&mut self.sim_state.plate_first);
                    ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"同速暴露面"));ui.selectable_value(&mut self.sim_state.corrosion_faces,1,crate::localize::tr(ui.ctx(),"单面"));ui.selectable_value(&mut self.sim_state.corrosion_faces,2,crate::localize::tr(ui.ctx(),"双面"));});
                    Self::prop_sim_row(ui,"最小残余厚度 (mm)",&mut self.sim_state.plate_limit);
                }
                _=>{},
            }
            if self.sim_state.domain!=SimulationDomain::PhysicalStructural{
                ui.label(crate::localize::tr(ui.ctx(),"材料与边界适用依据（实测/资料，或明确假设）"));
                ui.add(egui::TextEdit::multiline(&mut self.sim_state.plate_basis).desired_rows(2).desired_width(f32::INFINITY));
            }
            egui::ComboBox::from_id_salt("sim_mesh_cb")
                .width(235.0)
                .selected_text(crate::localize::tr(ui.ctx(),self.sim_state.mesh.label()))
                .show_ui(ui, |ui| {
                    for m in MeshDensity::ALL {
                        ui.selectable_value(&mut self.sim_state.mesh, m, crate::localize::tr(ui.ctx(),m.label()));
                    }
                });
            ui.checkbox(
                &mut self.vp.show_fea_mesh,
                crate::localize::tr(ui.ctx(),"显示视口示意网格（非有限元求解）"),
            );
        });
        }

        if page==4{self.casebook_panel(ui);}
        self.invalidate_case();
        if let Some(error)=&self.sim_state.error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),error));}
        let (aggregate,_)=self.analysis_evidence();
        let status=if self.sim_state.book.is_some(){match self.current_sim_case(){Ok(c) if c.result.passed=>"PASS",Ok(_)=>"REVIEW",Err(_)=>"REVIEW"}}else{aggregate};
        if self.sim_state.book.is_some(){ui.colored_label(if aggregate=="PASS"{SW_OK}else{SW_ERR},crate::localize::tr(ui.ctx(),if aggregate=="PASS"{"全册当前解析筛查通过（非认证）"}else{"全册存在未运行、未通过或过期算例"}));}
        let label=match status{"PASS"=>"当前算例有效：筛查通过（非认证）","NOT_CHECKED"=>"尚未运行当前算例","REVIEW" if self.sim_result.is_some()=>"当前算例超出筛查限值",_=>"未取得有效当前证据；历史保留，请重新运行"};
        ui.colored_label(if status=="PASS"{SW_OK}else{SW_ERR},crate::localize::tr(ui.ctx(),label));
        if page==2&&self.sim_result.is_none(){ui.small(crate::localize::tr(ui.ctx(),"暂无有效算例结果"));}
        if let Some(sim) = self.sim_result.clone() {
            if page==2{
            Self::group_box(ui, crate::localize::tr(ui.ctx(),"3. 解析筛查结果与站位探针"), |ui| {
                let status_col = if sim.passed { SW_OK } else { SW_ERR };
                let status_txt=if sim.structural.as_ref().is_some_and(|t|!t.small_deflection||!t.response_elastic){"× 超出线弹性/小变形适用域"}else if sim.passed{"输入筛查限值内（不是认证）"}else{"× 超出筛查限值"};
                ui.label(
                    RichText::new(crate::localize::tr(ui.ctx(),status_txt))
                        .strong()
                        .color(status_col),
                );
                ui.label(
                    RichText::new(crate::localize::tr_message(ui.ctx(),format!(
                        "{}: {} {} (输入{} {})",
                        crate::localize::tr_message(ui.ctx(),&sim.primary_metric_name),
                        sim.primary_value,
                        sim.primary_unit,
                        crate::localize::tr(ui.ctx(),if sim.domain==SimulationDomain::ElectromagneticEmc{"下限"}else{"上限"}),
                        sim.allowable_limit
                    )))
                    .monospace()
                    .size(10.5),
                );
                ui.label(
                    RichText::new(format!(
                        "{}: {} {}",
                        crate::localize::tr_message(ui.ctx(),&sim.secondary_metric_name), sim.secondary_value, sim.secondary_unit
                    ))
                    .monospace()
                    .size(10.5)
                    .color(SW_MUTED),
                );
                if let Some(t)=&sim.structural{
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("截面 b={} m, h={} m, L={} m",t.width_m,t.depth_m,t.length_m)));
                    ui.label(format!("A={} m² · I={} m⁴ · W={} m³",t.area_m2,t.second_moment_m4.round_dp(12),t.section_modulus_m3.round_dp(12)));
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("材料 {} · E={} MPa · fy={} MPa",t.material_id,t.youngs_mpa,t.yield_mpa)));
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("密度 {} kg/m³",t.density_kg_m3)));
                    ui.small(crate::localize::tr_message(ui.ctx(),format!("来源：{}（未独立核证）",t.material_source)));
                    if let Ok(c)=self.current_sim_case(){if let Some(sha)=&c.source_digest{ui.small(crate::localize::tr_message(ui.ctx(),format!("来源 R{} · 输入 SHA-256 {}…",c.revision,sha.chars().take(12).collect::<String>().as_str())));}}
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("外载 {} + 自重 {} = {} N/m",t.applied_line_n_m.round_dp(3),t.self_weight_n_m.round_dp(3),t.total_line_n_m.round_dp(3))));
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("集中力 {} N · x={}m",t.point_load_n,t.point_x_m)));
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("支反力 左 {} / 右 {} N",t.vertical_reaction_left_n.round_dp(3),t.vertical_reaction_right_n.round_dp(3))));
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("最大弯矩 {} N·m · 剪力 {} N",t.peak_abs_moment_nm.round_dp(3),t.peak_shear_n.round_dp(3))));
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("峰值剪应力 {} / {} MPa",t.peak_shear_mpa.round_dp(4),t.allowable_shear_mpa.round_dp(4))));
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("弯曲筛查系数 {} / 剪切 {}",t.bending_factor.map(|v|v.round_dp(3).to_string()).unwrap_or("无荷载 N/A".into()),t.shear_factor.map(|v|v.round_dp(3).to_string()).unwrap_or("无荷载 N/A".into()))));
                    ui.collapsing(crate::localize::tr(ui.ctx(),"计算模型及边界"),|ui|{for a in &t.assumptions{ui.small(crate::localize::tr_message(ui.ctx(),a));}});
                    beam_plots(ui,t);
                }else if let Some(t)=&sim.plate{plate_result_ui(ui,t);plate_plot(ui,t,&sim.contour_samples);if let Ok(c)=self.current_sim_case(){if let Some(sha)=&c.source_digest{ui.small(crate::localize::tr_message(ui.ctx(),format!("来源 R{} · 输入 SHA-256 {}…",c.revision,sha.chars().take(12).collect::<String>().as_str())));}}}else{ui.small(crate::localize::tr(ui.ctx(),"旧版估算（非本阶段验证方法）"));}
                if !sim.contour_samples.is_empty() {
                    ui.separator();
                    let max_idx = sim.contour_samples.len().saturating_sub(1);
                    self.sim_state.probe_idx = self.sim_state.probe_idx.min(max_idx);
                    ui.add(
                        egui::Slider::new(&mut self.sim_state.probe_idx, 0..=max_idx)
                            .text(crate::localize::tr(ui.ctx(),"探针位置 (站位)")),
                    );
                    if let Some(s) = sim.contour_samples.get(self.sim_state.probe_idx) {
                        if let Some(t)=sim.structural.as_ref().and_then(|t|t.stations.get(self.sim_state.probe_idx)){ui.small(crate::localize::tr_message(ui.ctx(),format!("x={}m · M={} N·m · 位移={} mm",t.x_m.round_dp(4),t.signed_moment_nm.round_dp(4),t.downward_deflection_mm.round_dp(4))));}
                        let (p,m,u)=sim.plate.as_ref().map(|t|(t.position_label.as_str(),t.sample_metric.as_str(),t.sample_unit.as_str())).unwrap_or(("x/L",sim.primary_metric_name.as_str(),sim.primary_unit.as_str()));
                        ui.label(RichText::new(format!("{}={} → {} {} {u}",crate::localize::tr_message(ui.ctx(),p),s.normalized_pos.round_dp(4),crate::localize::tr_message(ui.ctx(),m),s.value)).monospace().size(10.5).color(SW_BLUE));
                    }
                }
                ui.horizontal(|ui| {
                    if crate::icons::action_button(ui,SwIcon::ExportArrow,if sim.plate.is_some(){"导出解析计算明细"}else{"导出未验证Deck"},true,false).clicked(){self.export_solver();}
                    if crate::icons::action_button(ui,crate::icons::SwIcon::SaveDisk,"导出完整计算记录 JSON",true,false).clicked(){self.export_current_case();}

                });
            });
            }
        }

        if !self.sim_state.history.is_empty() {
            if page==3{
            Self::group_box(ui, crate::localize::tr(ui.ctx(),"4. 算例历史对比"), |ui| {
                ui.small(crate::localize::tr(ui.ctx(),"最多32份 · 复算用当前输入"));
                let hist = self.sim_state.history.clone();
                for case in &hist {
                    let item = &case.result;
                    let badge = if item.passed { "✓" } else { "×" };
                    let label = format!(
                        "{badge} {} · {} = {} {} (SF={})",
                        crate::localize::tr(ui.ctx(),SimState::domain_label(item.domain)),
                        item.entity_name.chars().take(12).collect::<String>(),
                        item.primary_value,
                        item.primary_unit,
                        if item.plate.is_some()||item.structural.as_ref().is_some_and(|t|t.bending_factor.is_none()&&t.shear_factor.is_none()){"N/A".into()}else{item.safety_factor.to_string()}
                    );
                    if ui
                        .selectable_label(
                            false,
                            RichText::new(format!("R{} · {}{label} · {}", case.revision,crate::localize::tr(ui.ctx(),if case.legacy()||(item.domain!=SimulationDomain::PhysicalStructural&&item.plate.is_none()){"旧版历史估算 · "}else if !case.verified(){"档案摘要异常 · "}else{""}),crate::localize::tr(ui.ctx(),"复算")))
                                .size(10.0),
                        )
                        .clicked()
                    {
                        self.repeat_case(case);
                    }
                    ui.horizontal_wrapped(|ui| {
                        if crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"算例 JSON",case.legacy()||case.verified(),false).clicked() {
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
                            .filter(|s| s.entity_id == item.entity_id && s.domain == item.domain && s.solver_backend==item.solver_backend && s.primary_unit==item.primary_unit)
                        {
                            ui.label(crate::localize::tr_message(ui.ctx(),format!(
                                "当前 − 历史（可能不同输入）= {} {}",
                                current.primary_value - item.primary_value,
                                item.primary_unit
                            )));
                        }
                    });
                }
            });
            }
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
        assert!(st.parse_request(Uuid::new_v4()).is_err());
        st.plate_axis=Some(PlateAxis::Z);st.plate_basis="合成".into();st.load_input="100".into();st.secondary_input="60".into();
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
    #[serde(default,skip_serializing_if="Option::is_none")] slot_id:Option<Uuid>,
    #[serde(default,skip_serializing_if="Option::is_none")] slot_run:Option<u32>,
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
    // A single read-only gate is shared by workflow, audit, delivery and display.
    // Revalidate even between UI frames; an old result cannot be evidence merely
    // because it is still visible in memory.
    fn current_sim_case(&self)->Result<&Case,&'static str>{
        let result=self.sim_result.as_ref().ok_or("当前算例未运行或已清除")?;
        let s=&self.sim_state;
        if let Some(e)=s.book.as_ref().and_then(|b|b.active()){
            let c=self.verified_book_case(e)?;
            let digest=eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(result).unwrap()).unwrap());
            if c.result_digest.as_ref()!=Some(&digest){return Err("当前结果与冻结算例不一致");}
            return Ok(c);
        }
        let c=s.history.first().ok_or("当前算例没有可核验的冻结记录")?;
        if !c.verified()||self.doc.simulation_cases.first()!=serde_json::to_value(c).ok().as_ref(){
            return Err("当前算例冻结记录完整性异常");
        }
        let result_digest=eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(result).unwrap()).unwrap());
        if c.result_digest.as_ref()!=Some(&result_digest){return Err("当前结果与冻结算例不一致");}
        if c.revision!=self.doc.revision||Some(c.request.entity_id)!=self.selected_id||c.fixture!=s.fixture||c.gravity!=s.gravity_enabled||c.mesh!=s.mesh{
            return Err("当前算例来源/边界已变；须重新运行");
        }
        let r=s.parse_request(c.request.entity_id).map_err(|_|"当前算例输入无效；须重新运行")?;
        if r!=c.request{return Err("当前算例输入已变；须重新运行");}
        let e=self.doc.entities.iter().find(|e|e.id==c.request.entity_id).ok_or("当前算例目标不存在")?;
        let m=e.property_id.as_ref().and_then(|id|self.doc.property_library.get(id)).ok_or("当前算例材料未绑定")?;
        if c.source_digest.as_ref()!=Some(&Self::sim_input_digest(e,m,&r,s.fixture,s.mesh,s.gravity_enabled)){
            return Err("当前算例模型/材料已变；须重新运行");
        }
        if self.cad_active(){return Err("存在未确认模型/草图；当前算例不可完成");}
        if self.doc.model_features.iter().any(|f|f.applied&&f.review_reason.is_some()){return Err("当前算例模型/材料已变；须重新运行");}
        Ok(c)
    }
    pub(super) fn analysis_completion_check(&self)->Result<(),String>{
        if self.fem_pending()||!self.doc.fem_records.is_empty(){return if self.analysis_evidence().0=="PASS"{Ok(())}else{Err("当前FEM/解析算例未核验、过期或超限；不能标记完成".into())};}
        if let Some((status,_))=self.book_evidence(){return if status=="PASS"{Ok(())}else{Err("全册存在未运行、未通过或过期算例，不能标记完成".into())};}
        let c=self.current_sim_case()?;
        if !c.result.passed{return Err("当前算例超出筛查限值；不能标记完成".into());}
        Ok(())
    }
    fn analytical_evidence(&self)->(&'static str,serde_json::Value){
        if let Some(book)=self.book_evidence(){return book;}
        let scope="Only current selected supported analytical case; not certification or FEM";
        match self.current_sim_case(){
            Ok(c)=>(if c.result.passed{"PASS"}else{"REVIEW"},serde_json::json!({"state":if c.result.passed{"CURRENT_PASS"}else{"CURRENT_FAIL"},"case_id":c.id,"entity_id":c.request.entity_id,"revision":c.revision,"source_sha256":c.source_digest,"result_sha256":c.result_digest,"passed":c.result.passed,"domain":c.request.domain,"scope":scope})),
            Err(reason)=>{
                let s=&self.sim_state;let d=SimState::default();
                let configured=s.domain!=d.domain||s.fixture!=d.fixture||s.mesh!=d.mesh||s.gravity_enabled!=d.gravity_enabled||s.load_input!=d.load_input||s.secondary_input!=d.secondary_input||s.structural_load_kind!=d.structural_load_kind||s.point_input!=d.point_input||s.screen_factor_input!=d.screen_factor_input||s.plate_axis!=d.plate_axis||s.plate_basis!=d.plate_basis||s.plate_first!=d.plate_first||s.plate_second!=d.plate_second||s.plate_limit!=d.plate_limit||s.corrosion_faces!=d.corrosion_faces;
                let relevant=configured||self.sim_result.is_some()||s.error.is_some()||!self.doc.simulation_cases.is_empty()||self.doc.workflow.steps[4]==eng_bundle::StepStatus::Done||self.doc.workflow.needs_review[4];
                (if relevant{"REVIEW"}else{"NOT_CHECKED"},serde_json::json!({"state":if relevant{"NOT_CURRENT"}else{"NOT_CHECKED"},"reason":reason,"historical_cases":self.doc.simulation_cases.len(),"passed":null,"scope":scope}))
            }
        }
    }
    pub(super) fn analysis_evidence(&self)->(&'static str,serde_json::Value){
        if self.doc.fem_records.is_empty()&&!self.fem_pending(){return self.analytical_evidence();}
        let (f,fe)=self.fem_evidence();
        let s=&self.sim_state;let d=SimState::default();let analytic=s.book.is_some()||self.sim_result.is_some()||!self.doc.simulation_cases.is_empty()||s.error.is_some()||s.domain!=d.domain||s.fixture!=d.fixture||s.mesh!=d.mesh||s.gravity_enabled!=d.gravity_enabled||s.load_input!=d.load_input||s.secondary_input!=d.secondary_input||s.structural_load_kind!=d.structural_load_kind||s.point_input!=d.point_input||s.screen_factor_input!=d.screen_factor_input||s.plate_axis!=d.plate_axis||s.plate_basis!=d.plate_basis||s.plate_first!=d.plate_first||s.plate_second!=d.plate_second||s.plate_limit!=d.plate_limit||s.corrosion_faces!=d.corrosion_faces;
        let (a,ae)=if analytic{self.analytical_evidence()}else{("NOT_CHECKED",serde_json::json!({"state":"NOT_CHECKED","reason":"No analytical case configured"}))};
        let status=if a=="REVIEW"||f=="REVIEW"{"REVIEW"}else if a=="PASS"||f=="PASS"{"PASS"}else{"NOT_CHECKED"};
        (status,serde_json::json!({"scope":"Current explicitly scoped analytical or actual FEM displacement and optional elemental stress screening; not engineering certification","analytical_status":a,"analytical":ae,"fem_status":f,"fem":fe}))
    }
    pub(super) fn mark_analysis_review(&mut self){
        for i in [4,9]{
            if self.doc.workflow.steps[i]==eng_bundle::StepStatus::Done{
                self.doc.workflow.steps[i]=eng_bundle::StepStatus::Pending;
                self.doc.workflow.needs_review[i]=true;
            }
        }
    }
    fn clear_current_analysis(&mut self){
        if self.sim_result.is_some()||!self.doc.simulation_cases.is_empty()||self.sim_state.book.is_some(){self.mark_analysis_review();}
        self.retire_active_run();self.sim_result=None;self.sim_state.error=None;self.vp.show_fea_mesh=false;self.sync_working_book();
    }
    pub(super) fn invalidate_case(&mut self) {
        self.sync_working_book();
        if self.current_sim_case().is_ok()&&self.sim_state.book.is_none()&&self.doc.fem_records.is_empty()&&!self.fem_pending(){return;}
        if self.current_sim_case().is_err()&&self.sim_result.is_some(){
            self.sim_result=None;self.sim_state.error=Some("输入或模型/材料来源已变化；旧结果不再作为当前结果，历史保留".into());
            self.vp.show_fea_mesh=false;self.sync_working_book();
        }
        if !self.fem_pending()&&self.analysis_evidence().0=="REVIEW"{self.doc.workflow.needs_review[4]=true;self.mark_analysis_review();}
    }
    pub(super) fn export_current_case(&mut self){
        self.invalidate_case();
        if self.sim_result.is_none(){self.notify("没有有效当前算例；请重新运行",true);return;}
        if let Ok(c)=self.current_sim_case(){let name=format!("case-r{}-{}.json",c.revision,c.id);match serde_json::to_vec_pretty(c){Ok(bytes)=>self.save_export_file(&name,&bytes),Err(e)=>self.notify(e.to_string(),true)}}
    }
    fn prop_sim_row(ui:&mut Ui,label:&str,value:&mut String){
        ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),label));ui.add(egui::TextEdit::singleline(value).desired_width(90.));});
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
        if self.sim_state.book.is_some()&&!self.create_working_case(c.request.domain){return;}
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
        s.plate_axis=None;s.plate_basis.clear();s.plate_first.clear();s.plate_second.clear();s.plate_limit.clear();s.corrosion_faces=1;
        if let Some(p)=&c.request.plate{
            s.plate_axis=Some(p.axis);s.plate_basis=p.basis.clone();
            match &p.boundary{
                PlateBoundary::Thermal{resistance_a_m2k_w,resistance_b_m2k_w,max_abs_flux_w_m2}=>{s.plate_first=resistance_a_m2k_w.to_string();s.plate_second=resistance_b_m2k_w.to_string();s.plate_limit=max_abs_flux_w_m2.to_string();}
                PlateBoundary::Corrosion{rate_per_face_mm_year,faces,min_residual_mm}=>{s.plate_first=rate_per_face_mm_year.to_string();s.corrosion_faces=*faces;s.plate_limit=min_residual_mm.to_string();}
                PlateBoundary::Emc=>{},
            }
        }
        if c.request.domain!=SimulationDomain::PhysicalStructural&&c.request.plate.is_none(){self.sim_error("旧版未明确板体与边界，已保留原始算例；请补充输入后运行");return;}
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
    let mut st=SimState::default();st.set_domain(SimulationDomain::ChemicalCorrosion);
    st.load_input="14.01".into();st.secondary_input="30".into();
    assert!(st.parse_request(Uuid::new_v4()).is_err());
    let mut a=EngCraftDesktopApp::initial();a.selected_id=Some(a.doc.entities[0].id);
    a.doc.entities[0].property_id=None;
    a.sim_state.load_input="10".into();
    a.sim_run_with_state(SimulationDomain::PhysicalStructural);
    assert!(a.sim_result.is_none());
}

fn plate_result_ui(ui:&mut Ui,t:&PlateTrace){
    ui.label(crate::localize::tr_message(ui.ctx(),format!("法向 {:?} · 厚度 {} mm · 面积 {} m²",t.request.axis,t.thickness_m*dec!(1000),t.face_area_m2)));
    ui.small(crate::localize::tr_message(ui.ctx(),format!("材料 {} · {}（未独立核证）",t.material_id,t.material_source)));
    ui.small(crate::localize::tr_message(ui.ctx(),format!("工况依据：{}",t.request.basis)));
    match &t.detail{
        PlateDetail::Thermal{k_w_mk,ambient_a_c,ambient_b_c,material_r_m2k_w,total_r_m2k_w,u_w_m2k,surface_a_c,surface_b_c,signed_flux_w_m2,signed_heat_w}=>{
            ui.label(crate::localize::tr_message(ui.ctx(),format!("k={} W/(m·K) · R板={} m²K/W",k_w_mk,material_r_m2k_w.round_dp(6))));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("R总={} m²K/W · U路径={} W/(m²K)",total_r_m2k_w.round_dp(6),u_w_m2k.round_dp(6))));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("A介质 {}°C → A表面 {}°C",ambient_a_c,surface_a_c.round_dp(6))));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("B表面 {}°C → B介质 {}°C",surface_b_c.round_dp(6),ambient_b_c)));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("有符号 q={} W/m² · Q={} W",signed_flux_w_m2.round_dp(6),signed_heat_w.round_dp(6))));
        }
        PlateDetail::Corrosion{initial_mm,rate_total_mm_year,years,loss_mm,residual_mm,remaining_years_to_min,penetrated,ph}=>{
            ui.label(crate::localize::tr_message(ui.ctx(),format!("现厚 {} mm · 合计速率 {} mm/年 · pH {}",initial_mm,rate_total_mm_year,ph)));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("{}年后减薄 {} mm · 残厚 {} mm",years,loss_mm.round_dp(6),residual_mm.round_dp(6))));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("达到输入最小残厚：{}年（假定恒定速率）",remaining_years_to_min.round_dp(5))));
            if *penetrated{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"理论外推已达穿透；残厚0，不推断穿透后行为"));}
        }
        PlateDetail::Emc{frequency_mhz,conductivity_s_m,mu_r,epsilon_r,conduction_displacement_ratio,skin_depth_mm,absorption_db}=>{
            ui.label(format!("f={} MHz · σ={} S/m",frequency_mhz,conductivity_s_m));
            ui.label(format!("μr={} · εr={} · σ/(ωε)={}",mu_r,epsilon_r,conduction_displacement_ratio.round_dp(2)));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("δ={} mm · 内部吸收={} dB",skin_depth_mm.round_dp(9),absorption_db.round_dp(6))));
            ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"仅材料内部衰减，不能作为实际屏蔽效能"));
        }
    }
    ui.collapsing(crate::localize::tr(ui.ctx(),"理论依据与排除项"),|ui|for a in &t.assumptions{ui.small(crate::localize::tr_message(ui.ctx(),a));});
}

fn plate_plot(ui:&mut Ui,t:&PlateTrace,samples:&[eng_sim::ContourSample]){
    use rust_decimal::prelude::ToPrimitive as _;
    if samples.len()<2{return;}
    let lo=samples.iter().map(|s|s.value).min().unwrap();let hi=samples.iter().map(|s|s.value).max().unwrap();
    let span=(hi-lo).max(dec!(0.000001));
    ui.small(crate::localize::tr_message(ui.ctx(),format!("{} ({}) · {} 至 {}",crate::localize::tr_message(ui.ctx(),&t.sample_metric),t.sample_unit,lo.round_dp(4),hi.round_dp(4))));
    let (rect,_)=ui.allocate_exact_size(Vec2::new(ui.available_width().max(120.),70.),egui::Sense::hover());let p=ui.painter_at(rect);
    let left=rect.left()+8.;let right=rect.right()-8.;let top=rect.top()+8.;let bottom=rect.bottom()-16.;
    p.line_segment([egui::pos2(left,bottom),egui::pos2(right,bottom)],egui::Stroke::new(1_f32,SW_MUTED));
    p.add(egui::Shape::line(samples.iter().map(|s|egui::pos2(left+(right-left)*s.normalized_pos.to_f32().unwrap_or(0.),if hi==lo{(top+bottom)/2.}else{bottom-(bottom-top)*((s.value-lo)/span).to_f32().unwrap_or(0.)})).collect(),egui::Stroke::new(2_f32,SW_BLUE)));
    p.text(egui::pos2(left,rect.bottom()),egui::Align2::LEFT_BOTTOM,"0",egui::FontId::proportional(10.),SW_MUTED);
    p.text(egui::pos2(right,rect.bottom()),egui::Align2::RIGHT_BOTTOM,format!("1 · {}",crate::localize::tr_message(ui.ctx(),&t.position_label)),egui::FontId::proportional(10.),SW_MUTED);
}


fn beam_plots(ui:&mut Ui,t:&eng_sim::StructuralTrace){
    use rust_decimal::prelude::ToPrimitive as _;
    for (title,vals,color) in [
        ("弯矩图 M(x) · N·m",t.stations.iter().map(|s|s.signed_moment_nm).collect::<Vec<_>>(),SW_BLUE),
        ("挠度图 δ(x) · mm（向下为正）",t.stations.iter().map(|s|s.downward_deflection_mm).collect::<Vec<_>>(),SW_OK)
    ]{
        ui.small(crate::localize::tr(ui.ctx(),title));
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
    pub(super) fn click(a:&mut EngCraftDesktopApp,label:&str){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1400.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.sim_panel(ui));});
        let _=run(a,vec![]);let out=run(a,vec![]);
        let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing control {label}"));
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    pub(super) fn capture(a:&mut EngCraftDesktopApp,name:&str){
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
    fn finding(a:&EngCraftDesktopApp)->serde_json::Value{
        a.audit_payload()["findings"].as_array().unwrap().iter().find(|f|f["code"]=="analysis").unwrap().clone()
    }
    #[test]
    fn r09_actual_workflow_no_run_blocked(){
        let mut a=app();let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        crate::compact_ui_tests::full_click(&mut a,&ctx,"完成并继续  ›");
        assert_ne!(a.doc.workflow.steps[4],eng_bundle::StepStatus::Done);
    }
    #[test]
    fn r09_actual_fresh_audit_checks_live_inputs(){
        let mut a=app();click(&mut a,"▶ 运行算例");
        assert_eq!(finding(&a)["status"],"PASS");
        a.sim_state.load_input="20".into();
        assert_ne!(finding(&a)["status"],"PASS");
    }
    #[test]
    fn r09_actual_workflow_stale_after_clear(){
        let mut a=app();click(&mut a,"▶ 运行算例");let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        crate::compact_ui_tests::full_click(&mut a,&ctx,"完成并继续  ›");
        assert_eq!(a.doc.workflow.steps[4],eng_bundle::StepStatus::Done);
        a.switch_module(ModuleId::Simulation);click(&mut a,"× 清除");
        assert_ne!(a.doc.workflow.steps[4],eng_bundle::StepStatus::Done);
    }
    fn edit_load(a:&mut EngCraftDesktopApp,old:&str,new:&str){
        a.sidebar.pages[4]=1;
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1400.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.sim_panel(ui));});
        let _=run(a,vec![]);let o=run(a,vec![]);
        let title=crate::localize::tr(&ctx,SimState::param_labels(a.sim_state.domain).0);
        let y=o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==title=>Some(t.pos.y+t.galley.size().y*0.5),_=>None}).unwrap();
        let pos=o.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==old&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).min_by(|a,b|(a.y-y).abs().total_cmp(&(b.y-y).abs())).unwrap();
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
        let modifiers=egui::Modifiers{command:true,ctrl:true,..Default::default()};
        let _=run(a,vec![egui::Event::Key{key:egui::Key::A,physical_key:Some(egui::Key::A),pressed:true,repeat:false,modifiers},egui::Event::Text(new.into())]);
        assert_eq!(a.sim_state.load_input,new);
    }
    #[test]
    fn r09_actual_beam_edit_repeat_freeze_and_reopen(){
        use eng_bundle::StepStatus::{Done,Pending};
        let mut a=app();let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        capture(&mut a,"R09_zh_not_run");click(&mut a,"▶ 运行算例");
        assert_eq!(a.sim_result.as_ref().unwrap().primary_value,dec!(6));
        assert_eq!(a.sim_result.as_ref().unwrap().secondary_value,dec!(0.4286));
        let original=a.doc.simulation_cases[0].clone();assert_eq!(finding(&a)["status"],"PASS");
        capture(&mut a,"R09_zh_beam_current");
        crate::compact_ui_tests::full_click(&mut a,&ctx,"完成并继续  ›");assert_eq!(a.doc.workflow.steps[4],Done);
        a.switch_module(ModuleId::Audit);a.sidebar.pages[9]=4;crate::compact_ui_tests::click(&mut a,"生成审计预览");crate::compact_ui_tests::click(&mut a,"冻结审计证据");
        let frozen=a.doc.audit_snapshots[0].clone();
        a.switch_module(ModuleId::Simulation);edit_load(&mut a,"10","20");
        assert_eq!(a.doc.workflow.steps[4],Pending);assert!(a.doc.workflow.needs_review[4]);assert_eq!(finding(&a)["status"],"REVIEW");
        assert!(a.sim_result.is_none());assert_eq!(a.doc.simulation_cases[0],original);assert_eq!(a.doc.audit_snapshots[0],frozen);
        capture(&mut a,"R09_zh_beam_stale");
        a.switch_module(ModuleId::Audit);a.sidebar.pages[9]=4;crate::compact_ui_tests::click(&mut a,"生成审计预览");crate::compact_ui_tests::capture_context(&mut a,&ctx,"R09_zh_audit_review");
        crate::compact_ui_tests::click(&mut a,"冻结审计证据");assert_eq!(a.doc.audit_snapshots.len(),2);
        let fresh=a.doc.audit_snapshots[1]["body"]["payload"]["findings"].as_array().unwrap().iter().find(|f|f["code"]=="analysis").unwrap();
        assert_eq!(fresh["status"],"REVIEW");assert_eq!(a.doc.audit_snapshots[0],frozen);assert!(a.audit_completion_check().is_err());
        a.switch_module(ModuleId::Simulation);a.ui_lang=UiLang::EnUs;capture(&mut a,"R09_en_beam_stale");
        click(&mut a,"▶ Run case");assert_eq!(a.sim_result.as_ref().unwrap().primary_value,dec!(9));assert_eq!(a.sim_result.as_ref().unwrap().secondary_value,dec!(0.6667));
        assert_eq!(finding(&a)["status"],"PASS");assert_eq!(a.doc.simulation_cases[1],original);capture(&mut a,"R09_en_beam_rerun");
        a.ui_lang=UiLang::ZhCn;crate::compact_ui_tests::full_click(&mut a,&ctx,"完成并继续  ›");assert_eq!(a.doc.workflow.steps[4],Done);
        let packed=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,d)=unpack_ecp_bundle(&packed).unwrap();assert_eq!(d.simulation_cases[1],original);assert_eq!(d.audit_snapshots[0],frozen);
        a.replace_document(d);assert_eq!(a.doc.workflow.steps[4],Pending);assert_eq!(finding(&a)["status"],"REVIEW");assert_eq!(a.doc.audit_snapshots[0],frozen);assert_eq!(a.doc.simulation_cases[1],original);
        a.switch_module(ModuleId::Simulation);a.sidebar.pages[4]=3;capture(&mut a,"R09_zh_history_reopened");
    }
    #[test]
    fn r09_actual_source_and_invalid_limit_refusal(){
        let mut a=app();click(&mut a,"▶ 运行算例");let original=a.doc.simulation_cases[0].clone();
        let pid=a.doc.entities[0].property_id.clone().unwrap();let rev=a.doc.revision;
        a.doc.property_library.profiles.get_mut(&pid).unwrap().physical.youngs_modulus_mpa=dec!(200000);
        assert_eq!(a.doc.revision,rev);assert_eq!(finding(&a)["status"],"REVIEW");a.invalidate_case();
        click(&mut a,"▶ 运行算例");assert_eq!(finding(&a)["status"],"PASS");
        a.sim_state.fixture=FixtureKind::FixedHinge;assert_eq!(finding(&a)["status"],"REVIEW");
        click(&mut a,"▶ 运行算例");assert_eq!(a.sim_result.as_ref().unwrap().primary_value,dec!(24));
        a.sim_state.load_input="oops".into();click(&mut a,"▶ 运行算例");assert!(a.sim_result.is_none());assert_eq!(finding(&a)["status"],"REVIEW");
        assert_eq!(a.doc.simulation_cases.last().unwrap(),&original);
        a.sim_state.load_input="100000".into();click(&mut a,"▶ 运行算例");assert!(!a.sim_result.as_ref().unwrap().passed);assert_eq!(finding(&a)["status"],"REVIEW");
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::compact_ui_tests::full_click(&mut a,&ctx,"完成并继续  ›");
        assert_ne!(a.doc.workflow.steps[4],eng_bundle::StepStatus::Done);capture(&mut a,"R09_zh_fail_limit");
    }
    #[test]
    fn analysis_i18n_actual_run_boundary_and_refusal(){
        let mut a=app();a.sidebar.pages[4]=1;
        capture(&mut a,"UI02B_05_zh_boundary");
        let before=serde_json::to_value(&a.doc).unwrap();a.ui_lang=UiLang::EnUs;assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
        capture(&mut a,"UI02B_05_en_boundary");
        click(&mut a,"▶ Run case");
        let result=a.sim_result.as_ref().unwrap();
        assert_eq!(result.primary_value,dec!(6));assert_eq!(result.secondary_value,dec!(0.4286));assert!(result.passed);
        assert!(a.sim_state.history[0].verified());capture(&mut a,"UI02B_05_en_result");
        let stored=a.doc.simulation_cases.clone();a.doc.entities[0].dims.length=FixedLength::from_mm(1000);
        click(&mut a,"▶ Run case");assert!(a.sim_result.is_none());assert_eq!(a.doc.simulation_cases,stored);
        let ctx=egui::Context::default();crate::localize::set_context(&ctx,a.ui_lang);
        assert!(crate::localize::tr_message(&ctx,a.sim_state.error.as_ref().unwrap()).contains("Euler–Bernoulli screening requires"));
        capture(&mut a,"UI02B_05_en_unsupported");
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

#[cfg(test)]
mod plate_acceptance{
    use super::*;
    use super::structural_acceptance::{click,capture};
    fn app()->EngCraftDesktopApp{
        let mut a=EngCraftDesktopApp::blank();
        let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::new_v4();e.name="合成导热板 4×3×0.2m".into();
        e.category=EntityCategory::BimSlab;e.origin=FixedPoint3D::ORIGIN;e.dims=ExactDimension3D::from_mm(4000,3000,200);
        e.cylinder=None;e.openings.clear();e.property_overrides.clear();e.param_bindings=Default::default();e.classification=TagClassification::Draft;
        let mut m=a.doc.property_library.get("mat-steel-s355").unwrap().clone();m.id="test-05b-synthetic".into();m.name="合成验收材料（非产品）".into();
        m.custom.insert("engos.source.reference".into(),"合成验收参数，非工程产品数据".into());
        m.physical.thermal_conductivity_w_mk=dec!(0.5);m.chemical.ph_min=dec!(5);m.chemical.ph_max=dec!(9);
        m.electromagnetic.electrical_conductivity_s_m=dec!(1000000);m.electromagnetic.relative_permeability=Decimal::ONE;m.electromagnetic.relative_permittivity=Decimal::ONE;
        e.property_id=Some(m.id.clone());a.doc.property_library.upsert(m);a.selected_id=Some(e.id);a.doc.entities.push(e);a.recompute_all();a.switch_module(ModuleId::Simulation);a
    }
    fn set(a:&mut EngCraftDesktopApp,d:SimulationDomain,l:&str,s:&str){
        a.sim_state.set_domain(d);a.sim_state.plate_axis=Some(PlateAxis::Z);a.sim_state.plate_basis="合成验收算例：恒定均质材料和指定边界，非产品或设计值。".into();a.sim_state.load_input=l.into();a.sim_state.secondary_input=s.into();
    }
    #[test]
    fn r09_actual_plate_thickness_boundary_and_history(){
        let mut a=app();
        set(&mut a,SimulationDomain::PhysicalThermal,"25","-5");a.sim_state.plate_first="0.1".into();a.sim_state.plate_second="0.1".into();a.sim_state.plate_limit="60".into();
        click(&mut a,"▶ 运行算例");assert_eq!(a.sim_result.as_ref().unwrap().primary_value,dec!(50));assert_eq!(a.analysis_evidence().0,"PASS");
        let old=a.doc.simulation_cases[0].clone();capture(&mut a,"R09_zh_thermal_current");
        a.doc.entities[0].dims.height=FixedLength::from_mm(100);
        assert_eq!(a.analysis_evidence().0,"REVIEW");a.invalidate_case();
        click(&mut a,"▶ 运行算例");assert_eq!(a.sim_result.as_ref().unwrap().primary_value,dec!(75));assert_eq!(a.analysis_evidence().0,"REVIEW");assert_eq!(a.doc.simulation_cases[1],old);
        a.ui_lang=UiLang::EnUs;capture(&mut a,"R09_en_thermal_limit");
        a.sim_state.plate_limit="90".into();assert_eq!(a.analysis_evidence().0,"REVIEW");click(&mut a,"▶ Run case");assert_eq!(a.analysis_evidence().0,"PASS");
        assert_eq!(a.doc.simulation_cases[2],old);
    }
    #[test]
    fn analysis_i18n_actual_three_plate_cases(){
        let mut a=app();a.ui_lang=UiLang::EnUs;
        set(&mut a,SimulationDomain::PhysicalThermal,"25","-5");a.sim_state.plate_first="0.1".into();a.sim_state.plate_second="0.1".into();a.sim_state.plate_limit="60".into();
        click(&mut a,"▶ Run case");let s=a.sim_result.as_ref().unwrap();assert_eq!(s.primary_value,dec!(50));assert_eq!(s.secondary_value,dec!(600));capture(&mut a,"UI02B_05_en_thermal");
        a.doc.entities[0].dims=ExactDimension3D::from_mm(2000,1000,20);
        set(&mut a,SimulationDomain::ChemicalCorrosion,"7","30");a.sim_state.plate_first="0.1".into();a.sim_state.corrosion_faces=2;a.sim_state.plate_limit="12".into();
        click(&mut a,"▶ Run case");let s=a.sim_result.as_ref().unwrap();assert_eq!(s.primary_value,dec!(6));assert_eq!(s.secondary_value,dec!(14));capture(&mut a,"UI02B_05_en_corrosion");
        a.doc.entities[0].dims=ExactDimension3D::from_mm(2000,1000,1);set(&mut a,SimulationDomain::ElectromagneticEmc,"1","15");
        click(&mut a,"▶ Run case");assert_eq!(a.sim_result.as_ref().unwrap().primary_value,dec!(17.258147));capture(&mut a,"UI02B_05_en_emc");
        assert!(a.sim_state.history.iter().all(|c|c.verified()));assert_eq!(a.doc.simulation_cases.len(),3);
    }
    #[test]
    fn actual_plate_ui_thermal_corrosion_emc_export_and_reopen(){
        let mut a=app();let pid=a.doc.entities[0].property_id.clone().unwrap();
        assert!(a.doc.simulation_cases.is_empty());
        // All boundary inputs blank after switching; a click cannot fabricate defaults.
        a.sim_state.set_domain(SimulationDomain::PhysicalThermal);click(&mut a,"▶ 运行算例");assert!(a.sim_result.is_none());
        set(&mut a,SimulationDomain::PhysicalThermal,"25","-5");a.sim_state.plate_first="0.1".into();a.sim_state.plate_second="0.1".into();a.sim_state.plate_limit="60".into();
        click(&mut a,"▶ 运行算例");
        let s=a.sim_result.as_ref().unwrap();assert_eq!(s.primary_value,dec!(50));assert_eq!(s.secondary_value,dec!(600));assert!(s.passed);assert!(a.sim_state.history[0].verified());
        let old=a.sim_state.history[0].clone();capture(&mut a,"05B_heat");
        let dir=std::env::temp_dir().join(format!("engos-05b-{}",Uuid::new_v4()));a.export_dir=dir.clone();
        a.export_current_case();let path=dir.join(format!("case-r{}-{}.json",old.revision,old.id));let bytes=std::fs::read(&path).unwrap();let read:Case=serde_json::from_slice(&bytes).unwrap();assert!(read.verified());
        a.export_solver();let detail:PlateTrace=serde_json::from_slice(&std::fs::read(dir.join(&old.result.deck_filename)).unwrap()).unwrap();assert_eq!(detail,old.result.plate.clone().unwrap());
        // source edits invalidate result, but exact original historical digest persists.
        let rev=a.doc.revision;a.doc.property_library.profiles.get_mut(&pid).unwrap().physical.thermal_conductivity_w_mk=dec!(1);a.invalidate_case();assert_eq!(a.doc.revision,rev);assert!(a.sim_result.is_none());
        a.doc.property_library.profiles.get_mut(&pid).unwrap().physical.thermal_conductivity_w_mk=dec!(0.5);
        a.sim_state.plate_axis=Some(PlateAxis::X);click(&mut a,"▶ 运行算例");assert!(a.sim_result.is_none());assert_eq!(a.doc.simulation_cases.len(),1);capture(&mut a,"05B_reject_axis");
        a.doc.entities[0].dims=ExactDimension3D::from_mm(2000,1000,20);a.doc.entities[0].name="合成钢板 20mm".into();
        set(&mut a,SimulationDomain::ChemicalCorrosion,"7","30");a.sim_state.plate_first="0.1".into();a.sim_state.corrosion_faces=2;a.sim_state.plate_limit="12".into();
        click(&mut a,"▶ 运行算例");let s=a.sim_result.as_ref().unwrap();assert_eq!(s.primary_value,dec!(6));assert_eq!(s.secondary_value,dec!(14));assert!(s.passed);capture(&mut a,"05B_corrosion");
        a.sim_state.load_input="10".into();click(&mut a,"▶ 运行算例");assert!(a.sim_result.is_none());assert_eq!(a.doc.simulation_cases.len(),2);
        a.doc.entities[0].dims=ExactDimension3D::from_mm(2000,1000,1);a.doc.entities[0].name="合成良导体板 1mm".into();
        set(&mut a,SimulationDomain::ElectromagneticEmc,"1","15");
        click(&mut a,"▶ 运行算例");let s=a.sim_result.as_ref().unwrap();assert_eq!(s.primary_value,dec!(17.258147));assert!(s.passed);
        capture(&mut a,"05B_absorption");
        assert_eq!(a.doc.simulation_cases.len(),3);assert_eq!(std::fs::read(&path).unwrap(),bytes);
        let mut legacy=old.clone();legacy.id=Uuid::new_v4();legacy.request.plate=None;legacy.result.plate=None;
        legacy.source_digest=Some(EngCraftDesktopApp::sim_input_digest(legacy.source_entity.as_ref().unwrap(),&legacy.material,&legacy.request,legacy.fixture,legacy.mesh,legacy.gravity));
        legacy.result_digest=Some(eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(&legacy.result).unwrap()).unwrap()));
        let raw=serde_json::to_value(&legacy).unwrap();assert!(raw["request"].get("plate").is_none());assert!(raw["result"].get("plate").is_none());
        let reopened:Case=serde_json::from_value(raw.clone()).unwrap();assert!(reopened.verified());
        a.repeat_case(&reopened);assert!(a.sim_result.is_none());assert!(a.sim_state.error.as_ref().unwrap().contains("旧版"));assert_eq!(a.doc.simulation_cases.len(),3);
        a.doc.simulation_cases.push(raw);
        let saved=pack_ecp_bundle(&a.export_snapshot()).unwrap();a.replace_document(unpack_ecp_bundle(&saved).unwrap().1);
        assert!(a.sim_result.is_none());assert_eq!(a.sim_state.history.len(),4);assert!(a.sim_state.history.iter().all(|c|c.verified()));
        // Re-running a thermal case against changed geometry recomputes rather than claiming old result.
        a.doc.entities[0].dims=ExactDimension3D::from_mm(4000,3000,200);a.repeat_case(&old);assert_eq!(a.sim_result.as_ref().unwrap().primary_value,dec!(50));
        assert_eq!(a.doc.simulation_cases.len(),5);assert!(a.sim_state.history[0].verified());
        assert_ne!(a.sim_state.history[0].result.deck_filename,old.result.deck_filename);
        a.switch_module(ModuleId::Props);
        let id=a.doc.entities[0].id;a.run_sim_for_entity(id,SimulationDomain::PhysicalThermal);
        assert_eq!(a.active_module,ModuleId::Simulation);assert_eq!(a.selected_id,Some(id));
        assert!(a.sim_result.is_none());assert!(a.sim_state.load_input.is_empty());assert!(a.sim_state.plate_axis.is_none());assert_eq!(a.sim_state.history.len(),5);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn r17d_actual_new_case_preserves_independent_working_cases(){
    use crate::compact_ui_tests::{full_click,capture,capture_context,click};
    use eng_bundle::StepStatus::{Done,Pending};
    fn analysis(a:&EngCraftDesktopApp)->serde_json::Value{a.audit_payload()["findings"].as_array().unwrap().iter().find(|f|f["code"]=="analysis").unwrap().clone()}
    fn pick(a:&mut EngCraftDesktopApp,ctx:&egui::Context,id:Uuid,status:&str){
        full_click(a,ctx,if a.ui_lang==UiLang::EnUs{"Working case book"}else{"算例册"});
        let name=a.sim_state.book.as_ref().unwrap().entries.iter().find(|e|e.id==id).unwrap().name.clone();
        full_click(a,ctx,&format!("{status} {name} · {}",&id.to_string()[..8]));
    }
    let mut a=EngCraftDesktopApp::blank();let mut beam=seed::build_seed_project().entities[1].clone();beam.id=Uuid::new_v4();beam.name="Synthetic beam A 4m".into();beam.category=EntityCategory::BimBeam;beam.origin=FixedPoint3D::ORIGIN;beam.dims=ExactDimension3D::from_mm(4000,200,200);beam.cylinder=None;beam.openings.clear();beam.property_overrides.clear();beam.param_bindings=Default::default();beam.classification=TagClassification::Draft;beam.property_id=Some("mat-steel-s355".into());beam.time=Default::default();
    let mut plate=beam.clone();plate.id=Uuid::new_v4();plate.name="Synthetic plate B 200mm".into();plate.category=EntityCategory::BimSlab;plate.origin=FixedPoint3D::from_mm(5000,0,0);plate.dims=ExactDimension3D::from_mm(4000,3000,200);
    let mut material=a.doc.property_library.get("mat-steel-s355").unwrap().clone();material.id="test-r17d-thermal".into();material.name="Synthetic acceptance material (not product)".into();material.custom.insert("engos.source.reference".into(),"Synthetic conductivity 0.5 W/mK, not verified product".into());material.physical.thermal_conductivity_w_mk=dec!(0.5);plate.property_id=Some(material.id.clone());a.doc.property_library.upsert(material);
    let (beam_id,plate_id)=(beam.id,plate.id);a.doc.entities=vec![beam,plate];a.selected_id=Some(beam_id);a.recompute_all();a.switch_module(ModuleId::Simulation);a.sim_state.load_input="10".into();a.sim_state.gravity_enabled=false;a.sim_state.point_input="4".into();
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"新算例");full_click(&mut a,&ctx,"2. 物理 — 热力算例 (Thermal)");
    assert_eq!(a.sim_state.domain,SimulationDomain::PhysicalThermal);full_click(&mut a,&ctx,"算例册");let book=a.sim_state.book.as_ref().unwrap();assert_eq!(book.entries.len(),2);let (beam_slot,plate_slot)=(book.entries[0].id,book.entries[1].id);assert_ne!(beam_slot,plate_slot);assert_eq!(a.doc.simulation_cases.len(),0);
    // New case uses the current target until explicitly rebound; old slot stays
    // independent. The baseline's unrun 10kN/m2 working input survives.
    a.selected_id=Some(plate_id);full_click(&mut a,&ctx,"绑定当前选中构件");assert_eq!(a.analysis_book_target(),Some(Some(plate_id)));assert_eq!(a.sim_state.book.as_ref().unwrap().entries[0].target,Some(beam_id));
    a.sim_state.book_name="Thermal B".into();full_click(&mut a,&ctx,"保存算例名称");capture_context(&mut a,&ctx,"R17D_zh_book_unrun");
    pick(&mut a,&ctx,beam_slot,"!");assert_eq!(a.sim_state.load_input,"10");assert_eq!(a.selected_id,Some(beam_id));assert!(a.sim_result.is_none());a.sim_state.book_name="Structural A".into();full_click(&mut a,&ctx,"保存算例名称");
    click(&mut a,"▶ 运行算例");let first=a.current_sim_case().unwrap().clone();assert_eq!(first.slot_id,Some(beam_slot));assert_eq!(first.slot_run,Some(1));assert_eq!(first.result.primary_value,dec!(6));assert_eq!(first.result.secondary_value,dec!(0.4286));assert!(first.result.passed);assert_eq!(analysis(&a)["status"],"REVIEW");capture(&mut a,"R17D_zh_beam_current_other_unrun");
    full_click(&mut a,&ctx,"完成并继续  ›");assert_ne!(a.doc.workflow.steps[4],Done);
    pick(&mut a,&ctx,plate_slot,"!");assert_eq!(a.selected_id,Some(plate_id));assert!(a.sim_state.load_input.is_empty());a.sim_state.plate_axis=Some(PlateAxis::Z);a.sim_state.plate_basis="Synthetic acceptance, not design or product evidence".into();a.sim_state.load_input="25".into();a.sim_state.secondary_input="-5".into();a.sim_state.plate_first="0.1".into();a.sim_state.plate_second="0.1".into();a.sim_state.plate_limit="40".into();
    click(&mut a,"▶ 运行算例");let failed=a.current_sim_case().unwrap().clone();assert_eq!(failed.slot_id,Some(plate_slot));assert_eq!(failed.slot_run,Some(1));assert_eq!(failed.result.primary_value,dec!(50));assert_eq!(failed.result.secondary_value,dec!(600));assert!(!failed.result.passed);assert_eq!(analysis(&a)["status"],"REVIEW");capture(&mut a,"R17D_zh_thermal_fail");
    pick(&mut a,&ctx,beam_slot,"✓");assert_eq!(a.sim_result.as_ref().unwrap().primary_value,dec!(6));assert_eq!(a.current_sim_case().unwrap().id,first.id);assert_ne!(a.sim_state.history[0].id,first.id);assert_eq!(a.sim_state.load_input,"10");assert_eq!(analysis(&a)["status"],"REVIEW");capture(&mut a,"R17D_zh_pass_active_failed_other");
    let dir=std::env::temp_dir().join(format!("engos-r17d-{}",Uuid::new_v4()));a.export_dir=dir.clone();a.export_current_case();let path=dir.join(format!("case-r{}-{}.json",first.revision,first.id));let raw_before=std::fs::read(&path).unwrap();let restored:Case=serde_json::from_slice(&raw_before).unwrap();assert_eq!(restored.id,first.id);assert!(restored.verified());a.export_solver();assert!(std::fs::read_to_string(dir.join(&first.result.deck_filename)).unwrap().contains("NOT EXECUTED"));
    full_click(&mut a,&ctx,"完成并继续  ›");assert_ne!(a.doc.workflow.steps[4],Done);
    pick(&mut a,&ctx,plate_slot,"×");assert_eq!(a.sim_state.plate_limit,"40");a.sim_state.plate_limit="60".into();click(&mut a,"▶ 运行算例");let passed=a.current_sim_case().unwrap().clone();assert_eq!(passed.slot_run,Some(2));assert!(passed.result.passed);assert_eq!(passed.result.primary_value,dec!(50));assert_eq!(analysis(&a)["status"],"PASS");
    a.ui_lang=UiLang::EnUs;let en=egui::Context::default();install_solidworks_theme(&en);full_click(&mut a,&en,"Working case book");capture_context(&mut a,&en,"R17D_en_all_pass");assert_eq!(analysis(&a)["details"]["cases"].as_array().unwrap().len(),2);
    // Selection only must not invalidate the all-book digest.
    let audit=a.audit_payload();pick(&mut a,&en,beam_slot,"✓");assert_eq!(a.audit_payload(),audit);
    a.ui_lang=UiLang::ZhCn;let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"完成并继续  ›");assert_eq!(a.doc.workflow.steps[4],Done);
    a.switch_module(ModuleId::Audit);a.sidebar.pages[9]=4;click(&mut a,"生成审计预览");click(&mut a,"冻结审计证据");let frozen=a.doc.audit_snapshots[0].clone();capture(&mut a,"R17D_zh_audit_book");
    // Independently edit the other material at the same project revision. A
    // passing active beam cannot hide stale evidence of the inactive plate.
    let rev=a.doc.revision;a.doc.property_library.profiles.get_mut("test-r17d-thermal").unwrap().physical.thermal_conductivity_w_mk=dec!(1);assert_eq!(a.doc.revision,rev);assert_eq!(analysis(&a)["status"],"REVIEW");a.invalidate_case();assert_eq!(a.doc.workflow.steps[4],Pending);assert_eq!(a.doc.audit_snapshots[0],frozen);assert_eq!(a.current_sim_case().unwrap().id,first.id);
    a.doc.property_library.profiles.get_mut("test-r17d-thermal").unwrap().physical.thermal_conductivity_w_mk=dec!(0.5);assert_eq!(analysis(&a)["status"],"REVIEW");
    a.switch_module(ModuleId::Simulation);pick(&mut a,&ctx,plate_slot,"!");assert!(a.sim_result.is_none());assert_eq!(a.sim_state.plate_limit,"60");click(&mut a,"▶ 运行算例");assert_eq!(analysis(&a)["status"],"PASS");
    // Preserve unrun raw invalid text within the working case without falsely
    // marking it solved, and restore both slots and original frozen exports.
    a.sim_state.plate_limit="oops".into();let working=a.export_snapshot();let old_history=working.simulation_cases.clone();let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&working).unwrap()).unwrap();assert_eq!(doc.simulation_casebook,working.simulation_casebook);a.replace_document(doc);
    assert_eq!(a.sim_state.plate_limit,"oops");assert_eq!(a.selected_id,Some(plate_id));assert!(a.sim_result.is_none());assert_eq!(analysis(&a)["status"],"REVIEW");assert_eq!(a.doc.simulation_cases,old_history);assert_eq!(a.doc.audit_snapshots[0],frozen);assert_eq!(std::fs::read(&path).unwrap(),raw_before);
    a.switch_module(ModuleId::Simulation);a.sidebar.pages[4]=4;capture(&mut a,"R17D_zh_reopen_history");pick(&mut a,&ctx,beam_slot,"!");assert_eq!(a.sim_state.load_input,"10");assert!(a.sim_result.is_none());click(&mut a,"▶ 运行算例");assert_eq!(analysis(&a)["status"],"REVIEW");
    pick(&mut a,&ctx,plate_slot,"!");assert_eq!(a.sim_state.plate_limit,"oops");click(&mut a,"▶ 运行算例");assert!(a.sim_result.is_none());assert_eq!(analysis(&a)["status"],"REVIEW");
    a.ui_lang=UiLang::EnUs;a.switch_module(ModuleId::Features);let en=egui::Context::default();install_solidworks_theme(&en);full_click(&mut a,&en,"File");full_click(&mut a,&en,"Export");full_click(&mut a,&en,"Complete delivery package");assert!(a.delivery_preview.is_some());capture_context(&mut a,&en,"R17D_en_delivery_block");full_click(&mut a,&en,"Export internal reviewed delivery");assert!(a.delivery_preview.is_some());full_click(&mut a,&en,"Cancel delivery preview");
    a.switch_module(ModuleId::Simulation);a.sim_state.plate_limit="60".into();click(&mut a,"▶ Run case");assert_eq!(analysis(&a)["status"],"PASS");assert_eq!(a.doc.simulation_cases.last().unwrap(),&serde_json::to_value(&first).unwrap());let count=a.doc.simulation_cases.len();click(&mut a,"Clear case result");assert!(a.sim_result.is_none());assert_eq!(a.doc.simulation_cases.len(),count);assert_eq!(analysis(&a)["status"],"REVIEW");let en2=egui::Context::default();install_solidworks_theme(&en2);pick(&mut a,&en2,beam_slot,"✓");assert_eq!(a.sim_result.as_ref().unwrap().primary_value,dec!(6));pick(&mut a,&en2,plate_slot,"!");click(&mut a,"▶ Run case");assert_eq!(analysis(&a)["status"],"PASS");
    println!("R17D case A structural 6 MPa, 0.4286mm; case B thermal 50 W/m2, 600W (<60 pass, >40 fail); all-book gate and selected historical export, source stale and ECP independent reopen verified");
    let mut cross=a.export_snapshot();let old_slots=cross.simulation_casebook["entries"].as_array().unwrap().clone();cross.simulation_casebook["entries"][0]["last_run"]=old_slots[1]["last_run"].clone();cross.simulation_casebook["entries"][1]["last_run"]=serde_json::Value::Null;let mut bad=EngCraftDesktopApp::blank();bad.replace_document(cross.clone());assert!(bad.sim_state.book_error.is_some());assert_eq!(bad.export_snapshot().simulation_casebook,cross.simulation_casebook);
    if let Some(dir)=std::env::var_os("ENGOS_R17D_EXPORT_DIR"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();std::fs::write(dir.join("R17D_book.json"),serde_json::to_vec_pretty(&a.export_snapshot().simulation_casebook).unwrap()).unwrap();std::fs::write(dir.join("R17D_runs.json"),serde_json::to_vec_pretty(&a.doc.simulation_cases).unwrap()).unwrap();std::fs::write(dir.join("R17D_frozen_audit.json"),serde_json::to_vec_pretty(&frozen).unwrap()).unwrap();}
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn r17d_case_book_capacity_blank_removal_and_malformed_reopen(){
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Simulation);let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    for _ in 0..casebook::MAX_WORKING{assert!(a.new_sim_case(SimulationDomain::PhysicalStructural));}
    let snapshot=a.export_snapshot().simulation_casebook;assert_eq!(a.sim_state.book.as_ref().unwrap().entries.len(),8);assert!(!a.new_sim_case(SimulationDomain::PhysicalThermal));assert_eq!(a.export_snapshot().simulation_casebook,snapshot);
    a.sidebar.pages[4]=4;crate::compact_ui_tests::full_click(&mut a,&ctx,"移除未运行空白算例");assert_eq!(a.sim_state.book.as_ref().unwrap().entries.len(),7);
    let mut doc=a.export_snapshot();doc.simulation_casebook["entries"][1]["id"]=doc.simulation_casebook["entries"][0]["id"].clone();let malformed=doc.simulation_casebook.clone();a.replace_document(doc);assert!(a.sim_state.book_error.is_some());assert_eq!(a.analysis_evidence().0,"REVIEW");assert!(!a.new_sim_case(SimulationDomain::PhysicalStructural));assert_eq!(a.export_snapshot().simulation_casebook,malformed);assert!(a.analysis_completion_check().is_err());
}
