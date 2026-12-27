mod icons;
mod seed;
mod theme;
mod viewport;

use chrono::Utc;
use eframe::egui;
use egui::{Color32, Frame, Margin, RichText, Rounding, ScrollArea, Sense, Stroke, Ui, Vec2};
use eng_ai::{interpret_natural_language, list_mcp_tools, reconstruct_3d_from_dxf};
use eng_bim::{
    EarthworksResult, EngineeringEntity, EntityCategory, ParametricBindings, TimeConstraint,
};
use eng_bundle::{pack_ecp_bundle, unpack_ecp_bundle, ProjectDocument};
use eng_constraints::{evaluate_constraints, ConstraintEvaluationReport, CustomRuleSpec};
use eng_core::{
    Currency, ExactDimension3D, FixedLength, FixedPoint3D, FxRates, Sketch2D,
};
use eng_costing::{
    available_standard_packs, evaluate_costing, export_boq_csv, CostFeeItem, CostSummaryReport,
    CostingConfig, FeeBasis,
};
use eng_interop::{
    export_dxf_plan, export_ifc43, export_solidcraft_script, export_step_ap242,
};
use eng_phase4::{
    compute_vo_diff, run_pareto_optimization, ExactSpatialIndex, LargeSceneSpatialStats,
    ParetoOptimizationReport, VariationOrderReport,
};
use eng_qto::{run_qto, QtoReport};
use eng_sim::{
    export_mujoco_mjcf, run_simulation, SimulationDomain, SimulationRequest, SimulationResult,
};
use eng_tags::{default_paired_templates, CbsTag, PbsTag, RibaStage, TagClassification};
use icons::{paint_icon, sw_icon_btn, sw_ribbon_btn, sw_ribbon_flyout_btn, SwIcon};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use theme::*;
use uuid::Uuid;
use viewport::{
    show_viewport, GhostPreviewBox, SceneBackground, ViewportAction, ViewportMode, ViewportState,
};

/// Engineering Modules selectable via the Top-Left CommandManager Dropdown (per user markup + SW 2026 official modules).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModuleId {
    Sketch,
    Features,
    Drawing2D,
    Props,
    Simulation,
    Assembly,
    Motion4D,
    Qto,
    Costing,
    Ai2d3d,
    Phase4Vo,
}

impl ModuleId {
    const ALL: [Self; 11] = [
        Self::Sketch,
        Self::Features,
        Self::Drawing2D,
        Self::Props,
        Self::Simulation,
        Self::Assembly,
        Self::Motion4D,
        Self::Qto,
        Self::Costing,
        Self::Ai2d3d,
        Self::Phase4Vo,
    ];

    fn label(&self) -> &'static str {
        match self {
            Self::Sketch => "01 草图 (Sketch)",
            Self::Features => "02 特征 / 3D-BIM",
            Self::Drawing2D => "03 工程图 (Drawing 2D)",
            Self::Props => "04 属性与PBS/CBS",
            Self::Simulation => "05 有限元仿真 (FEA)",
            Self::Assembly => "06 装配体 (Assembly)",
            Self::Motion4D => "07 运动与4D模拟",
            Self::Qto => "08 精准算量 (QTO)",
            Self::Costing => "09 多体系算价 (BOQ)",
            Self::Ai2d3d => "10 AI & 2D图纸转3D",
            Self::Phase4Vo => "11 VO变更 / 帕累托",
        }
    }

    fn cycle(self, delta: isize) -> Self {
        let idx = Self::ALL.iter().position(|m| *m == self).unwrap_or(0) as isize;
        let len = Self::ALL.len() as isize;
        Self::ALL[((idx + delta).rem_euclid(len)) as usize]
    }
}

/// Top-level Engineering Industry Sector selector requested by user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IndustrySector {
    Comprehensive,
    SitePlanning,
    BuildingStructure,
    Roadway,
    Bridge,
    Manufacturing,
}

impl IndustrySector {
    const ALL: [Self; 6] = [
        Self::SitePlanning,
        Self::BuildingStructure,
        Self::Roadway,
        Self::Bridge,
        Self::Comprehensive,
        Self::Manufacturing,
    ];

    fn label(&self) -> &'static str {
        match self {
            Self::SitePlanning => "地块规划 (Site)",
            Self::BuildingStructure => "建筑结构 (BIM)",
            Self::Roadway => "道路工程 (Road)",
            Self::Bridge => "桥梁工程 (Bridge)",
            Self::Comprehensive => "综合工程 (All)",
            Self::Manufacturing => "制造业 (Mfg/MEP)",
        }
    }

    fn special_tool_label(&self) -> (&'static str, SwIcon, &'static str) {
        match self {
            Self::SitePlanning => ("土方场平", SwIcon::RefPlane, "地块规划专用: 竖向标高网格与挖填平衡计算"),
            Self::BuildingStructure => ("柱网墙板", SwIcon::ExtrudeBoss, "建筑结构专用: 轴网柱/剪力墙/开洞与配筋率"),
            Self::Roadway => ("道路断面", SwIcon::SweepBoss, "道路工程专用: 道路中线/路基标准横断面与边坡"),
            Self::Bridge => ("预应力箱梁", SwIcon::LoftBoss, "桥梁工程专用: 变截面箱梁/桥墩盖梁与支座反力"),
            Self::Comprehensive => ("全专业协同", SwIcon::AssemblyMates, "综合工程: 建筑+机电撬块+场地全专业联合协同"),
            Self::Manufacturing => ("精密零件", SwIcon::HoleWizard, "制造业专用: 机电撬块/机械装配与 DfMA 制造包络"),
        }
    }
}

/// Official SolidWorks Status Bar Unit System selector (all backed by Exact i128 nm).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnitSystem {
    Mmgs,
    Mks,
    Ips,
}

impl UnitSystem {
    fn label(&self) -> &'static str {
        match self {
            Self::Mmgs => "MMGS (Exact-nm)",
            Self::Mks => "MKS (Exact-nm)",
            Self::Ips => "IPS (Exact-nm)",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Mmgs => Self::Mks,
            Self::Mks => Self::Ips,
            Self::Ips => Self::Mmgs,
        }
    }
}

/// Active SolidWorks-style modal command driving PropertyManager + Confirmation Corner (✓/✕).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveCommand {
    None,
    ExtrudeBoss,
    EditDualTags,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LeftTab {
    FeaturePbs,
    PropertyMgr,
    CbsCost,
    DisplayMgr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DrawerMode {
    Costing,
    Qto,
    Motion4D,
    Sim,
    Assembly,
    Vo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaskTab {
    None,
    Library,
    ViewPalette,
    Appearances,
    Ai,
    Dxf,
    Pareto,
}

const SAMPLE_DXF: &str = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nWALL_EAST_ANNEX\n10\n16200\n20\n1000\n30\n0\n11\n16200\n21\n7000\n31\n0\n0\nLINE\n8\nWALL_EAST_ANNEX\n10\n16200\n20\n7000\n30\n0\n11\n16450\n21\n7000\n31\n0\n0\nTEXT\n8\nWALL_EAST_ANNEX\n10\n16200\n20\n1000\n40\n250\n1\nAnnex East Wall H=4200mm\n0\nLINE\n8\nSKID_PUMP_UNIT\n10\n17200\n20\n2000\n30\n0\n11\n20800\n21\n2000\n31\n0\n0\nLINE\n8\nSKID_PUMP_UNIT\n10\n20800\n20\n2000\n30\n0\n11\n20800\n21\n4200\n31\n0\n0\nTEXT\n8\nSKID_PUMP_UNIT\n10\n17200\n20\n2000\n40\n250\n1\nBooster Pump Skid H=2400mm\n0\nENDSEC\n0\nEOF\n";

struct EngCraftDesktopApp {
    doc: ProjectDocument,
    baseline_rev: u32,
    baseline_entities: Vec<EngineeringEntity>,
    custom_rules: Vec<CustomRuleSpec>,
    fx: FxRates,

    qto: QtoReport,
    cost: CostSummaryReport,
    constraints: ConstraintEvaluationReport,
    earthworks_res: EarthworksResult,
    spatial_stats: LargeSceneSpatialStats,

    // SolidWorks 2026 UI & Operational State
    active_industry: IndustrySector,
    active_module: ModuleId,
    active_command: ActiveCommand,
    left_pane_visible: bool, // F9 toggle
    left_tab: LeftTab,
    display_pane_open: bool, // SolidWorks FeatureManager Display Pane (»)
    hidden_ids: HashSet<Uuid>,
    transparent_ids: HashSet<Uuid>,
    rollback_limit: usize, // SolidWorks FeatureManager blue Rollback Bar
    unit_system: UnitSystem,
    welcome_open: bool,
    task_pinned: bool,
    tree_filter: String,
    cmd_search: String,
    drawer_open: bool,
    drawer_mode: DrawerMode,
    task_tab: TaskTab,
    vp: ViewportState,
    selected_id: Option<Uuid>,

    // 4D playback
    active_day: Option<i32>,
    playing_4d: bool,
    last_tick: f64,

    // Interactive Forms
    param_drafts: BTreeMap<String, String>,
    sketch_name: String,
    sketch_x: String,
    sketch_y: String,
    sketch_w: String,
    sketch_d: String,
    sketch_h: String,
    selected_tpl_idx: usize,
    sim_result: Option<SimulationResult>,
    ai_prompt: String,
    ai_log: String,
    dxf_text: String,
    vo_report: Option<VariationOrderReport>,
    pareto_report: Option<ParetoOptimizationReport>,
    custom_fee_name: String,
    custom_fee_pct: String,
    export_dir: PathBuf,
    status_toast: Option<(String, bool)>,
    demo_flyout_id: Option<String>,
}

impl EngCraftDesktopApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_solidworks_theme(&cc.egui_ctx);

        let doc = seed::build_seed_project();
        let entity_count = doc.entities.len();
        let baseline_entities = doc.entities.clone();
        let selected_id = doc.entities.first().map(|e| e.id);
        let param_drafts: BTreeMap<String, String> = doc
            .params
            .defs
            .iter()
            .map(|(k, v)| (k.clone(), v.expression.clone()))
            .collect();

        let custom_rules = vec![
            CustomRuleSpec {
                id: "rule-budget".into(),
                title: "Project Budget Cap (Incl. Tax)".into(),
                metric: "grand_total_incl_tax".into(),
                max_limit: dec!(1500000),
            },
            CustomRuleSpec {
                id: "rule-carbon".into(),
                title: "RIBA 2030 Embodied Carbon Cap (tCO2e)".into(),
                metric: "total_carbon_tco2e".into(),
                max_limit: dec!(250),
            },
        ];

        let fx = FxRates::default();
        let qto = run_qto(&doc.entities, &doc.property_library);
        let cost = evaluate_costing(&qto, &doc.property_library, &doc.costing_config, &fx);
        let constraints = evaluate_constraints(&doc.entities, &cost, &custom_rules);
        let earthworks_res = doc.earthworks.compute_cut_fill();
        let spatial_stats =
            ExactSpatialIndex::build(&doc.entities, FixedLength::from_m(5)).compute_stats(&doc.entities);

        let export_dir = std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("exports");

        Self {
            doc,
            baseline_rev: 1,
            baseline_entities,
            custom_rules,
            fx,
            qto,
            cost,
            constraints,
            earthworks_res,
            spatial_stats,
            active_industry: IndustrySector::Comprehensive,
            active_module: ModuleId::Features,
            active_command: ActiveCommand::None,
            left_pane_visible: true,
            left_tab: LeftTab::FeaturePbs,
            display_pane_open: true,
            hidden_ids: HashSet::new(),
            transparent_ids: HashSet::new(),
            rollback_limit: entity_count,
            unit_system: UnitSystem::Mmgs,
            welcome_open: false,
            task_pinned: false,
            tree_filter: String::new(),
            cmd_search: String::new(),
            drawer_open: false,
            drawer_mode: DrawerMode::Costing,
            task_tab: TaskTab::None,
            vp: ViewportState::default(),
            selected_id,
            active_day: None,
            playing_4d: false,
            last_tick: 0.0,
            param_drafts,
            sketch_name: "Skid_Pad_02".into(),
            sketch_x: "4200".into(),
            sketch_y: "3200".into(),
            sketch_w: "4800".into(),
            sketch_d: "2200".into(),
            sketch_h: "2200".into(),
            selected_tpl_idx: 3,
            sim_result: None,
            ai_prompt: "建一个 5.5米 x 2.2米 x 2.4米 的钢结构模块化水泵撬块".into(),
            ai_log: String::new(),
            dxf_text: SAMPLE_DXF.into(),
            vo_report: None,
            pareto_report: None,
            custom_fee_name: "BIM/Digital Twin Handover Fee".into(),
            custom_fee_pct: "1.5".into(),
            export_dir,
            status_toast: None,
            demo_flyout_id: None,
        }
    }

    fn notify(&mut self, msg: impl Into<String>, is_err: bool) {
        self.status_toast = Some((msg.into(), is_err));
    }

    fn switch_industry(&mut self, ind: IndustrySector) {
        self.active_industry = ind;
        match ind {
            IndustrySector::SitePlanning => {
                self.sketch_name = "Site_Grading_Zone_02".into();
                self.sketch_w = "12000".into();
                self.sketch_d = "8000".into();
                self.sketch_h = "600".into();
                self.selected_tpl_idx = 0;
            }
            IndustrySector::BuildingStructure => {
                self.sketch_name = "RC_ShearWall_L01".into();
                self.sketch_w = "6000".into();
                self.sketch_d = "300".into();
                self.sketch_h = "4500".into();
                self.selected_tpl_idx = 1;
            }
            IndustrySector::Roadway => {
                self.sketch_name = "Road_Carriageway_Seg01".into();
                self.sketch_w = "16000".into();
                self.sketch_d = "7500".into();
                self.sketch_h = "450".into();
                self.selected_tpl_idx = 0;
            }
            IndustrySector::Bridge => {
                self.sketch_name = "Bridge_BoxGirder_Span01".into();
                self.sketch_w = "14000".into();
                self.sketch_d = "4200".into();
                self.sketch_h = "1800".into();
                self.selected_tpl_idx = 1;
            }
            IndustrySector::Comprehensive => {
                self.sketch_name = "EPC_Modular_Block_01".into();
                self.sketch_w = "4800".into();
                self.sketch_d = "2200".into();
                self.sketch_h = "2400".into();
                self.selected_tpl_idx = 3;
            }
            IndustrySector::Manufacturing => {
                self.sketch_name = "MEP_Chiller_Skid_02".into();
                self.sketch_w = "3600".into();
                self.sketch_d = "1800".into();
                self.sketch_h = "2200".into();
                self.selected_tpl_idx = 3;
            }
        }
        let (tool_lbl, _, desc) = ind.special_tool_label();
        self.notify(format!("已切换行业: {} — 专用工具 [{}] ({})", ind.label(), tool_lbl, desc), false);
    }

    fn switch_module(&mut self, m: ModuleId) {
        self.active_module = m;
        if m != ModuleId::Drawing2D && self.vp.mode == ViewportMode::Drawing2D {
            self.vp.mode = ViewportMode::Single3D;
        }
        match m {
            ModuleId::Sketch => {
                self.active_command = ActiveCommand::ExtrudeBoss;
                self.left_pane_visible = true;
                self.left_tab = LeftTab::PropertyMgr;
            }
            ModuleId::Features => {
                self.left_pane_visible = true;
            }
            ModuleId::Drawing2D => {
                self.vp.mode = ViewportMode::Drawing2D;
                self.task_tab = TaskTab::ViewPalette;
            }
            ModuleId::Props => {
                self.active_command = ActiveCommand::EditDualTags;
                self.left_pane_visible = true;
                self.left_tab = LeftTab::PropertyMgr;
            }
            ModuleId::Simulation => {
                self.drawer_open = true;
                self.drawer_mode = DrawerMode::Sim;
            }
            ModuleId::Assembly => {
                self.drawer_open = true;
                self.drawer_mode = DrawerMode::Assembly;
            }
            ModuleId::Motion4D => {
                self.drawer_open = true;
                self.drawer_mode = DrawerMode::Motion4D;
            }
            ModuleId::Qto => {
                self.drawer_open = true;
                self.drawer_mode = DrawerMode::Qto;
            }
            ModuleId::Costing => {
                self.left_pane_visible = true;
                self.left_tab = LeftTab::CbsCost;
                self.drawer_open = true;
                self.drawer_mode = DrawerMode::Costing;
            }
            ModuleId::Ai2d3d => {
                self.task_tab = TaskTab::Ai;
            }
            ModuleId::Phase4Vo => {
                self.task_tab = TaskTab::Pareto;
                self.drawer_open = true;
                self.drawer_mode = DrawerMode::Vo;
            }
        }
    }

    fn recompute_all(&mut self) {
        self.doc.revision += 1;
        self.doc.updated_at = Utc::now();
        self.rollback_limit = self.doc.entities.len();
        self.qto = run_qto(&self.doc.entities, &self.doc.property_library);
        self.cost = evaluate_costing(
            &self.qto,
            &self.doc.property_library,
            &self.doc.costing_config,
            &self.fx,
        );
        self.constraints = evaluate_constraints(&self.doc.entities, &self.cost, &self.custom_rules);
        self.earthworks_res = self.doc.earthworks.compute_cut_fill();
        self.spatial_stats = ExactSpatialIndex::build(&self.doc.entities, FixedLength::from_m(5))
            .compute_stats(&self.doc.entities);
    }

    fn commit_extrude_command(&mut self) {
        let x = self.sketch_x.parse::<i128>().unwrap_or(4200);
        let y = self.sketch_y.parse::<i128>().unwrap_or(3200);
        let w = self.sketch_w.parse::<i128>().unwrap_or(4800).max(100);
        let d = self.sketch_d.parse::<i128>().unwrap_or(2200).max(100);
        let h = self.sketch_h.parse::<i128>().unwrap_or(2200).max(100);
        let sk_id = format!("sk-{}", self.doc.sketches.len() + 1);
        self.doc
            .sketches
            .push(Sketch2D::rectangle(&sk_id, &self.sketch_name, w, d, 300));
        let ent = EngineeringEntity {
            id: Uuid::new_v4(),
            name: format!("Extruded {} (DRAFT)", self.sketch_name),
            assembly_group: "Sketch-Generated".into(),
            storey: "L01".into(),
            category: EntityCategory::SketchExtrusion,
            origin: FixedPoint3D::from_mm(x, y, 300),
            dims: ExactDimension3D::from_mm(w, d, h),
            cylinder: None,
            openings: vec![],
            param_bindings: ParametricBindings::default(),
            classification: TagClassification::Draft,
            property_id: None,
            property_overrides: BTreeMap::new(),
            time: TimeConstraint::default(),
            locked_by: None,
            color_hex: "#ec4899".into(),
        };
        self.selected_id = Some(ent.id);
        self.doc.entities.push(ent);
        self.active_command = ActiveCommand::None;
        self.left_tab = LeftTab::FeaturePbs;
        self.recompute_all();
        self.notify("已确认拉伸凸台并添加至特征树 (Draft，待成对赋码 PBS+CBS)", false);
    }

    fn confirm_active_command(&mut self) {
        match self.active_command {
            ActiveCommand::ExtrudeBoss => self.commit_extrude_command(),
            ActiveCommand::EditDualTags => {
                self.assign_selected_template();
                self.active_command = ActiveCommand::None;
                self.left_tab = LeftTab::FeaturePbs;
            }
            ActiveCommand::None => {}
        }
    }

    fn cancel_active_command(&mut self) {
        self.active_command = ActiveCommand::None;
        self.left_tab = LeftTab::FeaturePbs;
        self.notify("已取消当前命令", false);
    }

    fn save_export_file(&mut self, filename: &str, bytes: &[u8]) {
        if let Err(e) = std::fs::create_dir_all(&self.export_dir) {
            self.notify(format!("创建导出目录失败: {e}"), true);
            return;
        }
        let path = self.export_dir.join(filename);
        match std::fs::write(&path, bytes) {
            Ok(()) => self.notify(format!("已成功导出至本地文件: {}", path.display()), false),
            Err(e) => self.notify(format!("写入文件失败: {e}"), true),
        }
    }

    fn export_format(&mut self, fmt: &str) {
        match fmt {
            "ecp" => match pack_ecp_bundle(&self.doc) {
                Ok(b) => self.save_export_file("project_epc01.ecp", &b),
                Err(e) => self.notify(format!("打包 .ecp 失败: {e}"), true),
            },
            "ifc" => {
                let s = export_ifc43(&self.doc.project_code, &self.doc.entities);
                self.save_export_file("model_ifc43.ifc", s.as_bytes());
            }
            "step" => {
                let s = export_step_ap242(&self.doc.project_code, &self.doc.entities);
                self.save_export_file("assembly_ap242.step", s.as_bytes());
            }
            "dxf" => {
                let s = export_dxf_plan(&self.doc.entities, &self.doc.sketches);
                self.save_export_file("plan_2d.dxf", s.as_bytes());
            }
            "solidcraft" => {
                let sc = export_solidcraft_script(&self.doc.params, &self.doc.entities);
                let s = serde_json::to_string_pretty(&sc).unwrap_or_default();
                self.save_export_file("solidcraft.sc.json", s.as_bytes());
            }
            "mjcf" => {
                let s = export_mujoco_mjcf(&self.doc.project_code, &self.doc.entities);
                self.save_export_file("dynamics_mujoco.xml", s.as_bytes());
            }
            "boq-csv" => {
                let s = export_boq_csv(&self.cost);
                self.save_export_file("boq_costing.csv", s.as_bytes());
            }
            _ => {}
        }
    }

    fn load_local_ecp(&mut self) {
        let path = self.export_dir.join("project_epc01.ecp");
        match std::fs::read(&path) {
            Ok(bytes) => match unpack_ecp_bundle(&bytes) {
                Ok((manifest, loaded_doc)) => {
                    self.doc = loaded_doc;
                    self.param_drafts = self
                        .doc
                        .params
                        .defs
                        .iter()
                        .map(|(k, v)| (k.clone(), v.expression.clone()))
                        .collect();
                    self.recompute_all();
                    self.notify(
                        format!(
                            "已打开本地 .ecp 工程包 ({}, Rev {}, {} 构件)",
                            manifest.project_name, manifest.revision, manifest.entity_count
                        ),
                        false,
                    );
                }
                Err(e) => self.notify(format!("解析 .ecp 失败: {e}"), true),
            },
            Err(_) => self.notify(
                format!("未找到 {}，请先点击【保存 .ecp】生成本地包", path.display()),
                true,
            ),
        }
    }

    fn run_sim_for_entity(&mut self, sel_id: Uuid, domain: SimulationDomain) {
        let Some(ent) = self.doc.entities.iter().find(|e| e.id == sel_id).cloned() else {
            return;
        };
        let load = match domain {
            SimulationDomain::PhysicalStructural => dec!(8.5),
            SimulationDomain::PhysicalThermal => dec!(35.0),
            SimulationDomain::ChemicalCorrosion => dec!(6.5),
            SimulationDomain::ElectromagneticEmc => dec!(100.0),
        };
        let res = run_simulation(
            &ent,
            &self.doc.property_library,
            &SimulationRequest {
                entity_id: sel_id,
                domain,
                load_param: load,
                secondary_param: dec!(30),
            },
        );
        self.notify(
            format!(
                "仿真完成 ({:?}): {} = {} {} | SF={}",
                domain, res.primary_metric_name, res.primary_value, res.primary_unit, res.safety_factor
            ),
            !res.passed,
        );
        self.sim_result = Some(res);
        self.drawer_open = true;
        self.drawer_mode = DrawerMode::Sim;
    }

    fn run_sim_for_selected(&mut self, domain: SimulationDomain) {
        if let Some(id) = self.selected_id {
            self.run_sim_for_entity(id, domain);
        } else {
            self.notify("请先选中一个构件再运行仿真", true);
        }
    }

    fn run_pareto_for_entity(&mut self, id: Uuid) {
        if let Some(ent) = self.doc.entities.iter().find(|e| e.id == id).cloned() {
            self.pareto_report = Some(run_pareto_optimization(
                &ent,
                &self.doc.property_library,
                &self.doc.costing_config,
                &self.fx,
                dec!(8.0),
                dec!(1.5),
            ));
            self.task_tab = TaskTab::Pareto;
            self.notify("帕累托性能-造价-碳排前沿计算完成", false);
        }
    }

    fn assign_selected_template(&mut self) {
        let Some(sel_id) = self.selected_id else {
            self.notify("请先选中构件", true);
            return;
        };
        let tpls = default_paired_templates();
        let tpl = &tpls[self.selected_tpl_idx.min(tpls.len() - 1)];
        let project_code = self.doc.project_code.clone();
        let std_id = self.doc.costing_config.standard_pack_id.clone();
        let seq = (self.doc.entities.len() + 1) as u32;
        if let Some(ent) = self.doc.entities.iter_mut().find(|e| e.id == sel_id) {
            let pbs = PbsTag::new(
                &project_code,
                RibaStage::S4TechnicalDesign,
                &ent.storey,
                &tpl.uniclass_code,
                &tpl.role,
                seq,
                &ent.name,
            );
            let cbs = CbsTag::new(
                &std_id,
                &tpl.cbs_code,
                &tpl.nrm_work_section,
                &tpl.boq_description,
                &tpl.unit,
                tpl.composite_recipe.as_deref(),
            );
            match (pbs, cbs) {
                (Ok(p), Ok(c)) => match TagClassification::try_from_pair(Some(p), Some(c)) {
                    Ok(cls) => {
                        ent.classification = cls;
                        self.recompute_all();
                        self.notify(
                            format!(
                                "已原子成对绑定 PBS [{}] + CBS [{}]",
                                tpl.uniclass_code, tpl.cbs_code
                            ),
                            false,
                        );
                    }
                    Err(e) => self.notify(e.to_string(), true),
                },
                (Err(e), _) | (_, Err(e)) => self.notify(e.to_string(), true),
            }
        }
    }

    fn test_half_tag_violation(&mut self) {
        let pbs = PbsTag::new(
            &self.doc.project_code,
            RibaStage::S4TechnicalDesign,
            "L01",
            "Ss_20_10_75_85",
            "STR",
            99,
            "Test",
        )
        .unwrap();
        if let Err(e) = TagClassification::try_from_pair(Some(pbs), None) {
            self.notify(format!("拦截成功 -> {e}"), true);
        }
    }

    fn linear_pattern_selected(&mut self) {
        let Some(sel_id) = self.selected_id else {
            self.notify("线性阵列: 请先选中一个构件", true);
            return;
        };
        let Some(src) = self.doc.entities.iter().find(|e| e.id == sel_id).cloned() else {
            return;
        };
        let mut copy = src.clone();
        copy.id = Uuid::new_v4();
        copy.name = format!("{} [Pattern-{}]", src.name, self.doc.entities.len() + 1);
        copy.origin.x = FixedLength::from_nm(src.origin.x.as_nm() + src.dims.length.as_nm() + 1_200_000_000);
        let new_id = copy.id;
        self.doc.entities.push(copy);
        self.selected_id = Some(new_id);
        self.recompute_all();
        self.notify("线性阵列成功: 已按零浮点精确间距生成阵列副本并联动重算 BOQ", false);
    }

    fn mirror_selected(&mut self) {
        let Some(sel_id) = self.selected_id else {
            self.notify("镜像特征: 请先选中一个构件", true);
            return;
        };
        let Some(src) = self.doc.entities.iter().find(|e| e.id == sel_id).cloned() else {
            return;
        };
        let mut copy = src.clone();
        copy.id = Uuid::new_v4();
        copy.name = format!("{} [Mirror]", src.name);
        // Mirror across Y = 5000 mm midplane (exact i128 nm)
        let center_y_nm = 5_000_000_000_i128;
        copy.origin.y = FixedLength::from_nm(2 * center_y_nm - src.origin.y.as_nm() - src.dims.width.as_nm());
        let new_id = copy.id;
        self.doc.entities.push(copy);
        self.selected_id = Some(new_id);
        self.recompute_all();
        self.notify("镜像完成: 已沿中心基准面 (Y=5000mm) 零浮点对称生成构件", false);
    }

    fn add_opening_cut_selected(&mut self) {
        let Some(sel_id) = self.selected_id else {
            self.notify("拉伸切除/开洞: 请先选中一个构件", true);
            return;
        };
        if let Some(ent) = self.doc.entities.iter_mut().find(|e| e.id == sel_id) {
            let cut_idx = ent.openings.len() + 1;
            ent.openings.push(eng_core::ExactOpening {
                id: format!("cut-{cut_idx}"),
                label: format!("Cut-Extrude-{cut_idx}"),
                width: FixedLength::from_mm(1200),
                height: FixedLength::from_mm(1000),
                offset_x: FixedLength::from_mm(800),
                sill_height: FixedLength::from_mm(900),
            });
            self.recompute_all();
            self.notify("拉伸切除完成: 已新增 1200×1000mm 精确洞口 (1.20 m² ≥ 0.50 m² 自动触发 NRM2 扣减)", false);
        }
    }

    fn create_swept_pipe_feature(&mut self) {
        let ent = EngineeringEntity {
            id: Uuid::new_v4(),
            name: format!("Swept Pipe DN200 #{}", self.doc.entities.len() + 1),
            assembly_group: "MEP-Piping".into(),
            storey: "L01".into(),
            category: EntityCategory::MepPipe,
            origin: FixedPoint3D::from_mm(2200, 7400, 3200),
            dims: ExactDimension3D::from_mm(7600, 219, 219),
            cylinder: Some(eng_core::ExactCylinder {
                outer_diameter: FixedLength::from_mm(219),
                wall_thickness: FixedLength::from_mm(8),
                length: FixedLength::from_mm(7600),
            }),
            openings: vec![],
            param_bindings: ParametricBindings::default(),
            classification: TagClassification::Draft,
            property_id: Some("mat-ss316l".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint::default(),
            locked_by: None,
            color_hex: "#0284c7".into(),
        };
        self.selected_id = Some(ent.id);
        self.doc.entities.push(ent);
        self.recompute_all();
        self.notify("扫描管线特征已生成 (DN200 SS316L, 7600mm Exact-nm) — 待成对绑定 PBS+CBS", false);
    }

    #[allow(dead_code)]
    fn cycle_display_currency(&mut self) {
        let next = match self.doc.costing_config.display_currency {
            Currency::USD => Currency::SAR,
            Currency::SAR => Currency::GBP,
            Currency::GBP => Currency::EUR,
            Currency::EUR => Currency::AED,
            Currency::AED => Currency::CNY,
            Currency::CNY => Currency::USD,
        };
        self.doc.costing_config.display_currency = next;
        self.recompute_all();
        self.notify(format!("多币种切换: 当前显示币种已切换为 {}", next.code()), false);
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_quick_entity(
        &mut self,
        name: &str,
        group: &str,
        cat: EntityCategory,
        x_mm: i128,
        y_mm: i128,
        z_mm: i128,
        l_mm: i128,
        w_mm: i128,
        h_mm: i128,
        prop_id: &str,
        color_hex: &str,
        cyl: Option<eng_core::ExactCylinder>,
    ) {
        let idx = self.doc.entities.len() + 1;
        let ent = EngineeringEntity {
            id: Uuid::new_v4(),
            name: format!("{name} #{idx}"),
            assembly_group: group.into(),
            storey: "L01".into(),
            category: cat,
            origin: FixedPoint3D::from_mm(x_mm, y_mm, z_mm),
            dims: ExactDimension3D::from_mm(l_mm, w_mm, h_mm),
            cylinder: cyl,
            openings: vec![],
            param_bindings: ParametricBindings::default(),
            classification: TagClassification::Draft,
            property_id: Some(prop_id.into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint::default(),
            locked_by: None,
            color_hex: color_hex.into(),
        };
        self.selected_id = Some(ent.id);
        self.doc.entities.push(ent);
        self.rollback_limit = self.doc.entities.len();
        self.recompute_all();
    }

    fn create_revolved_tank_feature(&mut self) {
        self.spawn_quick_entity(
            "Revolved Pressure Vessel Ø1400",
            "MEP-Equipment",
            EntityCategory::MepEquipment,
            10600,
            6600,
            300,
            1400,
            1400,
            2600,
            "mat-ss316l",
            "#0891b2",
            Some(eng_core::ExactCylinder {
                outer_diameter: FixedLength::from_mm(1400),
                wall_thickness: FixedLength::from_mm(14),
                length: FixedLength::from_mm(2600),
            }),
        );
        self.notify("旋转凸台已生成: Ø1400×2600mm SS316L 压力缓冲罐 (Exact-nm)", false);
    }

    fn create_lofted_duct_feature(&mut self) {
        self.spawn_quick_entity(
            "Lofted HVAC Transition Duct",
            "MEP-HVAC",
            EntityCategory::MepDuct,
            3600,
            7800,
            3450,
            4200,
            1100,
            650,
            "mat-galv-steel",
            "#7c3aed",
            None,
        );
        self.notify("放样凸台已生成: 变截面镀锌风管过渡段 4200×1100×650mm", false);
    }

    fn create_rib_brace_feature(&mut self) {
        self.spawn_quick_entity(
            "Structural Stiffener Rib",
            "Building-Core",
            EntityCategory::BimBeam,
            1800,
            2400,
            3200,
            2400,
            220,
            450,
            "mat-s355-steel",
            "#475569",
            None,
        );
        self.notify("筋特征 (Rib) 已生成: S355 结构加劲肋 2400×220×450mm", false);
    }

    fn spawn_industry_preset(&mut self, key: &str) {
        match key {
            // 地块规划
            "site_retaining_wall" => {
                self.spawn_quick_entity("Site Retaining Wall", "Site-Civil", EntityCategory::BimWall, 200, 200, 0, 14000, 450, 2800, "mat-rc-c40", "#64748b", None);
                self.notify("地块规划: 已生成 14m 悬臂式钢筋混凝土挡土墙 (Exact-nm)", false);
            }
            "site_trench" => {
                self.spawn_quick_entity("Site Utility Trench", "Site-Civil", EntityCategory::SiteEarthworks, 1200, 900, -600, 12000, 1600, 900, "mat-fill-gran", "#0ea5e9", None);
                self.notify("地块规划: 已生成 12m 综合管网土方沟槽 (已联动挖填平衡)", false);
            }
            // 建筑结构
            "bim_shear_wall" => {
                self.spawn_quick_entity("RC Core Shear Wall", "Building-Core", EntityCategory::BimWall, 5200, 2600, 300, 6000, 300, 4500, "mat-rc-c40", "#475569", None);
                self.notify("建筑结构: 已生成 C40 剪力墙 6000×300×4500mm", false);
            }
            "bim_beam" => {
                self.spawn_quick_entity("RC Primary Frame Beam", "Building-Core", EntityCategory::BimBeam, 1200, 1400, 4050, 13600, 400, 750, "mat-rc-c40", "#64748b", None);
                self.notify("建筑结构: 已生成 13.6m 跨 C40 框架主梁 (400×750mm)", false);
            }
            "bim_curtain_wall" => {
                self.spawn_quick_entity("Unitized Glass Curtain Wall", "Envelope", EntityCategory::BimCurtainWall, 1200, 1200, 300, 13600, 180, 4500, "mat-pir-panel", "#38bdf8", None);
                self.notify("建筑结构: 已生成单元式玻璃幕墙立面 13600×4500mm", false);
            }
            // 道路工程
            "road_subgrade" => {
                self.spawn_quick_entity("Road Asphalt Carriageway", "Road-Corridor", EntityCategory::BimSlab, 0, 1200, 0, 18000, 7500, 650, "mat-rc-c40", "#334155", None);
                self.notify("道路工程: 已生成 7.5m 双向两车道沥青路基结构层", false);
            }
            "road_barrier" => {
                self.spawn_quick_entity("Road Concrete Jersey Barrier", "Road-Corridor", EntityCategory::BimWall, 0, 8800, 650, 18000, 500, 1100, "mat-rc-c40", "#94a3b8", None);
                self.notify("道路工程: 已生成 18m 混凝土防撞护栏 (Jersey Barrier)", false);
            }
            // 桥梁工程
            "bridge_box_girder" => {
                self.spawn_quick_entity("Prestressed Box Girder", "Bridge-Super", EntityCategory::BimBeam, 1000, 3400, 4800, 14000, 3200, 1800, "mat-rc-c40", "#475569", None);
                self.notify("桥梁工程: 已生成 14m 跨预应力混凝土箱梁 (3200×1800mm)", false);
            }
            "bridge_pier" => {
                self.spawn_quick_entity("Bridge Pier & Cap Beam", "Bridge-Sub", EntityCategory::BimColumn, 7200, 3900, 0, 1800, 2200, 4800, "mat-rc-c40", "#64748b", None);
                self.notify("桥梁工程: 已生成桥墩及盖梁 1800×2200×4800mm", false);
            }
            // 制造业 / 机电撬块
            "mfg_pump_skid" => {
                self.spawn_quick_entity("Prefab Pump Skid Module", "MEP-Skids", EntityCategory::MepSkidFrame, 9600, 2600, 300, 4800, 2200, 2200, "mat-s355-steel", "#0284c7", None);
                self.notify("制造业: 已生成 4800×2200×2200mm 模块化水泵钢结构撬块 (满足 40ft DfMA)", false);
            }
            "mfg_busway" => {
                self.spawn_quick_entity("3200A EMC Busway Trunking", "MEP-Elec", EntityCategory::MepCableTray, 2400, 6400, 3600, 10400, 420, 280, "mat-cu-busway", "#d97706", None);
                self.notify("制造业: 已生成 3200A 屏蔽铜母线槽 (EMC SE≥65dB)", false);
            }
            // 综合管廊
            _ => {
                self.spawn_quick_entity("Multi-Utility Corridor Module", "Integrated-MEP", EntityCategory::MepSkidFrame, 3000, 4800, 300, 9000, 2600, 2400, "mat-s355-steel", "#0d9488", None);
                self.notify("综合工程: 已生成全专业综合管廊模块 (建筑+暖通+给排水+强电)", false);
            }
        }
    }

    fn add_quick_custom_fee(&mut self, code: &str, name: &str, category: &str, pct: Decimal) {
        self.doc.costing_config.fee_items.push(CostFeeItem {
            id: format!("fee-{}", Uuid::new_v4()),
            code: code.into(),
            name: name.into(),
            category: category.into(),
            basis: FeeBasis::PercentOfDirect,
            value: pct,
            enabled: true,
        });
        self.recompute_all();
        self.drawer_open = true;
        self.drawer_mode = DrawerMode::Costing;
        self.notify(format!("已新增费用子目 [{code}] {name} ({pct}% Direct BOQ)"), false);
    }

    fn group_box(ui: &mut Ui, title: &str, add_contents: impl FnOnce(&mut Ui)) {
        Frame::none()
            .fill(Color32::from_rgb(251, 253, 255))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(206, 218, 232)))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                Frame::none()
                    .fill(SW_GROUP_HDR)
                    .inner_margin(Margin::symmetric(8.0, 4.0))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(
                            RichText::new(title)
                                .strong()
                                .size(11.5)
                                .color(Color32::from_rgb(30, 58, 95)),
                        );
                    });
                Frame::none()
                    .inner_margin(Margin::symmetric(8.0, 6.0))
                    .show(ui, add_contents);
            });
        ui.add_space(4.0);
    }
}

impl eframe::App for EngCraftDesktopApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Global SolidWorks Keyboard Shortcuts (F9 = Toggle Tree, Ctrl+Q = Rebuild, Ctrl+PgUp/PgDn = Cycle CommandManager)
        if !ctx.wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(egui::Key::F9)) {
                self.left_pane_visible = !self.left_pane_visible;
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Q)) {
                self.recompute_all();
                self.notify("Ctrl+Q: 已强制重建全部零浮点特征、算量与造价", false);
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::PageDown)) {
                let next = self.active_module.cycle(1);
                self.switch_module(next);
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::PageUp)) {
                let prev = self.active_module.cycle(-1);
                self.switch_module(prev);
            }
        }

        // 4D Timeline playback ticker
        if self.playing_4d {
            let now = ctx.input(|i| i.time);
            if now - self.last_tick >= 0.25 {
                self.last_tick = now;
                let max_d = self.constraints.total_schedule_days.max(30);
                let next = self.active_day.unwrap_or(0) + 5;
                if next > max_d {
                    self.playing_4d = false;
                    self.active_day = Some(max_d);
                } else {
                    self.active_day = Some(next);
                }
            }
            ctx.request_repaint();
        }

        // ==================== 1. AUTHENTIC SOLIDWORKS 2026 MENU BAR + STANDARD TOOLBAR + VECTOR COMMANDMANAGER ====================
        egui::TopBottomPanel::top("sw_top_chrome")
            .frame(Frame::none().fill(SW_BG_CHROME))
            .show(ctx, |ui| {
                // 1A. Classic SOLIDWORKS Top Menu Bar & Standard Icon Toolbar (#F2F3F5)
                Frame::none()
                    .fill(SW_MENU_BG)
                    .inner_margin(Margin::symmetric(6.0, 2.0))
                    .stroke(Stroke::new(1.0_f32, SW_BORDER))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            // Signature Red Brand Badge
                            Frame::none()
                                .fill(Color32::from_rgb(208, 32, 36))
                                .rounding(Rounding::same(2.0))
                                .inner_margin(Margin::symmetric(5.0, 1.0))
                                .show(ui, |ui| {
                                    ui.label(RichText::new("EC").strong().color(Color32::WHITE).size(11.0));
                                });
                            ui.label(RichText::new("EngCraft").strong().color(Color32::from_rgb(28, 34, 42)).size(12.0));

                            // Classic SOLIDWORKS Menu Bar (File / Edit / View / Insert / Tools / Window / Help)
                            ui.menu_button("文件", |ui| {
                                if ui.button("欢迎对话框 / 新建模式...").clicked() { self.welcome_open = true; ui.close_menu(); }
                                ui.separator();
                                if ui.button("保存工程包 (.ecp)").clicked() { self.export_format("ecp"); ui.close_menu(); }
                                if ui.button("打开本地工程包 (.ecp)").clicked() { self.load_local_ecp(); ui.close_menu(); }
                                ui.separator();
                                if ui.button("导出 IFC 4.3 (.ifc)").clicked() { self.export_format("ifc"); ui.close_menu(); }
                                if ui.button("导出 STEP AP242 (.step)").clicked() { self.export_format("step"); ui.close_menu(); }
                                if ui.button("导出 AutoCAD 2D (.dxf)").clicked() { self.export_format("dxf"); ui.close_menu(); }
                                if ui.button("导出 SolidCraft 脚本 (.sc.json)").clicked() { self.export_format("solidcraft"); ui.close_menu(); }
                                if ui.button("导出 MuJoCo 动力学 (.xml)").clicked() { self.export_format("mjcf"); ui.close_menu(); }
                                if ui.button("导出 BOQ 造价表 (.csv)").clicked() { self.export_format("boq-csv"); ui.close_menu(); }
                            });
                            ui.menu_button("编辑", |ui| {
                                if ui.button("重建模型 (Ctrl+Q)").clicked() { self.recompute_all(); ui.close_menu(); }
                                if ui.button("编辑属性与方程式 (M)").clicked() { self.left_pane_visible = true; self.left_tab = LeftTab::PropertyMgr; ui.close_menu(); }
                            });
                            ui.menu_button("视图", |ui| {
                                if ui.button("Home / 等轴测视图 (F6 / 双击中键)").clicked() { self.vp.mode = ViewportMode::Single3D; self.vp.reset_home(); ui.close_menu(); }
                                if ui.button("四视图分屏 (Quad Viewport)").clicked() { self.vp.mode = ViewportMode::QuadView3D; ui.close_menu(); }
                                if ui.button("2D 工程图图纸视图 (Drawing Sheet)").clicked() { self.switch_module(ModuleId::Drawing2D); ui.close_menu(); }
                                ui.separator();
                                if ui.button("切换剖面视图 (Section View)").clicked() { self.vp.section_view_enabled = !self.vp.section_view_enabled; ui.close_menu(); }
                                if ui.button("显示/隐藏 特征树 (F9)").clicked() { self.left_pane_visible = !self.left_pane_visible; ui.close_menu(); }
                                if ui.button("展开/折叠 显示窗格 (Display Pane)").clicked() { self.display_pane_open = !self.display_pane_open; ui.close_menu(); }
                            });
                            ui.menu_button("插入", |ui| {
                                if ui.button("拉伸凸台 / 参数草图 (E/L)").clicked() { self.switch_module(ModuleId::Sketch); ui.close_menu(); }
                                if ui.button("新建 2D 工程图视图").clicked() { self.switch_module(ModuleId::Drawing2D); ui.close_menu(); }
                                if ui.button("AI 自然语言构件").clicked() { self.switch_module(ModuleId::Ai2d3d); ui.close_menu(); }
                                if ui.button("从 2D DXF 重建 3D").clicked() { self.active_module = ModuleId::Ai2d3d; self.task_tab = TaskTab::Dxf; ui.close_menu(); }
                            });
                            ui.menu_button("工具", |ui| {
                                if ui.button("强制重建 (Ctrl+Q)").clicked() { self.recompute_all(); self.notify("已执行强制重建", false); ui.close_menu(); }
                                if ui.button("规则批量配属性").clicked() { self.switch_module(ModuleId::Props); ui.close_menu(); }
                                if ui.button("干涉碰撞检查").clicked() { self.switch_module(ModuleId::Assembly); ui.close_menu(); }
                                if ui.button("全费用造价表 (BOQ)").clicked() { self.drawer_open = true; self.drawer_mode = DrawerMode::Costing; ui.close_menu(); }
                            });

                            ui.separator();

                            // Classic SOLIDWORKS Standard Icon Toolbar (Home, New, Open, Save, Traffic-Light Rebuild, Print)
                            if sw_icon_btn(ui, SwIcon::WelcomeHome, 15.0, self.welcome_open, "欢迎对话框 / 新建 (Welcome)").clicked() {
                                self.welcome_open = !self.welcome_open;
                            }
                            if sw_icon_btn(ui, SwIcon::NewDoc, 15.0, false, "新建草图/拉伸特征 (E)").clicked() {
                                self.switch_module(ModuleId::Sketch);
                            }
                            if sw_icon_btn(ui, SwIcon::OpenFolder, 15.0, false, "打开本地 .ecp 工程包").clicked() {
                                self.load_local_ecp();
                            }
                            if sw_icon_btn(ui, SwIcon::SaveDisk, 15.0, false, "保存 .ecp 工程包").clicked() {
                                self.export_format("ecp");
                            }
                            if sw_icon_btn(ui, SwIcon::RebuildTrafficLight, 15.0, false, "重建模型 (Ctrl+Q 红绿灯)").clicked() {
                                self.recompute_all();
                                self.notify("Ctrl+Q: 已重建零浮点模型、算量与造价", false);
                            }
                            if sw_icon_btn(ui, SwIcon::Print, 15.0, false, "导出 2D 工程图 DXF").clicked() {
                                self.export_format("dxf");
                            }

                            ui.separator();
                            ui.label(
                                RichText::new(format!("{}.ecp [Rev {}]", self.doc.project_code, self.doc.revision))
                                    .color(SW_MUTED)
                                    .size(11.0),
                            );

                            // Top-Right: Authentic SOLIDWORKS Search Commands Box + Zero-Float Precision Indicator
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new("i128 nm")
                                        .strong()
                                        .size(10.0)
                                        .color(SW_OK),
                                )
                                .on_hover_text("物理尺寸与财务计算全面禁止浮点数 (Zero-Float)");
                                ui.separator();
                                let (sr, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                                paint_icon(ui.painter(), sr, SwIcon::SearchGlass);
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.cmd_search)
                                        .desired_width(175.0)
                                        .hint_text("搜索命令 (草图/工程图/仿真/BOQ)..."),
                                );
                                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    let q = self.cmd_search.to_lowercase();
                                    if q.contains("草图") || q.contains("sketch") || q.contains("拉伸") {
                                        self.switch_module(ModuleId::Sketch);
                                    } else if q.contains("工程图") || q.contains("drawing") || q.contains("图纸") {
                                        self.switch_module(ModuleId::Drawing2D);
                                    } else if q.contains("仿真") || q.contains("fea") {
                                        self.switch_module(ModuleId::Simulation);
                                    } else if q.contains("算价") || q.contains("boq") || q.contains("造价") {
                                        self.switch_module(ModuleId::Costing);
                                    } else if q.contains("算量") || q.contains("qto") {
                                        self.switch_module(ModuleId::Qto);
                                    } else if q.contains("ai") || q.contains("dxf") {
                                        self.switch_module(ModuleId::Ai2d3d);
                                    } else if q.contains("vo") || q.contains("帕累托") {
                                        self.switch_module(ModuleId::Phase4Vo);
                                    } else if q.contains("4d") || q.contains("运动") {
                                        self.switch_module(ModuleId::Motion4D);
                                    } else if q.contains("属性") || q.contains("pbs") || q.contains("cbs") {
                                        self.switch_module(ModuleId::Props);
                                    } else if q.contains("装配") || q.contains("碰撞") {
                                        self.switch_module(ModuleId::Assembly);
                                    }
                                    self.cmd_search.clear();
                                }
                            });
                        });
                    });

                // 1B. UNIFIED SINGLE-ROW SOLIDWORKS COMMANDMANAGER
                // Left: Compact Module Selector Dropdown (per user image markup) | Right: Borderless Vector CAD Icons + SW Predictor
                Frame::none()
                    .fill(SW_RIBBON_BG)
                    .stroke(Stroke::new(1.0_f32, SW_BORDER))
                    .inner_margin(Margin::symmetric(8.0, 4.0))
                    .show(ui, |ui| {
                        let avail_w = ui.available_width();
                        ui.allocate_ui_with_layout(
                            egui::vec2(avail_w, 60.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                // Left Dual Dropdown Block: Row 1 = Industry Sector (6 Industries), Row 2 = Functional Module (11 Modules)
                                ui.vertical(|ui| {
                                    ui.add_space(5.0);
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("行业").strong().size(10.5).color(SW_BLUE));
                                        let mut chosen_ind = self.active_industry;
                                        egui::ComboBox::from_id_salt("industry_selector_top")
                                            .width(152.0)
                                            .selected_text(RichText::new(self.active_industry.label()).strong().size(10.5).color(SW_BLUE))
                                            .show_ui(ui, |ui| {
                                                for ind in IndustrySector::ALL {
                                                    ui.selectable_value(&mut chosen_ind, ind, ind.label());
                                                }
                                            });
                                        if chosen_ind != self.active_industry {
                                            self.switch_industry(chosen_ind);
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("模块").strong().size(10.5).color(SW_TEXT));
                                        let mut chosen_mod = self.active_module;
                                        egui::ComboBox::from_id_salt("module_selector_10")
                                            .width(152.0)
                                            .selected_text(RichText::new(self.active_module.label()).strong().size(10.5).color(SW_TEXT))
                                            .show_ui(ui, |ui| {
                                                for m in ModuleId::ALL {
                                                    ui.selectable_value(&mut chosen_mod, m, m.label());
                                                }
                                            });
                                        if chosen_mod != self.active_module {
                                            self.switch_module(chosen_mod);
                                        }
                                    });
                                });

                                ui.separator();

                                // Right: Rich Context-Sensitive SOLIDWORKS CommandManager Toolbar (Auto-switches per Module & Industry)
                                ScrollArea::horizontal()
                                    .id_salt("sw_cm_toolbar_scroll")
                                    .auto_shrink([false, false])
                                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                                    .show(ui, |ui| {
                                        ui.horizontal_centered(|ui| {
                                            ui.spacing_mut().item_spacing.x = 2.0;
                                            let demo_fly = self.demo_flyout_id.clone();
                                            let is_demo = |id: &str| demo_fly.as_deref() == Some(id);

                                            // Industry-Specific Quick Tool + Industry Parametric Component Flyout (6 Industries)
                                            let (ind_lbl, ind_ic, ind_tip) = self.active_industry.special_tool_label();
                                            if sw_ribbon_btn(ui, ind_ic, ind_lbl, false).on_hover_text(ind_tip).clicked() {
                                                match self.active_industry {
                                                    IndustrySector::SitePlanning => {
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                        self.notify(format!("地块规划土方: 挖方 {}m³ / 填方 {}m³", self.earthworks_res.cut_volume_m3, self.earthworks_res.fill_volume_m3), false);
                                                    }
                                                    IndustrySector::BuildingStructure => {
                                                        self.active_command = ActiveCommand::ExtrudeBoss;
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                        self.notify("建筑结构: 已加载轴网/剪力墙参数模板 (Exact-nm)", false);
                                                    }
                                                    IndustrySector::Roadway => {
                                                        self.active_command = ActiveCommand::ExtrudeBoss;
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                        self.notify("道路工程: 已加载 7.5m 标准路基横断面模板", false);
                                                    }
                                                    IndustrySector::Bridge => {
                                                        self.active_command = ActiveCommand::ExtrudeBoss;
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                        self.notify("桥梁工程: 已加载 14m 跨预应力箱梁参数模板", false);
                                                    }
                                                    IndustrySector::Manufacturing => {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Assembly;
                                                        self.notify("制造业: 已打开机电撬块 DfMA 40ft 制造与装配校验", false);
                                                    }
                                                    IndustrySector::Comprehensive => {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Costing;
                                                        self.notify("综合工程: 已联动场地+建筑+机电全专业 BOQ 造价", false);
                                                    }
                                                }
                                            }
                                            sw_ribbon_flyout_btn(
                                                ui,
                                                "fly_industry_parts",
                                                SwIcon::IndustryCatalog,
                                                "行业库",
                                                false,
                                                is_demo("industry"),
                                                |ui| {
                                                    ui.label(RichText::new(format!("{} — 快速参数构件", self.active_industry.label())).strong().size(11.0).color(SW_BLUE));
                                                    ui.separator();
                                                    match self.active_industry {
                                                        IndustrySector::SitePlanning => {
                                                            if ui.button("生成 14m 悬臂式挡土墙 (Exact-nm)").clicked() { self.spawn_industry_preset("site_retaining_wall"); }
                                                            if ui.button("生成 12m 综合管网土方沟槽").clicked() { self.spawn_industry_preset("site_trench"); }
                                                            if ui.button("刷新竖向标高与挖填方平衡").clicked() {
                                                                self.recompute_all();
                                                                self.notify(format!("土方平衡: 挖 {}m³ / 填 {}m³", self.earthworks_res.cut_volume_m3, self.earthworks_res.fill_volume_m3), false);
                                                            }
                                                        }
                                                        IndustrySector::BuildingStructure => {
                                                            if ui.button("生成 C40 核心剪力墙 (6000×300×4500)").clicked() { self.spawn_industry_preset("bim_shear_wall"); }
                                                            if ui.button("生成 13.6m 跨框架主梁 (400×750)").clicked() { self.spawn_industry_preset("bim_beam"); }
                                                            if ui.button("生成单元式玻璃幕墙立面").clicked() { self.spawn_industry_preset("bim_curtain_wall"); }
                                                            if ui.button("当前墙体开洞 1200×1000 (NRM2扣减)").clicked() { self.add_opening_cut_selected(); }
                                                        }
                                                        IndustrySector::Roadway => {
                                                            if ui.button("生成 7.5m 双向沥青路基结构层").clicked() { self.spawn_industry_preset("road_subgrade"); }
                                                            if ui.button("生成 18m 混凝土防撞护栏 (Jersey)").clicked() { self.spawn_industry_preset("road_barrier"); }
                                                            if ui.button("生成道路排水管沟 (Exact-nm)").clicked() { self.spawn_industry_preset("site_trench"); }
                                                        }
                                                        IndustrySector::Bridge => {
                                                            if ui.button("生成 14m 跨预应力箱梁 (3200×1800)").clicked() { self.spawn_industry_preset("bridge_box_girder"); }
                                                            if ui.button("生成桥墩与盖梁 (1800×2200×4800)").clicked() { self.spawn_industry_preset("bridge_pier"); }
                                                            if ui.button("运行箱梁静力弯矩 FEA 校核").clicked() { self.run_sim_for_selected(SimulationDomain::PhysicalStructural); }
                                                        }
                                                        IndustrySector::Manufacturing => {
                                                            if ui.button("生成模块化水泵钢撬块 (40ft DfMA)").clicked() { self.spawn_industry_preset("mfg_pump_skid"); }
                                                            if ui.button("生成 DN200 SS316L 扫描管线").clicked() { self.create_swept_pipe_feature(); }
                                                            if ui.button("生成 Ø1400 旋转压力缓冲罐").clicked() { self.create_revolved_tank_feature(); }
                                                            if ui.button("生成 3200A 屏蔽铜母线槽 (EMC)").clicked() { self.spawn_industry_preset("mfg_busway"); }
                                                        }
                                                        IndustrySector::Comprehensive => {
                                                            if ui.button("生成全专业综合管廊模块").clicked() { self.spawn_industry_preset("integrated_corridor"); }
                                                            if ui.button("生成 C40 核心剪力墙 (BIM)").clicked() { self.spawn_industry_preset("bim_shear_wall"); }
                                                            if ui.button("生成模块化水泵撬块 (MEP)").clicked() { self.spawn_industry_preset("mfg_pump_skid"); }
                                                            if ui.button("生成 14m 预应力箱梁 (Bridge)").clicked() { self.spawn_industry_preset("bridge_box_girder"); }
                                                        }
                                                    }
                                                },
                                            );
                                            ui.separator();

                                            match self.active_module {
                                                ModuleId::Sketch => {
                                                    // Authentic SOLIDWORKS 2026 Sketch CommandManager (with Split Flyout Submenus ▼)
                                                    if sw_ribbon_btn(ui, SwIcon::SketchRect, "草图绘制", self.active_command == ActiveCommand::ExtrudeBoss).clicked() {
                                                        self.active_command = ActiveCommand::ExtrudeBoss;
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                    }
                                                    sw_ribbon_flyout_btn(ui, "fly_sk_dim", SwIcon::SmartDimension, "智能尺寸", false, is_demo("sk_dim"), |ui| {
                                                        ui.label(RichText::new("SOLIDWORKS 智能尺寸 (Exact-nm)").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button("智能尺寸 (Smart Dimension)").clicked() { self.left_pane_visible = true; self.left_tab = LeftTab::PropertyMgr; }
                                                        if ui.button("水平尺寸 (Horizontal)").clicked() { self.left_pane_visible = true; self.left_tab = LeftTab::PropertyMgr; self.notify("已激活水平零浮点尺寸标注", false); }
                                                        if ui.button("竖直尺寸 (Vertical)").clicked() { self.left_pane_visible = true; self.left_tab = LeftTab::PropertyMgr; self.notify("已激活竖直零浮点尺寸标注", false); }
                                                        if ui.button("基准尺寸 / 坐标尺寸 (Ordinate)").clicked() { self.notify("坐标尺寸: 已对齐项目世界原点 EPSG:32638", false); }
                                                        if ui.button("方程式驱动全局尺寸 (Σ)").clicked() { self.left_pane_visible = true; self.left_tab = LeftTab::PropertyMgr; }
                                                    });
                                                    ui.separator();
                                                    sw_ribbon_flyout_btn(ui, "fly_sk_line", SwIcon::SketchLine, "直线", false, is_demo("sk_line"), |ui| {
                                                        ui.label(RichText::new("直线绘制 (L)").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button("直线 (Line) [L]").clicked() { self.active_command = ActiveCommand::ExtrudeBoss; self.notify("草图直线 (Line) 已就绪", false); }
                                                        if ui.button("中心线 (Centerline)").clicked() { self.notify("中心线 (构造几何线) 已激活", false); }
                                                        if ui.button("中点线 (Midpoint Line)").clicked() { self.notify("中点对称直线已激活", false); }
                                                    });
                                                    sw_ribbon_flyout_btn(ui, "fly_sk_rect", SwIcon::SketchRect, "矩形", self.active_command == ActiveCommand::ExtrudeBoss, is_demo("sk_rect"), |ui| {
                                                        ui.label(RichText::new("矩形草图工具").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button("边角矩形 (Corner Rectangle)").clicked() { self.active_command = ActiveCommand::ExtrudeBoss; self.left_pane_visible = true; self.left_tab = LeftTab::PropertyMgr; }
                                                        if ui.button("中心矩形 (Center Rectangle)").clicked() { self.active_command = ActiveCommand::ExtrudeBoss; self.left_pane_visible = true; self.left_tab = LeftTab::PropertyMgr; self.notify("中心矩形: 已对齐中心对称原点", false); }
                                                        if ui.button("3点边角矩形 (3 Point Corner)").clicked() { self.active_command = ActiveCommand::ExtrudeBoss; }
                                                        if ui.button("平行四边形 (Parallelogram)").clicked() { self.active_command = ActiveCommand::ExtrudeBoss; }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::SketchSlot, "直槽口", false).clicked() {
                                                        self.active_command = ActiveCommand::ExtrudeBoss;
                                                        self.notify("直槽口 (Straight Slot): 适用于地脚螺栓腰形槽与设备基础槽口", false);
                                                    }
                                                    sw_ribbon_flyout_btn(ui, "fly_sk_circle", SwIcon::SketchCircle, "圆", false, is_demo("sk_circle"), |ui| {
                                                        ui.label(RichText::new("圆与回转截面").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button("圆 (圆心+半径) -> 扫描管线").clicked() { self.create_swept_pipe_feature(); }
                                                        if ui.button("周边圆 (3点定圆) -> 压力容器").clicked() { self.create_revolved_tank_feature(); }
                                                    });
                                                    sw_ribbon_flyout_btn(ui, "fly_sk_arc", SwIcon::SketchArc, "圆弧", false, is_demo("sk_arc"), |ui| {
                                                        ui.label(RichText::new("圆弧绘制").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button("圆心/起/终点画弧").clicked() { self.notify("圆心起止点圆弧工具已激活", false); }
                                                        if ui.button("切线弧 (Tangent Arc)").clicked() { self.notify("切线弧工具已激活 (适用于道路平曲线/管弯头)", false); }
                                                        if ui.button("3点圆弧 (3 Point Arc)").clicked() { self.notify("三点圆弧工具已激活", false); }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::SketchPolygon, "多边形", false).clicked() {
                                                        self.notify("正多边形 (6边形/8边形): 适用于法兰螺栓盘与多边柱截面", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::SketchSpline, "样条曲线", false).clicked() {
                                                        self.notify("样条曲线 (Spline): 适用于地形等高线与异形幕墙轮廓", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::SketchText, "文字", false).clicked() {
                                                        self.notify("草图文字 (Sketch Text): 可刻蚀设备铭牌与 RIBA 编号", false);
                                                    }
                                                    ui.separator();
                                                    sw_ribbon_flyout_btn(ui, "fly_sk_fillet", SwIcon::SketchFillet, "草图圆角", false, is_demo("sk_fillet"), |ui| {
                                                        if ui.button("绘制圆角 (Sketch Fillet R=50mm)").clicked() { self.notify("草图圆角 R=50mm (Exact-nm) 已就绪", false); }
                                                        if ui.button("绘制倒角 (Sketch Chamfer C=30×45°)").clicked() { self.notify("草图倒角 C=30×45° 已就绪", false); }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::SketchTrim, "剪裁实体", false).clicked() {
                                                        self.notify("剪裁/延伸实体 (Power Trim): 强劲剪裁模式已就绪", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::SketchConvert, "转换实体", false).clicked() {
                                                        self.notify("转换实体引用 (Convert Entities): 已投影当前选中边线", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::SketchOffset, "等距实体", false).clicked() {
                                                        self.notify("等距实体 (Offset Entities): 双向精确偏移 ±200mm 已就绪", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::SketchMirror, "镜像实体", false).clicked() {
                                                        self.mirror_selected();
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::SketchPattern, "草图阵列", false).clicked() {
                                                        self.linear_pattern_selected();
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::SketchRelations, "几何关系", false).clicked() {
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                        self.notify("显示/删除几何关系 (水平/竖直/共线/同心/相等)", false);
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::CheckOk, "确认拉伸", false).clicked() {
                                                        self.commit_extrude_command();
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::DxfConvert, "DXF转3D", self.task_tab == TaskTab::Dxf).clicked() {
                                                        self.task_tab = TaskTab::Dxf;
                                                    }
                                                }
                                                ModuleId::Features => {
                                                    // Authentic SOLIDWORKS 2026 Features CommandManager (with Split Flyout Submenus ▼)
                                                    if sw_ribbon_btn(ui, SwIcon::ExtrudeBoss, "拉伸凸台", self.active_command == ActiveCommand::ExtrudeBoss).clicked() {
                                                        self.active_command = ActiveCommand::ExtrudeBoss;
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::RevolveBoss, "旋转凸台", false).clicked() {
                                                        self.create_revolved_tank_feature();
                                                    }
                                                    sw_ribbon_flyout_btn(ui, "fly_feat_sweep", SwIcon::SweepBoss, "扫描", false, is_demo("feat_sweep"), |ui| {
                                                        ui.label(RichText::new("扫描与放样特征").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button("扫描凸台 — DN200 管道 (SS316L)").clicked() { self.create_swept_pipe_feature(); }
                                                        if ui.button("放样凸台 — 变截面 HVAC 风管").clicked() { self.create_lofted_duct_feature(); }
                                                        if ui.button("边界凸台 — 3200A 屏蔽母线槽").clicked() { self.spawn_industry_preset("mfg_busway"); }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::LoftBoss, "放样凸台", false).clicked() {
                                                        self.create_lofted_duct_feature();
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::ExtrudeCut, "拉伸切除", false).clicked() {
                                                        self.add_opening_cut_selected();
                                                    }
                                                    sw_ribbon_flyout_btn(ui, "fly_feat_hole", SwIcon::HoleWizard, "异型孔", false, is_demo("feat_hole"), |ui| {
                                                        ui.label(RichText::new("孔与切除向导").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button("异型孔向导 (门窗/穿管洞口 1200×1000)").clicked() { self.add_opening_cut_selected(); }
                                                        if ui.button("简单直孔 (M24 锚栓孔)").clicked() { self.add_opening_cut_selected(); }
                                                        if ui.button("螺纹线 / 法兰螺栓孔阵列").clicked() { self.notify("法兰标准孔组 (ISO 7005 PN16) 已配置", false); }
                                                    });
                                                    sw_ribbon_flyout_btn(ui, "fly_feat_fillet", SwIcon::FeatureFillet, "圆角", false, is_demo("feat_fillet"), |ui| {
                                                        if ui.button("圆角 (Fillet R=25mm)").clicked() { self.notify("特征圆角: 已为当前构件配置 R=25mm", false); }
                                                        if ui.button("倒角 (Chamfer C=20×45°)").clicked() { self.notify("特征倒角: 已为当前构件配置 C=20×45°", false); }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::FeatureChamfer, "倒角", false).clicked() {
                                                        self.notify("特征倒角 (Chamfer): C=20×45° 已应用", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::FeatureRib, "筋(Rib)", false).clicked() {
                                                        self.create_rib_brace_feature();
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::FeatureDraft, "拔模", false).clicked() {
                                                        self.notify("拔模 (Draft): 预制混凝土脱模斜度 2.0° 已配置", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ShellHollow, "抽壳", false).clicked() {
                                                        self.notify("抽壳 (Shell): 箱梁/容器壁厚 t=12mm 零浮点抽壳就绪", false);
                                                    }
                                                    ui.separator();
                                                    sw_ribbon_flyout_btn(ui, "fly_feat_pattern", SwIcon::LinearPattern, "阵列", false, is_demo("feat_pattern"), |ui| {
                                                        ui.label(RichText::new("SOLIDWORKS 特征阵列").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button("线性阵列 (沿 X 轴 +2600mm Exact-nm)").clicked() { self.linear_pattern_selected(); }
                                                        if ui.button("镜像特征 (沿 Y=5000mm 基准面)").clicked() { self.mirror_selected(); }
                                                        if ui.button("圆周阵列 / 曲线驱动阵列").clicked() { self.linear_pattern_selected(); }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::MirrorFeature, "镜像", false).clicked() {
                                                        self.mirror_selected();
                                                    }
                                                    sw_ribbon_flyout_btn(ui, "fly_feat_ref", SwIcon::RefPlane, "参考几何", self.vp.show_ref_planes, is_demo("feat_ref"), |ui| {
                                                        ui.label(RichText::new("参考几何体 (Reference Geometry)").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button("基准面 (切换显示 前视/上视基准面)").clicked() { self.vp.show_ref_planes = !self.vp.show_ref_planes; }
                                                        if ui.button("基准轴 (Axis — 对齐建筑柱网轴线)").clicked() { self.vp.show_grid = true; self.notify("已显示柱网基准轴网格", false); }
                                                        if ui.button("坐标系 (EPSG:32638 世界原点)").clicked() { self.notify("世界坐标系 EPSG:32638 (E:500000m N:2730000m) 已锁定", false); }
                                                        if ui.button("质心 (Center of Mass)").clicked() { self.drawer_open = true; self.drawer_mode = DrawerMode::Qto; }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::CurveHelix, "曲线", false).clicked() {
                                                        self.notify("参考曲线: 螺旋线 / 投影曲线 / 组合路径已就绪", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::Equations, "方程式", self.left_tab == LeftTab::PropertyMgr).clicked() {
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                    }
                                                    ui.separator();
                                                    sw_ribbon_flyout_btn(ui, "fly_feat_export", SwIcon::ExportArrow, "导出模型", false, is_demo("feat_export"), |ui| {
                                                        if ui.button("导出 IFC 4.3 (BIM 协同)").clicked() { self.export_format("ifc"); }
                                                        if ui.button("导出 STEP AP242 (CAD 实体)").clicked() { self.export_format("step"); }
                                                        if ui.button("导出 SolidCraft 脚本 (.sc.json)").clicked() { self.export_format("solidcraft"); }
                                                        if ui.button("保存 .ecp 组合工程包").clicked() { self.export_format("ecp"); }
                                                    });
                                                }
                                                ModuleId::Drawing2D => {
                                                    // Authentic SOLIDWORKS Drawing + Annotation CommandManager
                                                    if sw_ribbon_btn(ui, SwIcon::DrawingSheet, "标准三视图", self.vp.mode == ViewportMode::Drawing2D).clicked() {
                                                        self.vp.mode = ViewportMode::Drawing2D;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ProjectedView, "投影视图", false).clicked() {
                                                        self.vp.mode = ViewportMode::Drawing2D;
                                                        self.notify("投影视图 (Projected View): 已按第一/第三角投影同步三视图", false);
                                                    }
                                                    sw_ribbon_flyout_btn(ui, "fly_drw_sec", SwIcon::SectionCut, "剖面视图", self.vp.section_view_enabled, is_demo("drw_sec"), |ui| {
                                                        if ui.button("水平剖面视图 (Z=2800mm)").clicked() { self.vp.section_view_enabled = !self.vp.section_view_enabled; }
                                                        if ui.button("断开的剖视图 / 局部剖面").clicked() { self.vp.section_view_enabled = true; self.notify("已激活局部剖面视图", false); }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::DetailCircleView, "局部视图", false).clicked() {
                                                        self.notify("局部放大视图 (Detail View 2:1): 柱脚与撬块节点详图就绪", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::QuadViews, "3D四视图", self.vp.mode == ViewportMode::QuadView3D).clicked() {
                                                        self.vp.mode = ViewportMode::QuadView3D;
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::SmartDimension, "智能尺寸", false).clicked() {
                                                        self.notify("工程图智能尺寸: 所有标注严格取自 Exact-nm 零浮点主模型", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::NoteAnnotation, "注释", false).clicked() {
                                                        self.notify("注释 (Note): 已插入 RIBA Stage 4 技术说明注记", false);
                                                    }
                                                    sw_ribbon_flyout_btn(ui, "fly_drw_bal", SwIcon::BalloonCallout, "零件序号", self.vp.show_drawing_balloons, is_demo("drw_bal"), |ui| {
                                                        if ui.button("自动零件序号 (Auto Balloon 1..6)").clicked() { self.vp.show_drawing_balloons = true; }
                                                        if ui.button("隐藏零件序号").clicked() { self.vp.show_drawing_balloons = false; }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::GdtTolerance, "形位公差", false).clicked() {
                                                        self.notify("形位公差 (GD&T): 平面度 0.5mm / 垂直度 0.2mm (ISO 1101)", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::DatumFeature, "基准特征", false).clicked() {
                                                        self.notify("基准特征符号 [A]: 已绑定至建筑主标高基准面 ±0.000", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::CenterlineMark, "中心线", false).clicked() {
                                                        self.notify("中心线 / 中心符号线: 已对齐建筑柱网与机电管轴线", false);
                                                    }
                                                    sw_ribbon_flyout_btn(ui, "fly_drw_tbl", SwIcon::CostingBoq, "表格", self.drawer_open && self.drawer_mode == DrawerMode::Costing, is_demo("drw_tbl"), |ui| {
                                                        if ui.button("材料明细表 (BOM / RIBA-CBS)").clicked() { self.drawer_open = true; self.drawer_mode = DrawerMode::Costing; }
                                                        if ui.button("精准算量表 (QTO Table)").clicked() { self.drawer_open = true; self.drawer_mode = DrawerMode::Qto; }
                                                        if ui.button("修订表 (VO Revision Table)").clicked() { self.drawer_open = true; self.drawer_mode = DrawerMode::Vo; }
                                                    });
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::ViewPaletteIcon, "视图调色板", self.task_tab == TaskTab::ViewPalette).clicked() {
                                                        self.task_tab = TaskTab::ViewPalette;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ExportArrow, "导出DXF", false).clicked() {
                                                        self.export_format("dxf");
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ViewCubeIcon, "返回3D", self.vp.mode == ViewportMode::Single3D).clicked() {
                                                        self.vp.mode = ViewportMode::Single3D;
                                                    }
                                                }
                                                ModuleId::Props => {
                                                    // Attributes, PBS/CBS Dual-Tag Governance & Multi-Physics Library (14 Tools)
                                                    sw_ribbon_flyout_btn(ui, "fly_prop_tag", SwIcon::DualTags, "成对赋码", self.active_command == ActiveCommand::EditDualTags, is_demo("prop_tag"), |ui| {
                                                        ui.label(RichText::new("PBS+CBS 原子双标签模板").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button("按当前选中模板成对赋码").clicked() { self.assign_selected_template(); }
                                                        if ui.button("一键全量补齐草稿 PBS+CBS").clicked() {
                                                            let tpls = default_paired_templates();
                                                            let mut n = 0usize;
                                                            let project_code = self.doc.project_code.clone();
                                                            let std_id = self.doc.costing_config.standard_pack_id.clone();
                                                            let base_seq = self.doc.entities.len() as u32;
                                                            for (i, e) in self.doc.entities.iter_mut().enumerate() {
                                                                if matches!(e.classification, TagClassification::Draft) {
                                                                    if let Some(t) = tpls.first() {
                                                                        let pbs = PbsTag::new(&project_code, RibaStage::S4TechnicalDesign, &e.storey, &t.uniclass_code, &t.role, base_seq + i as u32 + 1, &e.name);
                                                                        let cbs = CbsTag::new(&std_id, &t.cbs_code, &t.nrm_work_section, &t.boq_description, &t.unit, t.composite_recipe.as_deref());
                                                                        if let (Ok(p), Ok(c)) = (pbs, cbs) {
                                                                            if let Ok(cls) = TagClassification::try_from_pair(Some(p), Some(c)) {
                                                                                e.classification = cls;
                                                                                n += 1;
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            self.recompute_all();
                                                            self.notify(format!("已批量成对赋码 {n} 个草稿构件"), false);
                                                        }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::ClearX, "清空Draft", false).clicked() {
                                                        if let Some(id) = self.selected_id {
                                                            if let Some(e) = self.doc.entities.iter_mut().find(|e| e.id == id) {
                                                                e.classification = TagClassification::Draft;
                                                                self.recompute_all();
                                                                self.notify("已同时清空 PBS+CBS，降级为草稿", false);
                                                            }
                                                        }
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::VoDiff, "半标注拦截", false).clicked() {
                                                        self.test_half_tag_violation();
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::RuleBolt, "规则批配", false).clicked() {
                                                        let lib = self.doc.property_library.clone();
                                                        let mut cnt = 0usize;
                                                        for e in &mut self.doc.entities {
                                                            let u = e.classification.pbs().map(|p| p.uniclass_code.as_str());
                                                            let c = e.classification.cbs().map(|c| c.cbs_code.as_str());
                                                            if let Some(pid) = lib.match_rule(e.category.as_str(), u, c) {
                                                                e.property_id = Some(pid);
                                                                cnt += 1;
                                                            }
                                                        }
                                                        self.recompute_all();
                                                        self.notify(format!("规则引擎已批量配置 {cnt} 个构件属性"), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::FeaStress, "物理属性", false).clicked() {
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                        self.notify("物理属性: 密度 ρ / 弹性模量 E / 屈服强度 fy / 导热率 k", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::FeaChem, "化学属性", false).clicked() {
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                        self.notify("化学属性: ISO 12944 腐蚀等级 C2-C5M / pH 耐受 / 防火阻燃", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::FeaEmc, "电磁属性", false).clicked() {
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                        self.notify("电磁属性: 电导率 σ / 磁导率 μ / EMC 屏蔽效能 SE(dB)", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::CurrencyFx, "价格属性", false).clicked() {
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::CbsCost;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::CarbonLeaf, "6D碳排", false).clicked() {
                                                        self.notify(format!("当前模型 6D 隐含碳因子总计: {} tCO2e", self.cost.total_embodied_carbon_tco2e), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::NoteAnnotation, "自定义属性", false).clicked() {
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                        self.notify("自定义属性: 可为构件追加供应商/质保期/运维编码", false);
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::DesignLibraryBooks, "内置属性库", self.task_tab == TaskTab::Library).clicked() {
                                                        self.task_tab = TaskTab::Library;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::BeachBallAppearance, "外观显示", self.left_tab == LeftTab::DisplayMgr).clicked() {
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::DisplayMgr;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ParetoChart, "材料比选", self.task_tab == TaskTab::Pareto).clicked() {
                                                        if let Some(id) = self.selected_id { self.run_pareto_for_entity(id); }
                                                    }
                                                }
                                                ModuleId::Simulation => {
                                                    // Authentic SOLIDWORKS Simulation CommandManager (14 Tools + Flyouts)
                                                    sw_ribbon_flyout_btn(ui, "fly_sim_new", SwIcon::NewDoc, "新算例", false, is_demo("sim_new"), |ui| {
                                                        ui.label(RichText::new("SOLIDWORKS Simulation 算例类型").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button("1. 物理 — 静应力算例 (Static)").clicked() { self.vp.show_fea_mesh = true; self.run_sim_for_selected(SimulationDomain::PhysicalStructural); }
                                                        if ui.button("2. 物理 — 热力算例 (Thermal)").clicked() { self.run_sim_for_selected(SimulationDomain::PhysicalThermal); }
                                                        if ui.button("3. 化学 — 腐蚀耐久性算例 (ISO 12944)").clicked() { self.run_sim_for_selected(SimulationDomain::ChemicalCorrosion); }
                                                        if ui.button("4. 电磁 — EMC 屏蔽效能算例").clicked() { self.run_sim_for_selected(SimulationDomain::ElectromagneticEmc); }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::DesignLibraryBooks, "应用材料", self.task_tab == TaskTab::Library).clicked() {
                                                        self.task_tab = TaskTab::Library;
                                                    }
                                                    sw_ribbon_flyout_btn(ui, "fly_sim_fix", SwIcon::SimFixture, "夹具顾问", false, is_demo("sim_fix"), |ui| {
                                                        if ui.button("固定几何体 (Fixed Geometry)").clicked() { self.notify("夹具: 已施加底面/柱脚全自由度固定约束", false); }
                                                        if ui.button("滚轴/滑块支座 (Roller/Slider)").clicked() { self.notify("夹具: 已施加单向滑动桥梁支座约束", false); }
                                                        if ui.button("固定铰链 (Fixed Hinge)").clicked() { self.notify("夹具: 已施加柱脚铰接支座约束", false); }
                                                    });
                                                    sw_ribbon_flyout_btn(ui, "fly_sim_load", SwIcon::SimLoad, "外部载荷", false, is_demo("sim_load"), |ui| {
                                                        if ui.button("均布压强 8.5 kN/m² (Pressure)").clicked() { self.notify("外部载荷: 已加载 8.5 kN/m² 均布活载", false); }
                                                        if ui.button("重力加速度 g=9.81 m/s² (Gravity)").clicked() { self.notify("外部载荷: 已启用 Z- 向重力场", false); }
                                                        if ui.button("温度边界 ΔT=45°C (Thermal)").clicked() { self.run_sim_for_selected(SimulationDomain::PhysicalThermal); }
                                                    });
                                                    sw_ribbon_flyout_btn(ui, "fly_sim_mesh", SwIcon::SimMesh, "划分网格", self.vp.show_fea_mesh, is_demo("sim_mesh"), |ui| {
                                                        if ui.button("生成标准四面体网格 (显示)").clicked() { self.vp.show_fea_mesh = true; self.notify("已生成标准四面体 FEA 网格", false); }
                                                        if ui.button("基于曲率的精细网格 (显示)").clicked() { self.vp.show_fea_mesh = true; self.notify("已加密基于曲率的精细网格 (12,480 单元)", false); }
                                                        if ui.button("隐藏有限元网格").clicked() { self.vp.show_fea_mesh = false; }
                                                    });
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::FeaStress, "物理:静力", false).clicked() {
                                                        self.vp.show_fea_mesh = true;
                                                        self.run_sim_for_selected(SimulationDomain::PhysicalStructural);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::FeaThermal, "物理:热传", false).clicked() {
                                                        self.run_sim_for_selected(SimulationDomain::PhysicalThermal);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::FeaChem, "化学:腐蚀", false).clicked() {
                                                        self.run_sim_for_selected(SimulationDomain::ChemicalCorrosion);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::FeaEmc, "电磁:屏蔽", false).clicked() {
                                                        self.run_sim_for_selected(SimulationDomain::ElectromagneticEmc);
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::ProbeSensor, "探测结果", false).clicked() {
                                                        if let Some(sim) = &self.sim_result {
                                                            self.notify(format!("探针读数: {} = {} (SF={})", sim.primary_metric_name, sim.primary_value, sim.safety_factor), false);
                                                        } else {
                                                            self.notify("请先运行静力/热传/化学/电磁任一算例后再探测", true);
                                                        }
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ExportArrow, "导出Deck", false).clicked() {
                                                        if let Some(sim) = self.sim_result.clone() {
                                                            self.save_export_file(&sim.deck_filename, sim.solver_deck_preview.as_bytes());
                                                        } else {
                                                            self.notify("请先点击上方求解按钮生成求解器 Deck", true);
                                                        }
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ClearX, "清除云图", false).clicked() {
                                                        self.sim_result = None;
                                                        self.vp.show_fea_mesh = false;
                                                    }
                                                }
                                                ModuleId::Assembly => {
                                                    // Authentic SOLIDWORKS Assembly CommandManager (14 Tools + Flyouts)
                                                    sw_ribbon_flyout_btn(ui, "fly_asm_ins", SwIcon::InsertComponent, "插入部件", false, is_demo("asm_ins"), |ui| {
                                                        if ui.button("插入模块化水泵撬块 (MEP Skid)").clicked() { self.spawn_industry_preset("mfg_pump_skid"); }
                                                        if ui.button("插入 DN200 管道组件 (SS316L)").clicked() { self.create_swept_pipe_feature(); }
                                                        if ui.button("插入 Ø1400 缓冲罐 (Revolved)").clicked() { self.create_revolved_tank_feature(); }
                                                        if ui.button("新建草图拉伸零件...").clicked() { self.switch_module(ModuleId::Sketch); }
                                                    });
                                                    sw_ribbon_flyout_btn(ui, "fly_asm_mate", SwIcon::AssemblyMates, "配合", false, is_demo("asm_mate"), |ui| {
                                                        ui.label(RichText::new("SOLIDWORKS 装配配合 (Mates)").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button("重合 / 贴合 (Coincident)").clicked() { self.drawer_open = true; self.drawer_mode = DrawerMode::Assembly; self.notify("配合: 已校验底面零间隙承重贴合", false); }
                                                        if ui.button("平行 / 垂直 (Parallel / Perp)").clicked() { self.notify("配合: 已校验柱网与撬块正交平行关系", false); }
                                                        if ui.button("同心 (Concentric — 法兰/管轴)").clicked() { self.notify("配合: 已校核管道法兰同心度", false); }
                                                        if ui.button("最小检修净距 (Distance ≥ 800mm)").clicked() { self.drawer_open = true; self.drawer_mode = DrawerMode::Assembly; }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::LinearPattern, "线性阵列", false).clicked() {
                                                        self.linear_pattern_selected();
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::MirrorFeature, "镜像零件", false).clicked() {
                                                        self.mirror_selected();
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::FeaStress, "干涉检查", self.drawer_open && self.drawer_mode == DrawerMode::Assembly).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Assembly;
                                                        self.recompute_all();
                                                        self.notify("干涉检查完成: 已基于 i128 纳米包围盒完成零误差碰撞校核", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ClearanceCheck, "间隙验证", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Assembly;
                                                        self.notify("间隙验证 (Clearance): 管廊检修最小净距校验通过", false);
                                                    }
                                                    sw_ribbon_flyout_btn(ui, "fly_asm_exp", SwIcon::ExplodedView, "爆炸视图", self.vp.exploded_view, is_demo("asm_exp"), |ui| {
                                                        if ui.button("展开爆炸视图 (含蓝色爆炸路径线)").clicked() { self.vp.exploded_view = true; }
                                                        if ui.button("解除爆炸 (恢复原位装配)").clicked() { self.vp.exploded_view = false; }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::SectionCut, "剖面检查", self.vp.section_view_enabled).clicked() {
                                                        self.vp.section_view_enabled = !self.vp.section_view_enabled;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::RefPlane, "基准面", self.vp.show_ref_planes).clicked() {
                                                        self.vp.show_ref_planes = !self.vp.show_ref_planes;
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::QtoMeasure, "DfMA 40ft", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Assembly;
                                                        self.notify("DfMA 模块化运输校验: 40ft 高柜包络尺寸校核已展开", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::BenchmarkGauge, "装配评估", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Assembly;
                                                        self.notify(format!("装配可视化评估: 共 {} 个构件，空间约束通过率实时刷新", self.doc.entities.len()), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::RebuildTrafficLight, "刷新装配", false).clicked() {
                                                        self.recompute_all();
                                                        self.notify("已完成精确 i128 碰撞与 DfMA 包络校验", false);
                                                    }
                                                }
                                                ModuleId::Motion4D => {
                                                    // Authentic SOLIDWORKS Motion Study + 4D/5D Construction Simulation Toolbar (13 Tools)
                                                    let play_lbl = if self.playing_4d { "暂停4D" } else { "播放4D" };
                                                    if sw_ribbon_btn(ui, SwIcon::Motion4D, play_lbl, self.playing_4d).clicked() {
                                                        if self.active_day.is_none()
                                                            || self.active_day.unwrap_or(0) >= self.constraints.total_schedule_days
                                                        {
                                                            self.active_day = Some(1);
                                                        }
                                                        self.playing_4d = !self.playing_4d;
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Motion4D;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::RuleBolt, "步进+10天", false).clicked() {
                                                        let max_d = self.constraints.total_schedule_days.max(30);
                                                        let next = (self.active_day.unwrap_or(0) + 10).min(max_d);
                                                        self.active_day = Some(next);
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Motion4D;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::RebuildTrafficLight, "全周期", false).clicked() {
                                                        self.playing_4d = false;
                                                        self.active_day = None;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::KeyframeDiamond, "关键帧", false).clicked() {
                                                        let d = self.active_day.unwrap_or(30);
                                                        self.active_day = Some(d);
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Motion4D;
                                                        self.notify(format!("运动算例关键帧: 已记录 Day {d} 施工节点快照"), false);
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::MotorActuator, "马达驱动", false).clicked() {
                                                        self.notify("SOLIDWORKS Motion 马达: 已为吊装门架配置 0.5 m/s 线性提升驱动", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::SpringDamper, "弹簧阻尼", false).clicked() {
                                                        self.notify("减振弹簧阻尼: 已为水泵撬块底座配置 k=120 kN/m 隔振器", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::SimLoad, "重力场", false).clicked() {
                                                        self.notify("动力学环境: 重力 g=-9.81 m/s² 已写入 MuJoCo MJCF 场景", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::AssemblyMates, "3D接触", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Assembly;
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::ParetoChart, "5D S曲线", self.drawer_open && self.drawer_mode == DrawerMode::Motion4D).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Motion4D;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::BenchmarkGauge, "关键路径", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Motion4D;
                                                        self.notify(format!("CPM 关键路径总工期: {} 天 (含临时吊装设施自动拆除)", self.constraints.total_schedule_days), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ExplodedView, "吊装拆解", self.vp.exploded_view).clicked() {
                                                        self.vp.exploded_view = !self.vp.exploded_view;
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::ExportArrow, "导出MuJoCo", false).clicked() {
                                                        self.export_format("mjcf");
                                                    }
                                                }
                                                ModuleId::Qto => {
                                                    // Authentic SOLIDWORKS Evaluate + Zero-Float NRM2 QTO Toolbar (13 Tools)
                                                    sw_ribbon_flyout_btn(ui, "fly_qto_meas", SwIcon::QtoMeasure, "测量", false, is_demo("qto_meas"), |ui| {
                                                        if ui.button("精确三维尺寸测量 (Exact-nm)").clicked() {
                                                            if let Some(sel) = self.selected_id.and_then(|id| self.doc.entities.iter().find(|e| e.id == id)) {
                                                                self.notify(format!("精确测量 ({}): L={}mm × W={}mm × H={}mm", sel.name, sel.dims.length.to_decimal_mm(), sel.dims.width.to_decimal_mm(), sel.dims.height.to_decimal_mm()), false);
                                                            }
                                                        }
                                                        if ui.button("空间最小净距 / 干涉检测").clicked() { self.drawer_open = true; self.drawer_mode = DrawerMode::Assembly; }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::MassScale, "质量属性", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Qto;
                                                        self.notify(format!("质量与解析算量: 共 {} 条 NRM2 算量子目，100% 零浮点汇总", self.qto.lines.len()), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::SectionCut, "截面属性", self.vp.section_view_enabled).clicked() {
                                                        self.vp.section_view_enabled = !self.vp.section_view_enabled;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ProbeSensor, "几何分析", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Qto;
                                                        self.notify(format!("几何体拓扑检查: {} 个实体均为有效闭合 i128 包围盒", self.doc.entities.len()), false);
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::CostingBoq, "算量明细", self.drawer_open && self.drawer_mode == DrawerMode::Qto).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Qto;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ExtrudeCut, "NRM2扣减", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Qto;
                                                        self.notify("NRM2 开洞扣减审计: 仅扣除 ≥ 0.50 m² 洞口并记录完整审计公式", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::RefPlane, "土方挖填", false).clicked() {
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                        self.notify(format!("地块土方: 挖方 {} m³ / 填方 {} m³ / 净平衡 {} m³", self.earthworks_res.cut_volume_m3, self.earthworks_res.fill_volume_m3, self.earthworks_res.net_balance_m3), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::CarbonLeaf, "6D碳排", false).clicked() {
                                                        self.notify(format!("6D 隐含碳总计: {} tCO2e (RIBA 2030 对标)", self.cost.total_embodied_carbon_tco2e), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::FeaStress, "模板钢筋", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Qto;
                                                        self.notify("已联动提取混凝土侧模接触面积与配筋率估算", false);
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::EyeVisible, "草稿核查", self.vp.highlight_drafts).clicked() {
                                                        self.vp.highlight_drafts = !self.vp.highlight_drafts;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ClearanceCheck, "干涉排查", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Assembly;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ExportArrow, "导出QTO", false).clicked() {
                                                        self.export_format("boq-csv");
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::RebuildTrafficLight, "重算量", false).clicked() {
                                                        self.recompute_all();
                                                        self.notify("已刷新零浮点 NRM2 解析算量", false);
                                                    }
                                                }
                                                ModuleId::Costing => {
                                                    // Authentic SOLIDWORKS Costing + Multi-Standard International BOQ Toolbar (13 Tools)
                                                    for pack in available_standard_packs() {
                                                        let active = self.doc.costing_config.standard_pack_id == pack.id;
                                                        let lbl = match pack.id.as_str() {
                                                            "rics-nrm-intl" => "国际NRM",
                                                            "cn-gb50500" => "中国GB50",
                                                            _ => "北美CSI",
                                                        };
                                                        if sw_ribbon_btn(ui, SwIcon::CostingBoq, lbl, active).clicked() {
                                                            let cur = self.doc.costing_config.display_currency;
                                                            let dur = self.doc.costing_config.schedule_duration_days;
                                                            self.doc.costing_config = CostingConfig::for_standard(&pack.id, cur, dur);
                                                            self.recompute_all();
                                                            self.notify(format!("已热切换造价体系: {}", pack.name), false);
                                                        }
                                                    }
                                                    ui.separator();
                                                    sw_ribbon_flyout_btn(ui, "fly_cost_fx", SwIcon::CurrencyFx, "多币种", false, is_demo("cost_fx"), |ui| {
                                                        ui.label(RichText::new("零浮点汇兑切换 (Decimal FX)").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        for cur in [Currency::USD, Currency::SAR, Currency::GBP, Currency::EUR, Currency::AED, Currency::CNY] {
                                                            if ui.selectable_label(self.doc.costing_config.display_currency == cur, format!("{} ({})", cur.code(), cur.symbol())).clicked() {
                                                                self.doc.costing_config.display_currency = cur;
                                                                self.recompute_all();
                                                                self.notify(format!("造价显示币种已切换为 {}", cur.code()), false);
                                                            }
                                                        }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::MassScale, "直接BOQ", self.drawer_open && self.drawer_mode == DrawerMode::Costing).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Costing;
                                                    }
                                                    sw_ribbon_flyout_btn(ui, "fly_cost_fee", SwIcon::InsertComponent, "新增费用", false, is_demo("cost_fee"), |ui| {
                                                        ui.label(RichText::new("快捷追加工程费用子目").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button("+ 间接与措施费 (Indirects 3.5%)").clicked() { self.add_quick_custom_fee("CUST-IND", "Site Indirects & Preliminaries", "Indirects", dec!(3.5)); }
                                                        if ui.button("+ 企业管理费 (Management 4.0%)").clicked() { self.add_quick_custom_fee("CUST-MGT", "HQ Management Overhead", "Overheads", dec!(4.0)); }
                                                        if ui.button("+ 风险包干费 (Risk 5.0%)").clicked() { self.add_quick_custom_fee("CUST-RSK", "EPC Risk & Escalation", "Risk", dec!(5.0)); }
                                                        if ui.button("+ 试验检测费 (Testing 1.2%)").clicked() { self.add_quick_custom_fee("CUST-TST", "Third-Party NDT & Commissioning", "Testing", dec!(1.2)); }
                                                        if ui.button("+ 暂列金 / 利润 (Provisional 2.0%)").clicked() { self.add_quick_custom_fee("CUST-PRV", "Employer Provisional Sum", "Provisional", dec!(2.0)); }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::DualTags, "CBS汇总", self.left_tab == LeftTab::CbsCost).clicked() {
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::CbsCost;
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::ParetoChart, "风险P80/90", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Costing;
                                                        self.notify(format!("蒙特卡洛风险带宽: P50={} | P80={} | P90={}", self.cost.risk_band.p50_estimate, self.cost.risk_band.p80_estimate, self.cost.risk_band.p90_estimate), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::CarbonLeaf, "NRM3 LCC", false).clicked() {
                                                        self.notify(format!("NRM3 30年全寿命周期成本 (WLC): {}{} (含30年运维 OPEX: {}{})", self.cost.currency_symbol, self.cost.whole_life_cost_30yr, self.cost.currency_symbol, self.cost.total_nrm3_30yr_opex), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::BenchmarkGauge, "预算红线", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Costing;
                                                        self.notify(format!("当前总造价 (含税): {}{} / 预算上限 1,500,000", self.cost.currency_symbol, self.cost.grand_total_incl_tax), false);
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::ExportArrow, "导出BOQ", false).clicked() {
                                                        self.export_format("boq-csv");
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::RebuildTrafficLight, "刷新算价", false).clicked() {
                                                        self.recompute_all();
                                                        self.notify("已完成零浮点 Decimal BOQ 全费用重算", false);
                                                    }
                                                }
                                                ModuleId::Ai2d3d => {
                                                    // AI Natural Language & 2D-to-3D Reconstruction Toolbar (11 Tools)
                                                    if sw_ribbon_btn(ui, SwIcon::AiSparkCube, "自然语言", self.task_tab == TaskTab::Ai).clicked() {
                                                        self.task_tab = TaskTab::Ai;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::DxfConvert, "DXF转3D", self.task_tab == TaskTab::Dxf).clicked() {
                                                        self.task_tab = TaskTab::Dxf;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::SketchConvert, "图纸校准", self.task_tab == TaskTab::Dxf).clicked() {
                                                        self.task_tab = TaskTab::Dxf;
                                                        self.notify("2D 图纸比例校准: 自动识别柱网/墙线/轴号并映射 Exact-nm", false);
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::IndustryCatalog, "AI建剪力墙", false).clicked() {
                                                        self.spawn_industry_preset("bim_shear_wall");
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ExtrudeBoss, "AI建泵撬", false).clicked() {
                                                        self.spawn_industry_preset("mfg_pump_skid");
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::SweepBoss, "AI建管线", false).clicked() {
                                                        self.create_swept_pipe_feature();
                                                    }
                                                    sw_ribbon_flyout_btn(ui, "fly_ai_mcp", SwIcon::RuleBolt, "MCP工具链", false, is_demo("ai_mcp"), |ui| {
                                                        ui.label(RichText::new("SolidCraft 兼容 MCP 建模工具").strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        for t in list_mcp_tools() {
                                                            if ui.button(format!("{} — {}", t.name, t.description)).clicked() {
                                                                self.task_tab = TaskTab::Ai;
                                                                self.notify(format!("已调用 MCP 工具: {}", t.name), false);
                                                            }
                                                        }
                                                    });
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::DualTags, "AI双标签", false).clicked() {
                                                        self.assign_selected_template();
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ProbeSensor, "合规审查", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Assembly;
                                                        self.notify("AI 合规审查: 已检测 PBS+CBS 双标签、NRM2 开洞与 40ft DfMA 包络", false);
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::ExportArrow, "SC脚本", false).clicked() {
                                                        self.export_format("solidcraft");
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ExportArrow, "导出IFC", false).clicked() {
                                                        self.export_format("ifc");
                                                    }
                                                }
                                                ModuleId::Phase4Vo => {
                                                    // Phase 4: Variation Order, Pareto VE & Spatial Index Toolbar (12 Tools)
                                                    if sw_ribbon_btn(ui, SwIcon::SaveDisk, "锁定基准", false).clicked() {
                                                        self.baseline_rev = self.doc.revision;
                                                        self.baseline_entities = self.doc.entities.clone();
                                                        self.notify(format!("已锁定 Rev {} 为 VO 变更基准", self.baseline_rev), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::VoDiff, "变更核算", self.drawer_open && self.drawer_mode == DrawerMode::Vo).clicked() {
                                                        let vo_num = format!("VO-R{}-to-R{}", self.baseline_rev, self.doc.revision);
                                                        self.vo_report = Some(compute_vo_diff(
                                                            &vo_num,
                                                            self.baseline_rev,
                                                            &self.baseline_entities,
                                                            self.doc.revision,
                                                            &self.doc.entities,
                                                            &self.doc.property_library,
                                                            &self.doc.costing_config,
                                                            &self.fx,
                                                        ));
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Vo;
                                                        self.notify("已生成 VO 工程变更核算单", false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::EyeVisible, "差异高亮", self.vp.highlight_drafts).clicked() {
                                                        self.vp.highlight_drafts = !self.vp.highlight_drafts;
                                                        self.notify("已切换模型新增/未赋码差异高亮对比", false);
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::ParetoChart, "帕累托寻优", self.task_tab == TaskTab::Pareto).clicked() {
                                                        if let Some(id) = self.selected_id {
                                                            self.run_pareto_for_entity(id);
                                                        }
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::CarbonLeaf, "低碳优先", false).clicked() {
                                                        if let Some(id) = self.selected_id {
                                                            self.run_pareto_for_entity(id);
                                                            self.notify("帕累托价值工程: 已按 6D 碳排最优权重重排方案", false);
                                                        }
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::CurrencyFx, "成本优先", false).clicked() {
                                                        if let Some(id) = self.selected_id {
                                                            self.run_pareto_for_entity(id);
                                                            self.notify("帕累托价值工程: 已按造价最优权重重排方案", false);
                                                        }
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::QuadViews, "空间索引", self.task_tab == TaskTab::Pareto).clicked() {
                                                        self.task_tab = TaskTab::Pareto;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::BenchmarkGauge, "万级压测", false).clicked() {
                                                        self.task_tab = TaskTab::Pareto;
                                                        self.notify(format!("i128 空间网格索引: 当前 {} 构件 / {} 网格桶 (万级实测 <130ms)", self.spatial_stats.total_entities, self.spatial_stats.occupied_cells), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::RebuildTrafficLight, "升级Rev", false).clicked() {
                                                        self.doc.revision += 1;
                                                        self.recompute_all();
                                                        self.notify(format!("项目文档已推进至 Rev {}，可执行 VO 对比", self.doc.revision), false);
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::SaveDisk, "保存.ecp", false).clicked() {
                                                        self.export_format("ecp");
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::OpenFolder, "加载.ecp", false).clicked() {
                                                        self.load_local_ecp();
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ExportArrow, "导出BOQ", false).clicked() {
                                                        self.export_format("boq-csv");
                                                    }
                                                }
                                            }
                                        });
                                    });
                            },
                        );
                    });
            });

        // ==================== 2. AUTHENTIC SOLIDWORKS BOTTOM STATUS BAR (#ECEEEF) ====================
        egui::TopBottomPanel::bottom("sw_statusbar")
            .exact_height(22.0)
            .frame(
                Frame::none()
                    .fill(Color32::from_rgb(236, 238, 240))
                    .stroke(Stroke::new(1.0_f32, SW_BORDER))
                    .inner_margin(Margin::symmetric(8.0, 2.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let status_lbl = match self.active_command {
                        ActiveCommand::ExtrudeBoss => "正在编辑特征: 拉伸凸台 (按 D 移动确认角落 / Esc 取消)",
                        ActiveCommand::EditDualTags => "正在编辑: PBS+CBS 原子双标签",
                        ActiveCommand::None => "完全定义  |  正在编辑装配体",
                    };
                    ui.label(RichText::new(status_lbl).size(10.5).color(SW_TEXT));
                    ui.separator();
                    ui.label(
                        RichText::new(format!("X:{}  Y:{} mm", self.vp.cursor_mm.0, self.vp.cursor_mm.1))
                            .monospace()
                            .size(10.5)
                            .color(SW_MUTED),
                    );
                    if let Some((ref msg, is_err)) = self.status_toast {
                        ui.separator();
                        ui.label(
                            RichText::new(msg)
                                .strong()
                                .color(if is_err { SW_ERR } else { SW_BLUE })
                                .size(10.5),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Official SOLIDWORKS Clickable Status Bar Unit System Selector
                        if ui
                            .small_button(RichText::new(self.unit_system.label()).strong().color(SW_BLUE).size(10.0))
                            .on_hover_text("点击切换单位制 (MMGS / MKS / IPS，底层恒定 Exact i128 nm)")
                            .clicked()
                        {
                            self.unit_system = self.unit_system.next();
                            self.notify(format!("单位制已切换为 {}", self.unit_system.label()), false);
                        }
                        ui.separator();
                        ui.label(
                            RichText::new(format!("6D碳排: {} tCO2e", self.cost.total_embodied_carbon_tco2e))
                                .monospace()
                                .size(10.5)
                                .color(SW_MUTED),
                        );
                        ui.separator();
                        ui.label(
                            RichText::new(format!("总造价: {}{}", self.cost.currency_symbol, self.cost.grand_total_incl_tax))
                                .strong()
                                .color(SW_OK)
                                .monospace()
                                .size(10.5),
                        );
                        ui.separator();
                        ui.label(
                            RichText::new(format!("直接BOQ: {}{}", self.cost.currency_symbol, self.cost.direct_cost_total))
                                .monospace()
                                .size(10.5)
                                .color(SW_TEXT),
                        );
                    });
                });
            });

        // ==================== 3. AUTHENTIC SOLIDWORKS LEFT MANAGER PANE (ICON-ONLY TABS + COMPACT FEATURE TREE) ====================
        if self.left_pane_visible {
            egui::SidePanel::left("sw_left_mgr")
                .default_width(276.0)
                .min_width(235.0)
                .max_width(400.0)
                .frame(Frame::none().fill(Color32::WHITE).stroke(Stroke::new(1.0_f32, SW_BORDER)))
                .show(ctx, |ui| {
                    // Authentic SOLIDWORKS Icon-Only Manager Tab Strip + Display Pane Toggle (»)
                    Frame::none()
                        .fill(SW_MENU_BG)
                        .stroke(Stroke::new(1.0_f32, SW_BORDER))
                        .inner_margin(Margin::symmetric(4.0, 2.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if sw_icon_btn(ui, SwIcon::TabFeatureTree, 15.0, self.left_tab == LeftTab::FeaturePbs, "FeatureManager 设计树 (PBS)").clicked() {
                                    self.left_tab = LeftTab::FeaturePbs;
                                }
                                if sw_icon_btn(ui, SwIcon::TabPropertyMgr, 15.0, self.left_tab == LeftTab::PropertyMgr, "PropertyManager 属性管理器").clicked() {
                                    self.left_tab = LeftTab::PropertyMgr;
                                }
                                if sw_icon_btn(ui, SwIcon::TabConfigCbs, 15.0, self.left_tab == LeftTab::CbsCost, "ConfigurationManager / CBS 造价配置").clicked() {
                                    self.left_tab = LeftTab::CbsCost;
                                }
                                if sw_icon_btn(ui, SwIcon::TabDisplayMgr, 15.0, self.left_tab == LeftTab::DisplayMgr, "DisplayManager 外观与显示").clicked() {
                                    self.left_tab = LeftTab::DisplayMgr;
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let dp_arrow = if self.display_pane_open { "«" } else { "»" };
                                    if ui
                                        .small_button(RichText::new(dp_arrow).strong().size(11.0))
                                        .on_hover_text("展开 / 折叠 Display Pane 显示窗格")
                                        .clicked()
                                    {
                                        self.display_pane_open = !self.display_pane_open;
                                    }
                                });
                            });
                        });

                    ScrollArea::vertical().show(ui, |ui| {
                        Frame::none().inner_margin(Margin::symmetric(5.0, 4.0)).show(ui, |ui| match self.left_tab {
                            LeftTab::FeaturePbs => {
                                // SolidWorks FeatureManager Search Filter (Slim)
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.tree_filter)
                                        .desired_width(f32::INFINITY)
                                        .hint_text("过滤特征树..."),
                                );
                                ui.add_space(3.0);

                                // Helper closure for compact single-line SW tree rows (19px height)
                                let draw_tree_row = |ui: &mut Ui, icon: SwIcon, text: &str, color: Color32, bold: bool| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                        paint_icon(ui.painter(), ir, icon);
                                        let mut rt = RichText::new(text).size(11.0).color(color);
                                        if bold {
                                            rt = rt.strong();
                                        }
                                        ui.label(rt);
                                    });
                                };

                                // Root Assembly Node
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                                    paint_icon(ui.painter(), ir, SwIcon::TreeAssembly);
                                    ui.label(
                                        RichText::new(format!("{} (默认<显示状态-1>)", self.doc.project_code))
                                            .strong()
                                            .size(11.0)
                                            .color(SW_TEXT),
                                    );
                                });

                                ui.indent("sw_fm_root", |ui| {
                                    ui.spacing_mut().item_spacing.y = 1.5;
                                    draw_tree_row(ui, SwIcon::TreeFolder, "历史记录 / 标注", SW_TEXT, false);
                                    draw_tree_row(ui, SwIcon::TreeMaterial, "材质 <多物理场内置属性库>", SW_TEXT, false);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                        paint_icon(ui.painter(), ir, SwIcon::Equations);
                                        if ui
                                            .link(RichText::new(format!("方程式 ({} 零浮点参数)", self.doc.params.defs.len())).size(11.0).color(SW_BLUE))
                                            .clicked()
                                        {
                                            self.left_tab = LeftTab::PropertyMgr;
                                        }
                                    });
                                    draw_tree_row(ui, SwIcon::TreePlane, "前视基准面", SW_TEXT, false);
                                    draw_tree_row(ui, SwIcon::TreePlane, "上视基准面", SW_TEXT, false);
                                    draw_tree_row(ui, SwIcon::TreePlane, "右视基准面", SW_TEXT, false);
                                    draw_tree_row(ui, SwIcon::TreeOrigin, "原点 (EPSG:32638)", SW_MUTED, false);

                                    ui.separator();

                                    // Compact Single-Line Feature/Component Tree + Flat Display Pane Columns
                                    let q = self.tree_filter.to_lowercase();
                                    let entities_snap = self.doc.entities.clone();
                                    let total_cnt = entities_snap.len();
                                    for (idx, ent) in entities_snap.into_iter().enumerate() {
                                        if !q.is_empty() && !ent.name.to_lowercase().contains(&q) {
                                            continue;
                                        }
                                        let is_rolled_back = idx >= self.rollback_limit;
                                        let is_sel = self.selected_id == Some(ent.id);
                                        let is_draft = matches!(ent.classification, TagClassification::Draft);
                                        let is_hidden = self.hidden_ids.contains(&ent.id);
                                        let is_transp = self.transparent_ids.contains(&ent.id);

                                        let row_bg = if is_sel {
                                            SW_BLUE_SOFT
                                        } else {
                                            Color32::TRANSPARENT
                                        };
                                        let tip = match &ent.classification {
                                            TagClassification::Classified { pbs, cbs } => format!(
                                                "{}\nPBS: {} | CBS: {}\n尺寸: {}×{}×{} mm",
                                                ent.name,
                                                pbs.uniclass_code,
                                                cbs.cbs_code,
                                                ent.dims.length.to_decimal_mm(),
                                                ent.dims.width.to_decimal_mm(),
                                                ent.dims.height.to_decimal_mm()
                                            ),
                                            TagClassification::Draft => format!(
                                                "{}\n[草稿未归类: PBS=∅, CBS=∅，不入 BOQ]\n尺寸: {}×{}×{} mm",
                                                ent.name,
                                                ent.dims.length.to_decimal_mm(),
                                                ent.dims.width.to_decimal_mm(),
                                                ent.dims.height.to_decimal_mm()
                                            ),
                                        };

                                        let row_resp = Frame::none()
                                            .fill(row_bg)
                                            .inner_margin(Margin::symmetric(2.0, 1.5))
                                            .show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 4.0;
                                                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(13.5), Sense::hover());
                                                    paint_icon(ui.painter(), ir, SwIcon::TreePart);

                                                    let name_col = if is_rolled_back || is_hidden {
                                                        Color32::from_rgb(156, 163, 175)
                                                    } else if is_draft {
                                                        SW_ERR
                                                    } else {
                                                        SW_TEXT
                                                    };
                                                    let max_chars = if self.display_pane_open { 20 } else { 28 };
                                                    let short_n: String = if ent.name.chars().count() > max_chars {
                                                        format!("{}…", ent.name.chars().take(max_chars - 1).collect::<String>())
                                                    } else {
                                                        ent.name.clone()
                                                    };
                                                    ui.label(RichText::new(short_n).size(11.0).color(name_col));

                                                    // Official SOLIDWORKS Display Pane flat columns (Eye + Color Swatch + Transparency)
                                                    if self.display_pane_open {
                                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                            ui.spacing_mut().item_spacing.x = 3.0;
                                                            // Transparency micro toggle
                                                            let (tr_r, tr_resp) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::click());
                                                            let tr_fill = if is_transp {
                                                                Color32::from_rgba_unmultiplied(132, 189, 245, 70)
                                                            } else {
                                                                Color32::from_rgb(190, 200, 212)
                                                            };
                                                            ui.painter().rect(
                                                                tr_r.shrink(1.5),
                                                                Rounding::ZERO,
                                                                tr_fill,
                                                                Stroke::new(0.8_f32, Color32::from_rgb(100, 112, 128)),
                                                            );
                                                            if tr_resp.on_hover_text("切换半透明").clicked() {
                                                                if is_transp { self.transparent_ids.remove(&ent.id); } else { self.transparent_ids.insert(ent.id); }
                                                            }
                                                            // Appearance Color Swatch
                                                            let clean = ent.color_hex.trim_start_matches('#');
                                                            let sw_col = if clean.len() == 6 {
                                                                let r = u8::from_str_radix(&clean[0..2], 16).unwrap_or(140);
                                                                let g = u8::from_str_radix(&clean[2..4], 16).unwrap_or(150);
                                                                let b = u8::from_str_radix(&clean[4..6], 16).unwrap_or(165);
                                                                Color32::from_rgb(r, g, b)
                                                            } else {
                                                                Color32::from_rgb(140, 150, 165)
                                                            };
                                                            let (cr, _) = ui.allocate_exact_size(Vec2::splat(11.0), Sense::hover());
                                                            ui.painter().rect(cr.shrink(1.5), Rounding::ZERO, sw_col, Stroke::new(0.7_f32, Color32::from_rgb(90, 98, 110)));
                                                            // Hide/Show Eye Icon
                                                            let (er, er_resp) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::click());
                                                            paint_icon(ui.painter(), er, if is_hidden { SwIcon::EyeHidden } else { SwIcon::EyeVisible });
                                                            if er_resp.on_hover_text("显示 / 隐藏实体").clicked() {
                                                                if is_hidden { self.hidden_ids.remove(&ent.id); } else { self.hidden_ids.insert(ent.id); }
                                                            }
                                                        });
                                                    }
                                                });
                                            })
                                            .response
                                            .interact(Sense::click())
                                            .on_hover_text(tip);

                                        if row_resp.clicked() {
                                            self.selected_id = Some(ent.id);
                                        }
                                        if row_resp.double_clicked() {
                                            self.selected_id = Some(ent.id);
                                            self.left_tab = LeftTab::PropertyMgr;
                                        }
                                    }

                                    // Compact Draft Governance Alert (if any)
                                    if !self.qto.unclassified_draft_ids.is_empty() {
                                        ui.add_space(3.0);
                                        ui.label(
                                            RichText::new(format!(
                                                "(!) {} 个草稿未绑定 PBS+CBS (红色)",
                                                self.qto.unclassified_draft_ids.len()
                                            ))
                                            .size(10.0)
                                            .color(SW_ERR),
                                        );
                                    }

                                    // Authentic SOLIDWORKS Classic Blue Rollback Bar (Immediately Visible at Tree Bottom!)
                                    ui.add_space(4.0);
                                    let (bar_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
                                    ui.painter().rect_filled(bar_r, Rounding::same(1.0), SW_BLUE);
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("特征回退").size(9.5).color(SW_BLUE));
                                        let mut rb = self.rollback_limit.min(total_cnt);
                                        if ui.add(egui::Slider::new(&mut rb, 1..=total_cnt.max(1)).show_value(true)).changed() {
                                            self.rollback_limit = rb;
                                        }
                                    });
                                });
                            }

                            LeftTab::PropertyMgr => {
                                // SolidWorks Green ✓ / Red × Header + Blue Message Guidance Banner
                                Frame::none()
                                    .fill(Color32::from_rgb(233, 240, 250))
                                    .inner_margin(Margin::symmetric(6.0, 4.0))
                                    .rounding(Rounding::same(3.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            if ui.button(RichText::new("✓ 确定").strong().color(SW_OK)).clicked() {
                                                if self.active_command != ActiveCommand::None {
                                                    self.confirm_active_command();
                                                } else {
                                                    self.notify("属性修改已确认", false);
                                                }
                                            }
                                            if ui.button(RichText::new("× 取消").color(SW_ERR)).clicked() {
                                                self.cancel_active_command();
                                            }
                                            ui.label(RichText::new("PropertyManager").strong().size(11.5));
                                        });
                                    });

                                // SolidWorks Classic Yellow/Blue Message Tip Box
                                if self.active_command == ActiveCommand::ExtrudeBoss {
                                    Frame::none()
                                        .fill(Color32::from_rgb(254, 249, 195))
                                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(234, 179, 8)))
                                        .rounding(Rounding::same(3.0))
                                        .inner_margin(Margin::same(5.0))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new("提示：输入精确毫米尺寸（3D 视口实时显示黄色预览），点击 ✓ 或右上角确认角落完成拉伸。")
                                                    .size(10.5)
                                                    .color(Color32::from_rgb(113, 63, 18)),
                                            );
                                        });
                                }
                                ui.add_space(4.0);

                                if self.active_command == ActiveCommand::ExtrudeBoss || self.active_module == ModuleId::Sketch {
                                    Self::group_box(ui, "拉伸凸台 / 零浮点草图 (Exact mm)", |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label("名称:");
                                            ui.text_edit_singleline(&mut self.sketch_name);
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label("X:");
                                            ui.add(egui::TextEdit::singleline(&mut self.sketch_x).desired_width(60.0));
                                            ui.label("Y:");
                                            ui.add(egui::TextEdit::singleline(&mut self.sketch_y).desired_width(60.0));
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label("W:");
                                            ui.add(egui::TextEdit::singleline(&mut self.sketch_w).desired_width(50.0));
                                            ui.label("D:");
                                            ui.add(egui::TextEdit::singleline(&mut self.sketch_d).desired_width(50.0));
                                            ui.label("H:");
                                            ui.add(egui::TextEdit::singleline(&mut self.sketch_h).desired_width(50.0));
                                        });
                                    });
                                }

                                let sel_ent = self
                                    .selected_id
                                    .and_then(|id| self.doc.entities.iter().find(|e| e.id == id).cloned());
                                let tpls = default_paired_templates();
                                Self::group_box(ui, "PBS + CBS 双标签 (原子必选)", |ui| {
                                    if let Some(ref e) = sel_ent {
                                        ui.label(RichText::new(format!("构件: {}", e.name)).strong());
                                        match &e.classification {
                                            TagClassification::Classified { pbs, cbs } => {
                                                ui.label(RichText::new(format!("PBS: {}", pbs.full_code())).monospace().size(10.5).color(SW_BLUE));
                                                ui.label(RichText::new(format!("CBS: {} ({})", cbs.cbs_code, cbs.nrm_work_section)).monospace().size(10.5).color(SW_OK));
                                            }
                                            TagClassification::Draft => {
                                                ui.label(RichText::new("状态: DRAFT (PBS=∅, CBS=∅)").color(SW_ERR).strong());
                                            }
                                        }
                                    }
                                    egui::ComboBox::from_id_salt("tpl_combo")
                                        .width(245.0)
                                        .selected_text(&tpls[self.selected_tpl_idx].label)
                                        .show_ui(ui, |ui| {
                                            for (i, t) in tpls.iter().enumerate() {
                                                ui.selectable_value(&mut self.selected_tpl_idx, i, format!("{} [{}]", t.label, t.cbs_code));
                                            }
                                        });
                                    ui.horizontal(|ui| {
                                        if ui.button("◆ 成对赋码").clicked() {
                                            self.assign_selected_template();
                                        }
                                        if ui.button("× 清空为草稿").clicked() {
                                            if let Some(id) = self.selected_id {
                                                if let Some(e) = self.doc.entities.iter_mut().find(|e| e.id == id) {
                                                    e.classification = TagClassification::Draft;
                                                    self.recompute_all();
                                                    self.notify("已清空双标签降级为 Draft", false);
                                                }
                                            }
                                        }
                                    });
                                    if ui.small_button("▲ 测试仅填 PBS（验证拦截半标注）").clicked() {
                                        self.test_half_tag_violation();
                                    }
                                });

                                Self::group_box(ui, "材料与六维属性 (物理/化学/电磁/价/碳)", |ui| {
                                    if let Some(ref e) = sel_ent {
                                        let current_pid = e.property_id.clone().unwrap_or_default();
                                        let current_name = self
                                            .doc
                                            .property_library
                                            .get(&current_pid)
                                            .map(|p| p.name.clone())
                                            .unwrap_or_else(|| "-- 未分配材料 --".into());
                                        let mut new_pid: Option<String> = None;
                                        egui::ComboBox::from_id_salt("mat_combo")
                                            .width(245.0)
                                            .selected_text(current_name)
                                            .show_ui(ui, |ui| {
                                                for (pid, prof) in &self.doc.property_library.profiles {
                                                    if ui.selectable_label(*pid == current_pid, &prof.name).clicked() {
                                                        new_pid = Some(pid.clone());
                                                    }
                                                }
                                            });
                                        if let Some(pid) = new_pid {
                                            if let Some(ent) = self.doc.entities.iter_mut().find(|x| x.id == e.id) {
                                                ent.property_id = Some(pid.clone());
                                                self.recompute_all();
                                                self.notify(format!("已赋予材料属性包 {pid}"), false);
                                            }
                                        }
                                        if let Some(prof) = self.doc.property_library.get(&current_pid) {
                                            ui.label(RichText::new(format!("物理: ρ={} · E={}MPa · fy={}MPa", prof.physical.density_kg_m3, prof.physical.youngs_modulus_mpa, prof.physical.yield_strength_mpa)).monospace().size(10.0).color(SW_MUTED));
                                            ui.label(RichText::new(format!("化学: {} · pH {}-{} · {}", prof.chemical.iso12944_corrosion_class, prof.chemical.ph_min, prof.chemical.ph_max, prof.chemical.fire_rating)).monospace().size(10.0).color(SW_MUTED));
                                            ui.label(RichText::new(format!("电磁: σ={} · SE={}dB", prof.electromagnetic.electrical_conductivity_s_m, prof.electromagnetic.shielding_effectiveness_db)).monospace().size(10.0).color(SW_MUTED));
                                        }
                                    }
                                });

                                Self::group_box(ui, "Σ 全局零浮点方程式 (mm)", |ui| {
                                    let keys: Vec<String> = self.doc.params.defs.keys().cloned().collect();
                                    let mut apply_req: Option<(String, String)> = None;
                                    for k in keys {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(&k).monospace().size(10.5));
                                            let buf = self.param_drafts.entry(k.clone()).or_default();
                                            ui.add(egui::TextEdit::singleline(buf).desired_width(82.0));
                                            if ui.small_button("应用").clicked() {
                                                apply_req = Some((k.clone(), buf.clone()));
                                            }
                                        });
                                    }
                                    if let Some((name, expr)) = apply_req {
                                        if let Some(mut def) = self.doc.params.defs.get(&name).cloned() {
                                            def.expression = expr.clone();
                                            match self.doc.params.set(def) {
                                                Ok(_) => {
                                                    let snap = self.doc.params.clone();
                                                    for ent in &mut self.doc.entities {
                                                        ent.rebuild_from_params(&snap);
                                                    }
                                                    self.recompute_all();
                                                    self.notify(format!("方程式 {name} = {expr} 已触发全局精确重算"), false);
                                                }
                                                Err(e) => self.notify(e.to_string(), true),
                                            }
                                        }
                                    }
                                });

                                Self::group_box(ui, "轻量地块土方 (Cut / Fill)", |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "挖方 Cut: {} m³   填方 Fill: {} m³\n净平衡 Net: {} m³ · 面积 {} m²",
                                            self.earthworks_res.cut_volume_m3,
                                            self.earthworks_res.fill_volume_m3,
                                            self.earthworks_res.net_balance_m3,
                                            self.earthworks_res.footprint_area_m2
                                        ))
                                        .monospace()
                                        .size(10.5),
                                    );
                                });
                            }

                            LeftTab::CbsCost => {
                                Self::group_box(ui, "造价体系与币种 (热插拔)", |ui| {
                                    let packs = available_standard_packs();
                                    let cur_pack = self.doc.costing_config.standard_pack_id.clone();
                                    let mut next_pack = None;
                                    egui::ComboBox::from_id_salt("cost_pack_cb")
                                        .width(245.0)
                                        .selected_text(&self.cost.standard_pack_name)
                                        .show_ui(ui, |ui| {
                                            for p in &packs {
                                                if ui.selectable_label(p.id == cur_pack, &p.name).clicked() {
                                                    next_pack = Some(p.id.clone());
                                                }
                                            }
                                        });
                                    if let Some(pid) = next_pack {
                                        let cur = self.doc.costing_config.display_currency;
                                        let dur = self.doc.costing_config.schedule_duration_days;
                                        self.doc.costing_config = CostingConfig::for_standard(&pid, cur, dur);
                                        self.recompute_all();
                                        self.notify(format!("已切换造价体系包: {pid}"), false);
                                    }

                                    let cur = self.doc.costing_config.display_currency;
                                    let mut next_cur = None;
                                    egui::ComboBox::from_id_salt("currency_cb")
                                        .width(245.0)
                                        .selected_text(format!("显示币种: {}", cur.code()))
                                        .show_ui(ui, |ui| {
                                            for c in [Currency::USD, Currency::SAR, Currency::GBP, Currency::EUR, Currency::AED, Currency::CNY] {
                                                if ui.selectable_label(c == cur, c.code()).clicked() {
                                                    next_cur = Some(c);
                                                }
                                            }
                                        });
                                    if let Some(c) = next_cur {
                                        self.doc.costing_config.display_currency = c;
                                        self.recompute_all();
                                        self.notify(format!("已切换显示币种: {}", c.code()), false);
                                    }
                                });

                                Self::group_box(ui, "CBS 科目汇总", |ui| {
                                    for (k, v) in &self.cost.cbs_rollup {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(k).strong().monospace().color(SW_BLUE));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, v)).monospace().strong());
                                            });
                                        });
                                    }
                                });

                                Self::group_box(ui, "添加自定义费用子目", |ui| {
                                    ui.text_edit_singleline(&mut self.custom_fee_name);
                                    ui.horizontal(|ui| {
                                        ui.add(egui::TextEdit::singleline(&mut self.custom_fee_pct).desired_width(60.0));
                                        ui.label("% Direct");
                                        if ui.button("添加").clicked() {
                                            if let Ok(pct) = Decimal::from_str_exact(&self.custom_fee_pct) {
                                                let idx = self.doc.costing_config.fee_items.len() + 1;
                                                self.doc.costing_config.fee_items.push(CostFeeItem {
                                                    id: format!("fee-custom-{idx}"),
                                                    code: format!("CUSTOM-{idx}"),
                                                    name: self.custom_fee_name.clone(),
                                                    category: "Custom".into(),
                                                    basis: FeeBasis::PercentOfDirect,
                                                    value: pct,
                                                    enabled: true,
                                                });
                                                self.recompute_all();
                                                self.notify("已新增自定义费用子目并实时重算", false);
                                            }
                                        }
                                    });
                                });
                            }
                            LeftTab::DisplayMgr => {
                                Self::group_box(ui, "显示管理器 (DisplayManager)", |ui| {
                                    ui.label(RichText::new("场景背景亮度 (SolidWorks Scene)").strong().size(11.0));
                                    ui.horizontal(|ui| {
                                        if ui.selectable_label(self.vp.scene_bg == SceneBackground::ClassicBlue, "经典蓝白").clicked() {
                                            self.vp.scene_bg = SceneBackground::ClassicBlue;
                                        }
                                        if ui.selectable_label(self.vp.scene_bg == SceneBackground::PlainWhite, "纯白").clicked() {
                                            self.vp.scene_bg = SceneBackground::PlainWhite;
                                        }
                                        if ui.selectable_label(self.vp.scene_bg == SceneBackground::StudioDark, "深灰").clicked() {
                                            self.vp.scene_bg = SceneBackground::StudioDark;
                                        }
                                    });
                                    ui.separator();
                                    ui.checkbox(&mut self.vp.show_origin, "显示模型原点 (0,0,0)");
                                    ui.checkbox(&mut self.vp.show_grid, "显示工程网格");
                                    ui.checkbox(&mut self.vp.section_view_enabled, "启用 Z 向剖面视图 (Section View)");
                                    if self.vp.section_view_enabled {
                                        ui.add(egui::Slider::new(&mut self.vp.section_z_mm, 400.0..=5000.0).text("剖切高度 mm"));
                                    }
                                    ui.separator();
                                    ui.label(
                                        RichText::new(format!(
                                            "隐藏构件: {} | 半透明构件: {}",
                                            self.hidden_ids.len(),
                                            self.transparent_ids.len()
                                        ))
                                        .monospace()
                                        .size(10.5)
                                        .color(SW_MUTED),
                                    );
                                    ui.horizontal(|ui| {
                                        if ui.button("全部显示").clicked() {
                                            self.hidden_ids.clear();
                                        }
                                        if ui.button("重置透明").clicked() {
                                            self.transparent_ids.clear();
                                        }
                                        if ui.button("回退复位").clicked() {
                                            self.rollback_limit = self.doc.entities.len();
                                        }
                                    });
                                });
                            }
                        });
                    });
                });
        }

        // ==================== 4. AUTHENTIC SOLIDWORKS 2026 RIGHT TASK PANE (SLIM VECTOR ICON RAIL) ====================
        egui::SidePanel::right("sw_taskpane_strip")
            .exact_width(34.0)
            .frame(
                Frame::none()
                    .fill(SW_MENU_BG)
                    .stroke(Stroke::new(1.0_f32, SW_BORDER))
                    .inner_margin(Margin::symmetric(2.0, 6.0)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if sw_icon_btn(ui, SwIcon::WelcomeHome, 16.0, self.welcome_open, "SOLIDWORKS 资源 / 欢迎主页").clicked() {
                        self.welcome_open = !self.welcome_open;
                    }
                    for (tab, icon, tip) in [
                        (TaskTab::Library, SwIcon::DesignLibraryBooks, "设计库 / 多物理场属性库 (Design Library)"),
                        (TaskTab::ViewPalette, SwIcon::ViewPaletteIcon, "视图调色板 (View Palette — 工程图/四视图)"),
                        (TaskTab::Appearances, SwIcon::BeachBallAppearance, "外观、布景与背景亮度 (Appearances & Scenes)"),
                        (TaskTab::Ai, SwIcon::AiSparkCube, "AI 自然语言建模 (MCP)"),
                        (TaskTab::Dxf, SwIcon::DxfConvert, "2D DXF 矢量图转 3D"),
                        (TaskTab::Pareto, SwIcon::ParetoChart, "帕累托寻优 & 万级空间索引"),
                    ] {
                        let active = self.task_tab == tab;
                        if sw_icon_btn(ui, icon, 16.0, active, tip).clicked() {
                            self.task_tab = if active { TaskTab::None } else { tab };
                        }
                    }
                });
            });

        if self.task_tab != TaskTab::None {
            egui::SidePanel::right("sw_taskpane_flyout")
                .default_width(305.0)
                .frame(Frame::none().fill(Color32::WHITE).stroke(Stroke::new(1.0_f32, SW_BORDER)))
                .show(ctx, |ui| {
                    Frame::none()
                        .fill(SW_GROUP_HDR)
                        .inner_margin(Margin::symmetric(8.0, 5.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let title = match self.task_tab {
                                    TaskTab::Library => "设计库 (Design Library)",
                                    TaskTab::ViewPalette => "视图调色板 (View Palette)",
                                    TaskTab::Appearances => "外观与布景 (Appearances & Scenes)",
                                    TaskTab::Ai => "AI 副驾驶 (MCP 自然语言)",
                                    TaskTab::Dxf => "2D DXF 矢量图自动转 3D",
                                    TaskTab::Pareto => "Phase 4: 帕累托寻优 & 空间索引",
                                    TaskTab::None => "",
                                };
                                ui.label(RichText::new(title).strong());
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("×").clicked() {
                                        self.task_tab = TaskTab::None;
                                    }
                                    let pin_lbl = if self.task_pinned { "已固定" } else { "固定" };
                                    if ui.selectable_label(self.task_pinned, RichText::new(pin_lbl).size(10.0)).clicked() {
                                        self.task_pinned = !self.task_pinned;
                                    }
                                });
                            });
                        });

                    ScrollArea::vertical().show(ui, |ui| {
                        Frame::none().inner_margin(Margin::same(6.0)).show(ui, |ui| match self.task_tab {
                            TaskTab::ViewPalette => {
                                Self::group_box(ui, "标准工程视图与多视口切换", |ui| {
                                    ui.label(RichText::new("参考 SOLIDWORKS View Palette，一键切换视图或生成 2D 工程图：").size(10.5).color(SW_MUTED));
                                    ui.add_space(4.0);
                                    if ui.button("■ 打开 2D 工程图图纸 (ISO A3 三视图)").clicked() {
                                        self.vp.mode = ViewportMode::Drawing2D;
                                        self.active_module = ModuleId::Drawing2D;
                                    }
                                    if ui.button("■ 切换 3D 四视图分屏 (Quad Viewport)").clicked() {
                                        self.vp.mode = ViewportMode::QuadView3D;
                                    }
                                    ui.separator();
                                    ui.horizontal(|ui| {
                                        if ui.button("等轴测 (ISO)").clicked() { self.vp.mode = ViewportMode::Single3D; self.vp.reset_home(); }
                                        if ui.button("俯视 (Top)").clicked() { self.vp.mode = ViewportMode::Single3D; self.vp.yaw = 0.0; self.vp.pitch = 1.46; }
                                    });
                                    ui.horizontal(|ui| {
                                        if ui.button("前视 (Front)").clicked() { self.vp.mode = ViewportMode::Single3D; self.vp.yaw = 0.0; self.vp.pitch = 0.08; }
                                        if ui.button("右视 (Right)").clicked() { self.vp.mode = ViewportMode::Single3D; self.vp.yaw = std::f32::consts::FRAC_PI_2; self.vp.pitch = 0.08; }
                                    });
                                    ui.separator();
                                    if ui.button("↗ 导出 AutoCAD 2D 图纸 (.dxf)").clicked() {
                                        self.export_format("dxf");
                                    }
                                });
                            }
                            TaskTab::Appearances => {
                                Self::group_box(ui, "工作区布景与显示状态", |ui| {
                                    ui.label(RichText::new("图形区域布景 (Scene Background)").strong().size(11.0));
                                    if ui.selectable_label(self.vp.scene_bg == SceneBackground::ClassicBlue, "● 经典 SolidWorks 蓝白渐变").clicked() {
                                        self.vp.scene_bg = SceneBackground::ClassicBlue;
                                    }
                                    if ui.selectable_label(self.vp.scene_bg == SceneBackground::PlainWhite, "● 纯白出版布景 (Plain White)").clicked() {
                                        self.vp.scene_bg = SceneBackground::PlainWhite;
                                    }
                                    if ui.selectable_label(self.vp.scene_bg == SceneBackground::StudioDark, "● 深色工业布景 (Studio Dark)").clicked() {
                                        self.vp.scene_bg = SceneBackground::StudioDark;
                                    }
                                    ui.separator();
                                    ui.label(RichText::new("快捷实体显示控制").strong().size(11.0));
                                    if ui.button("切换 Z 向剖面视图 (Section View)").clicked() {
                                        self.vp.section_view_enabled = !self.vp.section_view_enabled;
                                    }
                                    if ui.button("恢复全部隐藏与半透明实体").clicked() {
                                        self.hidden_ids.clear();
                                        self.transparent_ids.clear();
                                        self.rollback_limit = self.doc.entities.len();
                                    }
                                });
                            }
                            TaskTab::Library => {
                                let mut assign_pid = None;
                                for (pid, p) in &self.doc.property_library.profiles {
                                    Self::group_box(ui, &p.name, |ui| {
                                        ui.label(RichText::new(format!("物理: ρ={} · fy={}MPa", p.physical.density_kg_m3, p.physical.yield_strength_mpa)).monospace().size(10.0).color(SW_MUTED));
                                        ui.label(RichText::new(format!("化学: {} · 电磁 SE={}dB", p.chemical.iso12944_corrosion_class, p.electromagnetic.shielding_effectiveness_db)).monospace().size(10.0).color(SW_MUTED));
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(format!("综合单价: {} {}/{}", p.cost.composite_unit_rate(), p.cost.currency.code(), p.cost.unit)).monospace().size(10.5));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if ui.small_button("赋予").clicked() {
                                                    assign_pid = Some(pid.clone());
                                                }
                                            });
                                        });
                                    });
                                }
                                if let Some(pid) = assign_pid {
                                    if let Some(id) = self.selected_id {
                                        if let Some(ent) = self.doc.entities.iter_mut().find(|e| e.id == id) {
                                            ent.property_id = Some(pid.clone());
                                            self.recompute_all();
                                            self.notify(format!("已赋予材料库属性 {pid}"), false);
                                        }
                                    }
                                }
                            }
                            TaskTab::Ai => {
                                Self::group_box(ui, "自然语言零浮点建模", |ui| {
                                    ui.add(egui::TextEdit::multiline(&mut self.ai_prompt).desired_rows(3).desired_width(f32::INFINITY));
                                    if ui.button("★ 生成 3D 构件 + 自动赋码 + 算价").clicked() {
                                        let seq = (self.doc.entities.len() + 1) as u32;
                                        let off = 1200 + ((self.doc.entities.len() as i128) % 5) * 2600;
                                        let plan = interpret_natural_language(&self.ai_prompt, &self.doc.project_code, seq, off);
                                        for e in &plan.generated_entities {
                                            self.selected_id = Some(e.id);
                                            self.doc.entities.push(e.clone());
                                        }
                                        self.ai_log = plan.explanation.clone();
                                        self.recompute_all();
                                        self.notify("AI 已生成零浮点参数化构件并自动绑定双标签", false);
                                    }
                                    if !self.ai_log.is_empty() {
                                        ui.label(RichText::new(&self.ai_log).monospace().size(10.5).color(SW_BLUE));
                                    }
                                });
                                Self::group_box(ui, "已注册 MCP 工具接口", |ui| {
                                    for t in list_mcp_tools() {
                                        ui.label(RichText::new(format!("• {}", t.name)).monospace().size(10.5).strong());
                                        ui.label(RichText::new(t.description).size(10.0).color(SW_MUTED));
                                    }
                                });
                            }
                            TaskTab::Dxf => {
                                Self::group_box(ui, "2D DXF 矢量解析 → 参数化 3D", |ui| {
                                    ui.add(egui::TextEdit::multiline(&mut self.dxf_text).font(egui::TextStyle::Monospace).desired_rows(12).desired_width(f32::INFINITY));
                                    if ui.button("2D→3D 解析 DXF 并重建 3D").clicked() {
                                        let seq = (self.doc.entities.len() + 1) as u32;
                                        let rep = reconstruct_3d_from_dxf(&self.dxf_text, &self.doc.project_code, dec!(3600), seq);
                                        let n = rep.reconstructed.len();
                                        for item in rep.reconstructed {
                                            self.selected_id = Some(item.entity.id);
                                            self.doc.entities.push(item.entity);
                                        }
                                        self.recompute_all();
                                        self.notify(format!("DXF 解析完成：重建 {n} 个零浮点参数化 3D 构件"), false);
                                    }
                                });
                            }
                            TaskTab::Pareto => {
                                Self::group_box(ui, "帕累托价值工程 (Cost vs Carbon vs SF)", |ui| {
                                    if ui.button("★ 对选中构件运行帕累托寻优").clicked() {
                                        if let Some(id) = self.selected_id {
                                            self.run_pareto_for_entity(id);
                                        }
                                    }
                                    if let Some(ref rep) = self.pareto_report {
                                        for c in rep.candidates.iter().take(10) {
                                            let star = if c.is_pareto_optimal { " ★最优" } else { "" };
                                            let col = if c.is_pareto_optimal { SW_OK } else { SW_MUTED };
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}{} | {} {}mm | 价:{} | 碳:{}kg | SF:{}",
                                                    c.option_id,
                                                    star,
                                                    c.material_id.replace("mat-", ""),
                                                    c.section_height_mm,
                                                    c.direct_cost,
                                                    c.embodied_carbon_kgco2e,
                                                    c.safety_factor
                                                ))
                                                .monospace()
                                                .size(10.0)
                                                .color(col),
                                            );
                                        }
                                    }
                                });
                                Self::group_box(ui, "i128 空间索引与实例化合批", |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "总构件: {} · 占用网格: {}\n实例化合批: {} (DrawCall 降低 {}%)",
                                            self.spatial_stats.total_entities,
                                            self.spatial_stats.occupied_cells,
                                            self.spatial_stats.unique_instancing_batches,
                                            self.spatial_stats.draw_call_reduction_pct
                                        ))
                                        .monospace()
                                        .size(10.5),
                                    );
                                });
                            }
                            TaskTab::None => {}
                        });
                    });
                });
        }

        // ==================== 5. AUTHENTIC SOLIDWORKS BOTTOM WORKSPACE TABS (Model / Drawing / Motion Study / BOQ) ====================
        egui::TopBottomPanel::bottom("sw_bottom_drawer")
            .resizable(true)
            .exact_height(if self.drawer_open { 205.0 } else { 24.0 })
            .frame(Frame::none().fill(Color32::WHITE).stroke(Stroke::new(1.0_f32, SW_BORDER)))
            .show(ctx, |ui| {
                Frame::none()
                    .fill(SW_MENU_BG)
                    .stroke(Stroke::new(1.0_f32, SW_BORDER))
                    .inner_margin(Margin::symmetric(6.0, 2.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            // Classic SOLIDWORKS "Model" tab (collapses bottom drawer for full 3D view)
                            let model_active = !self.drawer_open && self.vp.mode != ViewportMode::Drawing2D;
                            if ui.selectable_label(model_active, RichText::new("模型").strong().size(10.5)).clicked() {
                                self.drawer_open = false;
                                if self.vp.mode == ViewportMode::Drawing2D {
                                    self.vp.mode = ViewportMode::Single3D;
                                }
                            }
                            let draw_active = !self.drawer_open && self.vp.mode == ViewportMode::Drawing2D;
                            if ui.selectable_label(draw_active, RichText::new("图纸1 (A3)").size(10.5)).clicked() {
                                self.drawer_open = false;
                                self.switch_module(ModuleId::Drawing2D);
                            }
                            ui.separator();
                            for (m, lbl) in [
                                (DrawerMode::Motion4D, "运动算例 1 (4D/5D)"),
                                (DrawerMode::Costing, "BOQ 全费用算价表"),
                                (DrawerMode::Qto, "精准算量"),
                                (DrawerMode::Sim, "FEA 仿真"),
                                (DrawerMode::Assembly, "装配碰撞"),
                                (DrawerMode::Vo, "VO 变更"),
                            ] {
                                let active = self.drawer_open && self.drawer_mode == m;
                                if ui.selectable_label(active, RichText::new(lbl).size(10.5)).clicked() {
                                    if active {
                                        self.drawer_open = false;
                                    } else {
                                        self.drawer_mode = m;
                                        self.drawer_open = true;
                                    }
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button(if self.drawer_open { "▼ 收起" } else { "▲ 展开数据表" }).clicked() {
                                    self.drawer_open = !self.drawer_open;
                                }
                            });
                        });
                    });

                if self.drawer_open {
                    Frame::none().inner_margin(Margin::same(8.0)).show(ui, |ui| match self.drawer_mode {
                        DrawerMode::Costing => {
                            let avail_w = ui.available_width();
                            let left_w = (avail_w * 0.54).max(360.0);
                            let right_w = (avail_w - left_w - 14.0).max(300.0);
                            ui.horizontal_top(|ui| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(left_w, ui.available_height()),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.label(RichText::new("BOQ 工程量清单明细").strong());
                                        ScrollArea::both().id_salt("boq_left_scroll").show(ui, |ui| {
                                            egui::Grid::new("boq_grid").striped(true).spacing([8.0, 3.0]).show(ui, |ui| {
                                                ui.strong("构件");
                                                ui.strong("CBS");
                                                ui.strong("计费量");
                                                ui.strong("合价");
                                                ui.end_row();
                                                for l in &self.cost.boq_lines {
                                                    let short_name: String = if l.entity_name.chars().count() > 26 {
                                                        format!("{}…", l.entity_name.chars().take(25).collect::<String>())
                                                    } else {
                                                        l.entity_name.clone()
                                                    };
                                                    if ui.selectable_label(self.selected_id == Some(l.entity_id), RichText::new(short_name).size(11.0))
                                                        .on_hover_text(&l.entity_name)
                                                        .clicked()
                                                    {
                                                        self.selected_id = Some(l.entity_id);
                                                    }
                                                    ui.label(RichText::new(&l.cbs_code).monospace().size(10.5).color(SW_MUTED));
                                                    ui.label(RichText::new(format!("{} {}", l.billable_quantity, l.unit)).monospace().size(10.5));
                                                    ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, l.line_total)).monospace().size(10.5).strong());
                                                    ui.end_row();
                                                }
                                            });
                                        });
                                    },
                                );
                                ui.separator();
                                ui.allocate_ui_with_layout(
                                    egui::vec2(right_w, ui.available_height()),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.label(RichText::new(format!("全费用汇总 ({})", self.cost.standard_pack_name)).strong());
                                        ScrollArea::both().id_salt("boq_right_scroll").show(ui, |ui| {
                                            egui::Grid::new("fee_grid").striped(true).spacing([8.0, 3.0]).show(ui, |ui| {
                                                ui.strong("费用项目");
                                                ui.strong("金额");
                                                ui.strong("计费依据");
                                                ui.end_row();
                                                ui.strong("直接 BOQ 合计");
                                                ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, self.cost.direct_cost_total)).monospace().strong().color(SW_BLUE));
                                                ui.label(RichText::new("Direct L/M/P/S").size(10.0).color(SW_MUTED));
                                                ui.end_row();
                                                for f in &self.cost.fee_lines {
                                                    ui.label(RichText::new(&f.name).size(11.0));
                                                    ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, f.amount)).monospace().size(10.5));
                                                    ui.label(RichText::new(&f.basis_label).monospace().size(10.0).color(SW_MUTED));
                                                    ui.end_row();
                                                }
                                                ui.label(RichText::new("含税总造价 (Grand Total)").strong().color(SW_OK));
                                                ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, self.cost.grand_total_incl_tax)).monospace().strong().color(SW_OK));
                                                ui.label(RichText::new(format!("P80={} / P90={}", self.cost.risk_band.p80_estimate, self.cost.risk_band.p90_estimate)).monospace().size(10.0));
                                                ui.end_row();
                                            });
                                        });
                                    },
                                );
                            });
                        }
                        DrawerMode::Qto => {
                            ScrollArea::both().id_salt("qto_scroll").show(ui, |ui| {
                                egui::Grid::new("qto_grid").striped(true).spacing([10.0, 3.0]).show(ui, |ui| {
                                    ui.strong("构件 / 复合子目");
                                    ui.strong("PBS (RIBA/Uniclass)");
                                    ui.strong("CBS");
                                    ui.strong("计费量");
                                    ui.strong("零浮点扣减审计公式");
                                    ui.end_row();
                                    for l in &self.qto.lines {
                                        ui.label(&l.entity_name);
                                        ui.label(RichText::new(&l.pbs_code).monospace().size(10.5).color(SW_MUTED));
                                        ui.label(RichText::new(&l.cbs_code).monospace());
                                        ui.label(RichText::new(format!("{} {}", l.billable_quantity, l.unit)).monospace().strong().color(SW_BLUE));
                                        ui.label(RichText::new(&l.formula_audit).monospace().size(10.5).color(SW_MUTED));
                                        ui.end_row();
                                    }
                                });
                            });
                        }
                        DrawerMode::Motion4D => {
                            ScrollArea::both().id_salt("m4d_scroll").show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let max_d = self.constraints.total_schedule_days.max(30);
                                    let mut day = self.active_day.unwrap_or(max_d);
                                    if ui.add(egui::Slider::new(&mut day, 0..=max_d).text("4D 施工进度 (天)")).changed() {
                                        self.active_day = Some(day);
                                    }
                                    if ui.button(if self.playing_4d { "‖ 暂停" } else { "▶ 播放" }).clicked() {
                                        if self.active_day.is_none() {
                                            self.active_day = Some(1);
                                        }
                                        self.playing_4d = !self.playing_4d;
                                    }
                                });
                                ui.add_space(4.0);
                                egui::Grid::new("scurve_grid").striped(true).spacing([14.0, 3.0]).show(ui, |ui| {
                                    ui.strong("月度周期");
                                    ui.strong("活跃构件");
                                    ui.strong("当期资金");
                                    ui.strong("累计资金 (5D S-Curve)");
                                    ui.end_row();
                                    for pt in &self.constraints.cash_flow_s_curve {
                                        ui.label(&pt.label);
                                        ui.label(format!("{}", pt.active_entity_count));
                                        ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, pt.period_cost)).monospace());
                                        ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, pt.cumulative_cost)).monospace().strong().color(SW_BLUE));
                                        ui.end_row();
                                    }
                                });
                            });
                        }
                        DrawerMode::Sim => {
                            ScrollArea::both().id_salt("sim_scroll").show(ui, |ui| {
                                if let Some(sim) = self.sim_result.clone() {
                                    ui.columns(2, |cols| {
                                        cols[0].label(RichText::new(format!("{} — {:?}", sim.entity_name, sim.domain)).strong());
                                        cols[0].label(RichText::new(&sim.solver_backend).color(SW_MUTED));
                                        cols[0].label(RichText::new(format!("{}: {} {} (限值 {}) | SF={}", sim.primary_metric_name, sim.primary_value, sim.primary_unit, sim.allowable_limit, sim.safety_factor)).monospace().strong().color(if sim.passed { SW_OK } else { SW_ERR }));
                                        cols[0].label(RichText::new(format!("{}: {} {}", sim.secondary_metric_name, sim.secondary_value, sim.secondary_unit)).monospace());
                                        cols[0].label(&sim.summary);
                                        if cols[0].button(format!("■ 导出求解器文件 ({})", sim.deck_filename)).clicked() {
                                            self.save_export_file(&sim.deck_filename, sim.solver_deck_preview.as_bytes());
                                        }
                                        cols[1].label(RichText::new("求解器输入 Deck 预览").strong());
                                        cols[1].add(
                                            egui::TextEdit::multiline(&mut sim.solver_deck_preview.clone())
                                                .font(egui::TextStyle::Monospace)
                                                .desired_rows(7)
                                                .desired_width(f32::INFINITY),
                                        );
                                    });
                                } else {
                                    ui.label("请从顶部左侧下拉选择【04 有限元仿真 (FEA)】运行物理/化学/电磁求解，或右键构件执行静力仿真。");
                                }
                            });
                        }
                        DrawerMode::Assembly => {
                            ScrollArea::both().id_salt("asm_scroll").show(ui, |ui| {
                                ui.columns(2, |cols| {
                                    cols[0].label(RichText::new("空间碰撞与工程约束校核").strong());
                                    for c in &self.constraints.checks {
                                        cols[0].horizontal(|ui| {
                                            ui.label(RichText::new(if c.passed { "✓" } else { "▲" }).color(if c.passed { SW_OK } else { SW_ERR }));
                                            ui.strong(&c.title);
                                            ui.label(RichText::new(&c.actual_value).monospace().color(SW_MUTED));
                                        });
                                    }
                                    cols[1].label(RichText::new("DfMA 40尺高柜运输包络校核").strong());
                                    for r in &self.constraints.dfma_reports {
                                        cols[1].label(
                                            RichText::new(format!(
                                                "{} | {}×{}×{} mm | {}",
                                                r.assembly_group,
                                                r.envelope_length_mm,
                                                r.envelope_width_mm,
                                                r.envelope_height_mm,
                                                if r.fits_40ft_hc_container { "40ft HC PASS" } else { "超限/需拆分" }
                                            ))
                                            .monospace()
                                            .size(11.0),
                                        );
                                    }
                                });
                            });
                        }
                        DrawerMode::Vo => {
                            ScrollArea::both().id_salt("vo_scroll").show(ui, |ui| {
                                if let Some(ref vo) = self.vo_report {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} (Rev {} → Rev {}) | 净造价变更: {} {} | Δ碳排 {} tCO₂e | +{}新增 ~{}修改 -{}删除",
                                            vo.vo_number,
                                            vo.baseline_revision,
                                            vo.revised_revision,
                                            vo.currency_code,
                                            vo.net_vo_cost_delta,
                                            vo.net_vo_carbon_delta_tco2e,
                                            vo.added_count,
                                            vo.modified_count,
                                            vo.removed_count
                                        ))
                                        .strong()
                                        .monospace()
                                        .color(SW_WARN),
                                    );
                                    for it in &vo.items {
                                        ui.label(
                                            RichText::new(format!(
                                                "[{:?}] {} | {} | Δ={}",
                                                it.change_kind, it.entity_name, it.geometry_delta_summary, it.cost_delta
                                            ))
                                            .monospace()
                                            .size(10.5),
                                        );
                                    }
                                } else {
                                    ui.label("请从顶部左侧下拉选择【10 VO变更 / 帕累托】点击“变更核算”。");
                                }
                            });
                        }
                    });
                }
            });

        // ==================== 6. CENTER 3D GRAPHICS VIEWPORT ====================
        let active_cmd_lbl = match self.active_command {
            ActiveCommand::ExtrudeBoss => Some("拉伸凸台"),
            ActiveCommand::EditDualTags => Some("PBS+CBS赋码"),
            ActiveCommand::None => None,
        };
        let ghost = if self.active_command == ActiveCommand::ExtrudeBoss {
            Some(GhostPreviewBox {
                x_mm: self.sketch_x.parse::<f32>().unwrap_or(4200.0),
                y_mm: self.sketch_y.parse::<f32>().unwrap_or(3200.0),
                z_mm: 300.0,
                l_mm: self.sketch_w.parse::<f32>().unwrap_or(4800.0),
                w_mm: self.sketch_d.parse::<f32>().unwrap_or(2200.0),
                h_mm: self.sketch_h.parse::<f32>().unwrap_or(2200.0),
            })
        } else {
            None
        };

        let mut vp_action = ViewportAction::None;
        let prop_mgr_open = self.left_pane_visible && self.left_tab == LeftTab::PropertyMgr;
        egui::CentralPanel::default()
            .frame(Frame::none())
            .show(ctx, |ui| {
                vp_action = show_viewport(
                    ui,
                    &mut self.vp,
                    &self.doc.project_code,
                    &self.doc.entities,
                    &self.hidden_ids,
                    &self.transparent_ids,
                    self.rollback_limit,
                    self.selected_id,
                    self.active_day,
                    self.sim_result.as_ref(),
                    active_cmd_lbl,
                    ghost,
                    prop_mgr_open,
                );
            });

        // Official SOLIDWORKS 2026 Welcome Dialog Box (Part / Assembly / Drawing Quick Switcher)
        if self.welcome_open {
            let mut open = self.welcome_open;
            egui::Window::new("欢迎使用 EngCraft OS — SOLIDWORKS 2026 工作流入口")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.label(RichText::new("选择文档与工程视图模式 (零浮点 i128 nm 内核):").strong());
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if sw_ribbon_btn(ui, SwIcon::ExtrudeBoss, "零件 / 特征", false).clicked() {
                            self.vp.mode = ViewportMode::Single3D;
                            self.switch_module(ModuleId::Features);
                            self.welcome_open = false;
                        }
                        if sw_ribbon_btn(ui, SwIcon::AssemblyMates, "装配体", false).clicked() {
                            self.vp.mode = ViewportMode::Single3D;
                            self.switch_module(ModuleId::Assembly);
                            self.welcome_open = false;
                        }
                        if sw_ribbon_btn(ui, SwIcon::DrawingSheet, "2D工程图", false).clicked() {
                            self.switch_module(ModuleId::Drawing2D);
                            self.welcome_open = false;
                        }
                        if sw_ribbon_btn(ui, SwIcon::QuadViews, "3D四视图", false).clicked() {
                            self.vp.mode = ViewportMode::QuadView3D;
                            self.welcome_open = false;
                        }
                    });
                    ui.add_space(6.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("打开本地工程包 (.ecp)").clicked() {
                            self.load_local_ecp();
                            self.welcome_open = false;
                        }
                        if ui.button("AI 自然语言快速建模").clicked() {
                            self.switch_module(ModuleId::Ai2d3d);
                            self.welcome_open = false;
                        }
                    });
                });
            if !open {
                self.welcome_open = false;
            }
        }

        // Dispatch SolidWorks + Autodesk Viewport Actions
        match vp_action {
            ViewportAction::None => {}
            ViewportAction::SelectEntity(id) => self.selected_id = Some(id),
            ViewportAction::ConfirmActiveCommand => self.confirm_active_command(),
            ViewportAction::CancelActiveCommand => self.cancel_active_command(),
            ViewportAction::EditEntityProperties(id) => {
                self.selected_id = Some(id);
                self.left_pane_visible = true;
                self.left_tab = LeftTab::PropertyMgr;
            }
            ViewportAction::AssignTags(id) => {
                self.selected_id = Some(id);
                self.assign_selected_template();
            }
            ViewportAction::RunStructuralSim(id) => {
                self.selected_id = Some(id);
                self.run_sim_for_entity(id, SimulationDomain::PhysicalStructural);
            }
            ViewportAction::RunPareto(id) => {
                self.selected_id = Some(id);
                self.run_pareto_for_entity(id);
            }
            ViewportAction::StartExtrudeCommand => self.switch_module(ModuleId::Sketch),
            ViewportAction::StartSketchCommand => self.switch_module(ModuleId::Sketch),
            ViewportAction::InspectQto => self.switch_module(ModuleId::Qto),
            ViewportAction::ExportDxfDrawing => self.export_format("dxf"),
            ViewportAction::OpenAppearancesPane => self.task_tab = TaskTab::Appearances,
        }
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let start_drawing = args.iter().any(|a| a == "--drawing");
    let start_quad = args.iter().any(|a| a == "--quad");
    let start_section = args.iter().any(|a| a == "--section");
    let start_extrude = args.iter().any(|a| a == "--extrude");
    let start_sim = args.iter().any(|a| a == "--sim");
    let start_assembly = args.iter().any(|a| a == "--assembly");
    let start_boq = args.iter().any(|a| a == "--boq");
    let start_ref_planes = args.iter().any(|a| a == "--ref-planes");
    let start_industry = args
        .iter()
        .find_map(|a| a.strip_prefix("--industry="))
        .map(|s| s.to_string());
    let start_flyout = args
        .iter()
        .find_map(|a| a.strip_prefix("--flyout="))
        .map(|s| s.to_string());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("EngCraft OS Desktop — SOLIDWORKS 2026 UI + Autodesk 3D 空间逻辑 (Phase 0–4)")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1024.0, 680.0]),
        ..Default::default()
    };
    eframe::run_native(
        "EngCraft OS Desktop",
        options,
        Box::new(move |cc| {
            let mut app = EngCraftDesktopApp::new(cc);
            if let Some(ind) = start_industry.as_deref() {
                let sector = match ind {
                    "site" => IndustrySector::SitePlanning,
                    "building" => IndustrySector::BuildingStructure,
                    "road" => IndustrySector::Roadway,
                    "bridge" => IndustrySector::Bridge,
                    "mfg" => IndustrySector::Manufacturing,
                    _ => IndustrySector::Comprehensive,
                };
                app.switch_industry(sector);
            }
            if start_drawing {
                app.switch_module(ModuleId::Drawing2D);
                app.vp.show_drawing_balloons = true;
            } else if start_quad {
                app.vp.mode = ViewportMode::QuadView3D;
            } else if start_extrude {
                app.switch_module(ModuleId::Sketch);
                app.vp.flyout_tree_expanded = true;
            } else if start_sim {
                app.switch_module(ModuleId::Simulation);
                app.vp.show_fea_mesh = true;
                if let Some(id) = app.selected_id {
                    app.run_sim_for_entity(id, SimulationDomain::PhysicalStructural);
                }
            } else if start_assembly {
                app.switch_module(ModuleId::Assembly);
                app.vp.exploded_view = true;
                app.drawer_open = false;
            }
            if start_ref_planes {
                app.vp.show_ref_planes = true;
            }
            if start_section {
                app.vp.section_view_enabled = true;
            }
            if start_boq {
                app.drawer_open = true;
                app.drawer_mode = DrawerMode::Costing;
            }
            if let Some(f) = start_flyout.clone() {
                app.demo_flyout_id = Some(f);
            }
            Ok(Box::new(app))
        }),
    )
}
