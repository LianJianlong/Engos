#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod ai_vo;
mod assembly;
mod cad;
mod drawing;
mod motion4d;
mod schedule;
mod review;
mod props;
mod qto_cost;
mod sim;
mod workflow;
mod project;
mod commands;
mod compact_ui;
mod localize;
#[cfg(test)] mod compact_ui_tests;
mod manager;
mod proposal;
mod audit;
mod exchange;
mod recovery;
mod library;
mod obj;
mod icons;
mod sync;
#[cfg(test)]
mod seed;
mod theme;
mod viewport;

use chrono::Utc;
use eframe::egui;
use egui::{Color32, Frame, Margin, RichText, Rounding, ScrollArea, Sense, Stroke, Ui, Vec2};
use eng_ai::{interpret_natural_language, reconstruct_3d_from_dxf};
use eng_bim::{
    EarthworksResult, EngineeringEntity, EntityCategory, ParametricBindings, TimeConstraint,
};
use eng_bundle::{pack_ecp_bundle, unpack_ecp_bundle, ProjectDocument};
use eng_constraints::{evaluate_constraints, ConstraintEvaluationReport, CustomRuleSpec};
use eng_core::{
    Currency, ExactDimension3D, FixedLength, FixedPoint3D, FxRates, Sketch2D,
};
use eng_costing::{
    available_standard_packs, evaluate_costing, CostFeeItem, CostSummaryReport,
    FeeBasis,
};
use eng_interop::{
    export_dxf_plan, export_ifc43, export_solidcraft_script, export_step_ap242,
};
use eng_phase4::{
    run_pareto_optimization, ExactSpatialIndex, LargeSceneSpatialStats,
    ParetoOptimizationReport, VariationOrderReport,
};
use eng_qto::{run_qto, QtoReport};
use eng_sim::{
    export_mujoco_mjcf, SimulationDomain, SimulationRequest, SimulationResult,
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
    Audit,
    Phase4Vo,
    SyncOperation,
}

impl ModuleId {
    const ALL: [Self; 12] = [
        Self::Sketch,
        Self::Features,
        Self::Drawing2D,
        Self::Props,
        Self::Simulation,
        Self::Assembly,
        Self::Motion4D,
        Self::Qto,
        Self::Costing,
        Self::Audit,
        Self::Phase4Vo,
        Self::SyncOperation,
    ];

    fn label(&self) -> &'static str {
        match self {
            Self::Sketch => "01 草图 (Sketch)",
            Self::Features => "02 模型 / 3D-BIM",
            Self::Drawing2D => "03 工程图 (Drawing 2D)",
            Self::Props => "04 属性与PBS/CBS",
            Self::Simulation => "05 仿真与解析筛查",
            Self::Assembly => "06 装配体 (Assembly)",
            Self::Motion4D => "07 4D 模拟与碰撞",
            Self::Qto => "08 精准算量 (QTO)",
            Self::Costing => "09 多体系算价 (BOQ)",
            Self::Audit => "10 审计与合规",
            Self::SyncOperation => "12 协同 SyncOperation",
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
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

    fn recommended_modules(self) -> [ModuleId; 4] {
        use ModuleId::*;
        match self {
            Self::SitePlanning => [Sketch, Props, Qto, Costing],
            Self::BuildingStructure => [Features, Props, Drawing2D, Qto],
            Self::Roadway => [Sketch, Features, Motion4D, Costing],
            Self::Bridge => [Features, Simulation, Assembly, Drawing2D],
            Self::Manufacturing => [Assembly, Features, Simulation, Drawing2D],
            Self::Comprehensive => [Features, Qto, Costing, Phase4Vo],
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UiLang {
    ZhCn,
    EnUs,
}

impl UiLang {
    fn text<'a>(&self,zh:&'a str,en:&'a str)->&'a str{if *self==Self::EnUs{en}else{zh}}
    fn toggle(&mut self) {
        *self = match self {
            Self::ZhCn => Self::EnUs,
            Self::EnUs => Self::ZhCn,
        };
    }

    fn badge(&self) -> &'static str {
        match self {
            Self::ZhCn => "简中 / EN",
            Self::EnUs => "EN / 简中",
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
    Tree,
    None,
    Library,
    ViewPalette,
    Appearances,
    Ai,
    Dxf,
    Pareto,
}

#[cfg(test)]
const SAMPLE_DXF: &str = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nWALL_EAST_ANNEX\n10\n16200\n20\n1000\n30\n0\n11\n16200\n21\n7000\n31\n0\n0\nLINE\n8\nWALL_EAST_ANNEX\n10\n16200\n20\n7000\n30\n0\n11\n16450\n21\n7000\n31\n0\n0\nTEXT\n8\nWALL_EAST_ANNEX\n10\n16200\n20\n1000\n40\n250\n1\nAnnex East Wall H=4200mm\n0\nLINE\n8\nSKID_PUMP_UNIT\n10\n17200\n20\n2000\n30\n0\n11\n20800\n21\n2000\n31\n0\n0\nLINE\n8\nSKID_PUMP_UNIT\n10\n20800\n20\n2000\n30\n0\n11\n20800\n21\n4200\n31\n0\n0\nTEXT\n8\nSKID_PUMP_UNIT\n10\n17200\n20\n2000\n40\n250\n1\nBooster Pump Skid H=2400mm\n0\nENDSEC\n0\nEOF\n";

struct IndustryDraft {
    module: ModuleId,
    fields: [String; 6],
    template: Option<usize>,
}

struct EngCraftDesktopApp {
    industry_drafts: BTreeMap<IndustrySector, IndustryDraft>,
    reset_ribbon: bool,
    sync: sync::Sync,
    cad: cad::Cad,
    drawing: drawing::Drawing,
    props_state: props::PropsState,
    sim_state: sim::SimState,
    assembly_state: assembly::AssemblyState,
    motion4d_state: motion4d::Motion4DState,
    qto_cost_state: qto_cost::QtoCostState,
    doc: ProjectDocument,
    baseline: eng_bundle::VoBaseline,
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
    // Autodesk-style Status Bar Drafting & Snap Toggles
    snap_grid: bool,
    ortho_mode: bool,
    osnap_enabled: bool,
    polar_tracking: bool,
    hidden_ids: HashSet<Uuid>,
    transparent_ids: HashSet<Uuid>,
    rollback_limit: usize, // SolidWorks FeatureManager blue Rollback Bar
    unit_system: UnitSystem,
    ui_lang: UiLang,
    ui_lang_path:Option<PathBuf>,
    welcome_open: bool,
    task_pinned: bool,
    manager: manager::Manager,
    geometry: workflow::Geometry,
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
    selected_tpl_idx: Option<usize>,
    sim_result: Option<SimulationResult>,
    proposals: proposal::Proposals,
    catalog:library::Catalog,
    recovery:recovery::Recovery,
    cad_job:Option<exchange::Job>, dxf_height:f64,
    ai_prompt: String,
    dxf_text: String,
    vo_report: Option<VariationOrderReport>,
    pareto_report: Option<ParetoOptimizationReport>,
    custom_fee_name: String,
    custom_fee_pct: String,
    guide_open: bool,
    sidebar:compact_ui::SidebarState,
    project_file: String,
    export_dir: PathBuf,
    status_toast: Option<(String, bool)>,
    demo_flyout_id: Option<String>,
}

impl EngCraftDesktopApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_solidworks_theme(&cc.egui_ctx);
        let mut a=Self::blank();a.ui_lang_path=localize::preference_path();if let Some(p)=&a.ui_lang_path{a.ui_lang=localize::read_language(p);}localize::set_context(&cc.egui_ctx,a.ui_lang);a
    }

    fn blank() -> Self {
        Self::from_document(project::blank_document())
    }

    // Existing integration tests exercise populated models explicitly.
    #[cfg(test)]
    fn initial() -> Self {
        Self::from_document(seed::build_seed_project())
    }

    fn from_document(doc:ProjectDocument) -> Self {
        let project_file=format!("{}.ecp",doc.project_code);
        let mut drawing=drawing::Drawing::default();drawing.restore(&doc);
        let entity_count = doc.entities.len();
        let baseline = eng_bundle::VoBaseline::capture(&doc);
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

        let mut export_dir = std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("exports");
        if export_dir==PathBuf::from("/exports"){
            if let Some(home)=std::env::var_os("HOME"){export_dir=PathBuf::from(home).join("Engos").join("exports");}
        }

        Self {
            geometry:workflow::geometry(&doc),
            doc,
            baseline,
            custom_rules,
            fx,
            qto,
            cost,
            constraints,
            earthworks_res,
            spatial_stats,
            industry_drafts: BTreeMap::new(),
            reset_ribbon: true,
            sync: sync::Sync::default(),
            cad: cad::Cad::default(),
            drawing,
            props_state: props::PropsState::default(),
            sim_state: sim::SimState::default(),
            assembly_state: assembly::AssemblyState::default(),
            motion4d_state: motion4d::Motion4DState::default(),
            qto_cost_state: qto_cost::QtoCostState::default(),
            active_industry: IndustrySector::Comprehensive,
            active_module: ModuleId::Features,
            active_command: ActiveCommand::None,
            left_pane_visible: true,
            left_tab: LeftTab::FeaturePbs,
            display_pane_open: true,
            snap_grid: true,
            ortho_mode: false,
            osnap_enabled: true,
            polar_tracking: false,
            hidden_ids: HashSet::new(),
            transparent_ids: HashSet::new(),
            rollback_limit: entity_count,
            unit_system: UnitSystem::Mmgs,
            ui_lang: UiLang::ZhCn,ui_lang_path:None,
            welcome_open: false,
            task_pinned: false,
            manager: Default::default(),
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
            selected_tpl_idx: Some(3),
            sim_result: None,
            proposals:Default::default(),
            catalog:Default::default(),
            recovery:Default::default(),
            cad_job:None,dxf_height:3000.,
            ai_prompt: String::new(),
            dxf_text: String::new(),
            vo_report: None,
            pareto_report: None,
            custom_fee_name: "BIM/Digital Twin Handover Fee".into(),
            custom_fee_pct: "1.5".into(),
            guide_open:false,sidebar:Default::default(), project_file,
            export_dir,
            status_toast: None,
            demo_flyout_id: None,
        }
    }

    fn notify(&mut self, msg: impl Into<String>, is_err: bool) {
        self.status_toast = Some((msg.into(), is_err));
    }

    fn switch_industry(&mut self, ind: IndustrySector) {
        if ind == self.active_industry || !self.can_leave_cad() {
            return;
        }
        self.industry_drafts.insert(self.active_industry, IndustryDraft {
            module: self.active_module,
            fields: [self.sketch_name.clone(), self.sketch_x.clone(), self.sketch_y.clone(),
                     self.sketch_w.clone(), self.sketch_d.clone(), self.sketch_h.clone()],
            template: self.selected_tpl_idx,
        });
        self.active_industry = ind;
        let draft = self.industry_drafts.remove(&ind).unwrap_or_else(|| {
            // Only preselect a template. Editing the project requires explicit confirmation.
            let (module, name, w, d, h, template_id) = match ind {
                IndustrySector::SitePlanning => (ModuleId::Sketch, "Site_Grading_Zone_02", "12000", "8000", "600", "tpl-site-earthworks"),
                IndustrySector::BuildingStructure => (ModuleId::Features, "RC_FloorSlab_L01", "6000", "4500", "300", "tpl-rc-slab"),
                IndustrySector::Roadway => (ModuleId::Sketch, "Road_Subgrade_Fill_01", "16000", "7500", "450", "tpl-site-earthworks"),
                IndustrySector::Bridge => (ModuleId::Features, "Bridge_BoxGirder_Span01", "14000", "3200", "1800", "tpl-bridge"),
                IndustrySector::Comprehensive => (ModuleId::Features, "EPC_Modular_Block_01", "4800", "2200", "2400", "tpl-steel-frame"),
                IndustrySector::Manufacturing => (ModuleId::Assembly, "MEP_Chiller_Skid_02", "3600", "1800", "2200", "tpl-steel-frame"),
            };
            let template = default_paired_templates().iter()
                .position(|t| t.id == template_id);
            IndustryDraft {
                module, template,
                fields: [name, "4200", "3200", w, d, h].map(String::from),
            }
        });
        [self.sketch_name, self.sketch_x, self.sketch_y, self.sketch_w, self.sketch_d, self.sketch_h] = draft.fields;
        self.selected_tpl_idx = draft.template;
        self.switch_module(draft.module);
        let (tool_lbl, _, desc) = ind.special_tool_label();
        self.notify(format!("已切换行业: {} — 专用工具 [{}] ({})", ind.label(), tool_lbl, desc), false);
    }

    fn switch_module(&mut self, m: ModuleId) {
        if !self.can_leave_cad() { return; }
        self.vp.end_rectangle();
        self.drawing.cancel_tool();
        self.cad_leave();
        if self.active_module == ModuleId::Drawing2D && m!=ModuleId::Drawing2D {
            self.left_pane_visible=true;
            self.task_tab=TaskTab::None;
        }
        self.active_module = m;
        self.doc.workflow.current = ModuleId::ALL.iter().position(|v|*v==m).unwrap();
        self.doc.workflow.industry = IndustrySector::ALL.iter().position(|v|*v==self.active_industry);
        self.reset_ribbon = true;
        self.active_command = ActiveCommand::None;
        self.drawer_open = false;
        self.left_tab = LeftTab::FeaturePbs;
        if !self.task_pinned {
            self.task_tab = TaskTab::None;
        }
        if m != ModuleId::Motion4D {
            self.playing_4d = false;
            self.active_day = None;
        }
        if m != ModuleId::Drawing2D && self.vp.mode == ViewportMode::Drawing2D {
            self.vp.mode = ViewportMode::Single3D;
        }
        match m {
            ModuleId::Sketch => {
                self.start_cad_sketch();
                self.left_pane_visible = true;
                self.left_tab = LeftTab::PropertyMgr;
            }
            ModuleId::Features => {
                self.left_pane_visible = true;
            }
            ModuleId::Drawing2D => {
                self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;
                self.vp.mode = ViewportMode::Drawing2D;
                self.task_tab=TaskTab::None;
            }
            ModuleId::Props => {
                self.active_command = ActiveCommand::EditDualTags;
                self.left_pane_visible = true;
                self.left_tab = LeftTab::PropertyMgr;
            }
            ModuleId::Simulation => {
                self.left_pane_visible = true;
                self.left_tab = LeftTab::PropertyMgr;
                self.drawer_open = true;
                self.drawer_mode = DrawerMode::Sim;
            }
            ModuleId::Assembly => {
                if self.assembly_state.instances.mode{self.selected_id=None;}
                self.left_pane_visible = true;
                self.left_tab = LeftTab::PropertyMgr;
                self.drawer_open = true;
                self.drawer_mode = DrawerMode::Assembly;
            }
            ModuleId::Motion4D => {
                self.left_pane_visible = true;
                self.left_tab = LeftTab::PropertyMgr;
                self.drawer_open = !self.external_mode();
                self.drawer_mode = DrawerMode::Motion4D;
            }
            ModuleId::Qto => {
                self.left_pane_visible = true;
                self.left_tab = LeftTab::PropertyMgr;
                self.drawer_open = true;
                self.drawer_mode = DrawerMode::Qto;
            }
            ModuleId::Costing => {
                self.left_pane_visible = true;
                self.left_tab = LeftTab::PropertyMgr;
                self.drawer_open = true;
                self.drawer_mode = DrawerMode::Costing;
            }
            ModuleId::Audit => {
                self.left_pane_visible = true;
                self.left_tab = LeftTab::PropertyMgr;
                self.refresh_document();
            }
            ModuleId::SyncOperation => { self.task_tab = TaskTab::None;self.left_pane_visible=false; }
            ModuleId::Phase4Vo => {
                self.left_pane_visible = true;
                self.left_tab = LeftTab::PropertyMgr;
                self.task_tab = TaskTab::Pareto;
                self.drawer_open = true;
                self.drawer_mode = DrawerMode::Vo;
            }
        }
    }

    fn recompute_all(&mut self) {
        self.sim_result=None;
        self.vo_report=None;
        self.pareto_report=None;
        self.doc.revision += 1;
        self.doc.updated_at = Utc::now();
        self.refresh_document();
    }

    fn refresh_document(&mut self) {
        self.refresh_model_feature_reviews();
        self.review_geometry_changes();
        if self.vp.changes.is_some(){self.vp.changes=Some(self.changed_ids());}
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

    #[cfg(test)]
    fn begin_line(&mut self, midpoint:bool) {
        self.begin_rectangle(midpoint);
        self.vp.line=true;
    }

    #[cfg(test)]
    fn begin_rectangle(&mut self, centered: bool) {
        self.switch_module(ModuleId::Sketch);
        self.cad_leave();
        self.active_command=ActiveCommand::ExtrudeBoss;
        self.vp.orient([0,0,1]);
        self.vp.rectangle_centered = Some(centered);
    }

    fn commit_extrude_command(&mut self) {
        if self.vp.rectangle_centered.is_some() {
            self.notify("请先在视口中选取两个点，或按 Esc 取消", true);
            return;
        }
        let [Some(x),Some(y),Some(w),Some(d),Some(h)] =
            [&self.sketch_x,&self.sketch_y,&self.sketch_w,&self.sketch_d,&self.sketch_h]
                .map(|s| s.trim().parse::<i64>().ok().map(i128::from)) else {
            self.notify("位置和尺寸必须是整数毫米", true);
            return;
        };
        if w < 100 || d < 100 || h < 100 {
            self.notify("长、宽、高均需至少 100 mm", true);
            return;
        }
        self.vp.end_rectangle();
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
        self.vp.end_rectangle();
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
        match recovery::write_complete(&path, bytes) {
            Ok(()) if filename.ends_with(".ecp") && self.sketch_has_draft() => self.notify(
                format!("已保存已提交工程（未提交草图未纳入；先应用草图再保存）：{}", path.display()), true),
            Ok(()) if filename.ends_with(".ecp") && self.qto_rule_pending() => self.notify(format!("已保存已确认工程（未确认计量规则预览未纳入）：{}",path.display()),true),
            Ok(()) if filename.ends_with(".ecp") && self.external_pending() => self.notify(format!("已保存已提交工程（未确认4D场景预览未纳入）：{}",path.display()),true),
            Ok(()) if filename.ends_with(".ecp") && self.activity_has_pending() => self.notify(format!("已保存已提交工程（未确认活动计划预览未纳入）：{}",path.display()),true),
            Ok(()) if filename.ends_with(".ecp") && self.instance_has_pending_preview() => self.notify(format!("已保存已提交工程（未确认的实例事务预览未纳入）：{}",path.display()),true),
            Ok(()) if filename.ends_with(".ecp") && self.unconfirmed_feature() => self.notify(format!("已保存已提交工程（未确认特征/重建预览未纳入）：{}",path.display()),true),
            Ok(()) => self.notify(format!("已成功导出至本地文件: {}", path.display()), false),
            Err(e) => self.notify(format!("写入文件失败: {e}"), true),
        }
    }

    fn export_format(&mut self, fmt: &str) {
        if self.external_mode()&&fmt=="4d-csv"{self.external_export_plan();return;}
        if self.external_mode()&&fmt=="mjcf"{self.notify("当前为施工位姿回放，未执行MuJoCo动力学",true);return;}
        if self.activity_mode()&&fmt=="4d-csv"{self.activity_export();return;}
        if self.instance_mode()&&fmt!="ecp"{self.notify("当前为独立实例空间；请导出实例装配JSON，或切回设计源空间显式导出源模型/清单",true);return;}
        if fmt=="dxf" && self.active_module==ModuleId::Drawing2D{self.export_sheet(false);return;}
        match fmt {
            "ecp" => match pack_ecp_bundle(&self.export_snapshot()) {
                Ok(b) => self.save_export_file(&self.project_file.clone(), &b),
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
                let s = export_dxf_plan(&self.doc.entities, &self.export_snapshot().sketches);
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
            "qto-csv" => self.save_export_file("qto_exact_report.csv",qto_cost::QtoCostState::export_qto_csv(&self.qto).as_bytes()),
            "4d-csv" => self.save_export_file("schedule_4d_gantt.csv",motion4d::Motion4DState::export_schedule_csv(&self.doc.entities).as_bytes()),
            "boq-csv" => {
                let s = self.project_csv();
                self.save_export_file("boq_costing.csv", s.as_bytes());
            }
            _ => self.notify(format!("不支持的格式 {fmt}"),true)
        }
    }

    fn replace_document(&mut self, doc: ProjectDocument) {
        self.vp.end_rectangle();
        self.vp.fit_next = true;
        self.manager.clear_project();
        self.sim_state=Default::default();
        self.sim_state.restore_cases(&doc);
        self.props_state=Default::default();
        self.qto_cost_state=Default::default();
        self.sidebar=Default::default();
        self.assembly_state=Default::default();
        self.assembly_state.instances.mode=!doc.assembly_instances.layout.is_empty();
        self.motion4d_state=Default::default();
        self.motion4d_state.activities.mode=!doc.activity_schedule.is_empty()&&doc.imported_motion.current.is_none();
        self.motion4d_state.external.restore(&doc);
        self.proposals=Default::default();
        self.cad.restore(&doc);
        self.drawing.restore(&doc);
        self.geometry=workflow::geometry(&doc);
        self.doc = doc;
        self.param_drafts = self.doc.params.defs.iter()
            .map(|(k, v)| (k.clone(), v.expression.clone())).collect();
        self.baseline = self.doc.vo_baseline.clone().unwrap_or_else(||eng_bundle::VoBaseline::capture(&self.doc));
        self.vp.changes=None;
        self.selected_id = self.doc.entities.first().map(|e| e.id);
        self.hidden_ids.clear();
        self.transparent_ids.clear();
        self.sim_result = None;
        self.vo_report = None;
        self.pareto_report = None;
        self.playing_4d = false;
        self.active_day = None;
        self.active_command = ActiveCommand::None;
        self.refresh_document();
        self.restore_step();
    }

    fn load_local_ecp(&mut self) {
        self.open_project(self.project_file.clone());
    }
    fn open_project(&mut self,file:String){
        if !self.can_leave_cad() { return; }
        let path = self.export_dir.join(&file);
        match std::fs::read(&path) {
            Ok(bytes) => match unpack_ecp_bundle(&bytes) {
                Ok((manifest, loaded_doc)) => {
                    if !loaded_doc.recovery_cad_draft.is_null() {
                        self.notify("该文件包含恢复草稿，请通过自动备份与恢复菜单打开为独立副本", true);
                        return;
                    }
                    self.sync.detach();
                    self.replace_document(loaded_doc);
                    self.project_file=file;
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
        if self.cad_active()||!self.doc.entities.iter().any(|e|e.id==sel_id){self.notify("请先确认草图/模型并选择有效目标构件",true);return;}
        self.navigate(ModuleId::Simulation);
        if self.active_module!=ModuleId::Simulation{return;}
        self.selected_id=Some(sel_id);
        self.new_sim_case(domain);
        self.notify("请配置当前构件的算例边界与依据，再明确运行；不会复用其他构件载荷",false);
    }

    fn run_sim_for_selected(&mut self, domain: SimulationDomain) {
        if let Some(id) = self.selected_id {
            self.run_sim_for_entity(id, domain);
        } else {
            self.notify("请先选中一个构件再运行仿真", true);
        }
    }

    fn changed_ids(&self) -> HashSet<Uuid> {
        let baseline:BTreeMap<_,_>=self.baseline.entities.iter().map(|e|(e.id,e)).collect();
        self.doc.entities.iter().filter(|e|baseline.get(&e.id).copied()!=Some(*e)).map(|e|e.id).collect()
    }

    fn rank_options(&mut self, carbon: Option<bool>) {
        let Some(id) = self.selected_id.filter(|id|self.doc.entities.iter().any(|e|e.id==*id)) else {
            self.notify("请先在构件树中选择构件",true);
            return;
        };
        self.run_pareto_for_entity(id);
        if let (Some(carbon),Some(report))=(carbon,self.pareto_report.as_mut()){
            report.candidates.sort_by_key(|c| (!c.feasible, if carbon {c.embodied_carbon_kgco2e} else {c.direct_cost}));
            self.notify(if carbon {"可行方案按碳排升序排列"} else {"可行方案按成本升序排列"},false);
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
            if self.pareto_report.as_ref().is_some_and(|r|r.candidates.is_empty()){self.notify("当前几何/材料不满足受支持的单跨矩形梁解析范围；无可用方案",true);}else{self.notify("示例载荷8 kN/m²、筛查系数1.5的候选比较完成；非设计认证",false);}
        }
    }

    fn assign_selected_template(&mut self) {self.preview_current_classification();}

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
        Self::mirror_profile(&mut copy);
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
        let Some(src)=self.doc.entities.iter().find(|e|e.id==sel_id).cloned()else{return};
        if src.category!=EntityCategory::BimWall||src.locked_by.is_some(){self.notify("旧原生洞口入口仅支持未锁定墙体；楼板/实体切除请使用明确CAD特征或计量复核方向",true);return;}
        let mut candidate=src.clone();let id=Uuid::new_v4().to_string();
        candidate.openings.push(eng_core::ExactOpening{orientation:Some(eng_core::OpeningOrientation::WallXzThroughY),id,label:"旧入口1200×1000矩形贯通洞口".into(),width:FixedLength::from_mm(1200),height:FixedLength::from_mm(1000),offset_x:FixedLength::from_mm(800),sill_height:FixedLength::from_mm(900)});
        if let Err(e)=eng_qto::opening::opening_measure(&candidate){self.notify(format!("洞口未提交：{e}"),true);return;}
        if let Some(ent)=self.doc.entities.iter_mut().find(|e|e.id==sel_id){*ent=candidate;}
        self.recompute_all();self.notify("已记录原生墙贯通洞口（商业计量按项目规则，待核）；非CAD布尔实体切除",false);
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

impl EngCraftDesktopApp {
    fn top_bar(&mut self, ctx: &egui::Context) {
        localize::set_context(ctx,self.ui_lang);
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
                            ui.label(RichText::new("Engos").strong().color(Color32::from_rgb(28, 34, 42)).size(12.0));

                            // Classic SOLIDWORKS Menu Bar (File / Edit / View / Insert / Tools / Window / Help)
                            self.menu_bar(ui);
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
                                self.refresh_document();
                                self.notify("Ctrl+Q: 已更新模型、经验证算量与已知造价", false);
                            }
                            if sw_icon_btn(ui, SwIcon::Print, 15.0, false, "导出 2D 工程图 DXF").clicked() {
                                self.export_sheet(false);
                            }

                            ui.separator();
                            if ui.available_width()>550. {ui.label(
                                RichText::new(format!("{} [Rev {}]", self.project_file, self.doc.revision))
                                    .color(SW_MUTED)
                                    .size(11.0),
                            );

                            }
                            // Top-Right: Authentic SOLIDWORKS Search Commands Box + Zero-Float Precision Indicator
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button(self.ui_lang.text("AI 助手","AI assistant")).clicked(){self.task_tab=TaskTab::Ai;}
                                ui.label(
                                    RichText::new("i128 nm")
                                        .strong()
                                        .size(10.0)
                                        .color(SW_OK),
                                )
                                .on_hover_text(crate::localize::tr(ui.ctx(),"固定纳米尺寸与十进制财务；轮廓布尔与数值几何另标精度"));
                                ui.separator();
                                let (sr, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                                paint_icon(ui.painter(), sr, SwIcon::SearchGlass);
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.cmd_search)
                                        .desired_width(175.0)
                                        .hint_text(self.ui_lang.text("搜索命令 (草图/工程图/仿真/BOQ)...","Search commands (sketch/drawing/QTO/BOQ)...")),
                                );
                                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    let q = self.cmd_search.to_lowercase();
                                    if q.contains("圆弧") || q=="arc"{self.cad_shortcut("A");}
                                    else if q=="圆" || q=="circle"{self.cad_shortcut("C");}
                                    else if q.contains("拉伸"){self.cad_shortcut("E");}
                                    else if q.contains("直线") || q=="line" {
                                        self.cad_shortcut("L");
                                    } else if q.contains("矩形") || q.contains("rect") {
                                        self.cad_shortcut(if q.contains("中心"){"center"}else{"R"});
                                    } else if q.contains("协同") || q.contains("sync") {
                                        self.switch_module(ModuleId::SyncOperation);
                                    } else if q.contains("草图") || q.contains("sketch") || q.contains("拉伸") {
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
                                        self.task_tab = TaskTab::Ai;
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

                self.module_tabs(ui);
                self.flow_bar(ui);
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
                                // Left Dual Dropdown Block: Row 1 = Industry Sector (6 Industries), Row 2 = Functional Module (12 Modules)
                                ui.allocate_ui_with_layout(egui::vec2(if self.ui_lang==UiLang::EnUs{230.}else{158.}, 60.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                                    ui.set_width(if self.ui_lang==UiLang::EnUs{230.}else{158.});
                                    ui.add_space(3.0);
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(self.ui_lang.text("行业","Industry")).strong().size(10.5).color(SW_BLUE));
                                        let mut chosen_ind = self.active_industry;
                                        egui::ComboBox::from_id_salt("industry_selector_top")
                                            .width(if self.ui_lang==UiLang::EnUs{174.}else{122.}).height(340.0)
                                            .selected_text(RichText::new(localize::industry_label(self.active_industry,self.ui_lang)).strong().size(10.5).color(SW_BLUE))
                                            .show_ui(ui, |ui| {
                                                for ind in IndustrySector::ALL {
                                                    ui.selectable_value(&mut chosen_ind, ind, localize::industry_label(ind,self.ui_lang));
                                                }
                                            });
                                        if chosen_ind != self.active_industry {
                                            self.switch_industry(chosen_ind);
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(self.ui_lang.text("模块","Module")).strong().size(10.5).color(SW_TEXT));
                                        let mut chosen_mod = self.active_module;
                                        egui::ComboBox::from_id_salt("module_selector")
                                            .width(if self.ui_lang==UiLang::EnUs{174.}else{122.}).height(340.0)
                                            .selected_text(RichText::new(localize::module_label(self.active_module,self.ui_lang)).strong().size(10.5).color(SW_TEXT))
                                            .show_ui(ui, |ui| {
                                                let workflow = self.active_industry.recommended_modules();
                                                for m in ModuleId::ALL {
                                                    let color = if workflow.contains(&m) { SW_BLUE } else { SW_TEXT };
                                                    ui.selectable_value(&mut chosen_mod, m, RichText::new(localize::module_label(m,self.ui_lang)).color(color));
                                                }
                                                ui.separator();
                                                ui.small(self.ui_lang.text("蓝色为当前行业常用模块","Blue: common industry modules"));

                                            });
                                        if chosen_mod != self.active_module {
                                            self.navigate(chosen_mod);
                                        }
                                    });
                                });

                                ui.separator();

                                // Right: Rich Context-Sensitive SOLIDWORKS CommandManager Toolbar (Auto-switches per Module & Industry)
                                let ribbon = ScrollArea::horizontal()
                                    .id_salt(("sw_cm_toolbar_scroll", self.active_industry as u8, self.active_module as u8));
                                let ribbon = if std::mem::take(&mut self.reset_ribbon) {
                                    ribbon.horizontal_scroll_offset(0.0)
                                } else {
                                    ribbon
                                };
                                ribbon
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
                                                let target = match self.active_industry {
                                                    IndustrySector::Manufacturing => ModuleId::Assembly,
                                                    IndustrySector::Comprehensive => ModuleId::Costing,
                                                    _ => ModuleId::Sketch,
                                                };
                                                self.switch_module(target);
                                                if self.active_industry == IndustrySector::SitePlanning {
                                                    self.notify(format!("地块规划土方: 挖方 {}m³ / 填方 {}m³", self.earthworks_res.cut_volume_m3, self.earthworks_res.fill_volume_m3), false);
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
                                                    ui.strong(crate::localize::tr(ui.ctx(),"行业常用模块"));
                                                    for m in self.active_industry.recommended_modules() {
                                                        if ui.selectable_label(self.active_module == m, m.label()).clicked() {
                                                            self.switch_module(m);
                                                            ui.close_menu();
                                                        }
                                                    }
                                                    ui.separator();
                                                    ui.label(RichText::new(crate::localize::tr_message(ui.ctx(),format!("{} — 快速参数构件", self.active_industry.label()))).strong().size(11.0).color(SW_BLUE));
                                                    ui.separator();
                                                    match self.active_industry {
                                                        IndustrySector::SitePlanning => {
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成 14m 悬臂式挡土墙 (Exact-nm)")).clicked() { self.spawn_industry_preset("site_retaining_wall"); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成 12m 综合管网土方沟槽")).clicked() { self.spawn_industry_preset("site_trench"); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"刷新竖向标高与挖填方平衡")).clicked() {
                                                                self.recompute_all();
                                                                self.notify(format!("土方平衡: 挖 {}m³ / 填 {}m³", self.earthworks_res.cut_volume_m3, self.earthworks_res.fill_volume_m3), false);
                                                            }
                                                        }
                                                        IndustrySector::BuildingStructure => {
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成 C40 核心剪力墙 (6000×300×4500)")).clicked() { self.spawn_industry_preset("bim_shear_wall"); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成 13.6m 跨框架主梁 (400×750)")).clicked() { self.spawn_industry_preset("bim_beam"); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成单元式玻璃幕墙立面")).clicked() { self.spawn_industry_preset("bim_curtain_wall"); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"当前墙体原生贯通洞口 1200×1000（待计量复核）")).clicked() { self.add_opening_cut_selected(); }
                                                        }
                                                        IndustrySector::Roadway => {
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成 7.5m 双向沥青路基结构层")).clicked() { self.spawn_industry_preset("road_subgrade"); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成 18m 混凝土防撞护栏 (Jersey)")).clicked() { self.spawn_industry_preset("road_barrier"); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成道路排水管沟 (Exact-nm)")).clicked() { self.spawn_industry_preset("site_trench"); }
                                                        }
                                                        IndustrySector::Bridge => {
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成 14m 跨预应力箱梁 (3200×1800)")).clicked() { self.spawn_industry_preset("bridge_box_girder"); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成桥墩与盖梁 (1800×2200×4800)")).clicked() { self.spawn_industry_preset("bridge_pier"); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"静力解析（仅实心矩形梁）")).clicked() { self.run_sim_for_selected(SimulationDomain::PhysicalStructural); }
                                                        }
                                                        IndustrySector::Manufacturing => {
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成模块化水泵钢撬块 (40ft DfMA)")).clicked() { self.spawn_industry_preset("mfg_pump_skid"); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成 DN200 SS316L 扫描管线")).clicked() { self.create_swept_pipe_feature(); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成 Ø1400 旋转压力缓冲罐")).clicked() { self.create_revolved_tank_feature(); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成 3200A 屏蔽铜母线槽 (EMC)")).clicked() { self.spawn_industry_preset("mfg_busway"); }
                                                        }
                                                        IndustrySector::Comprehensive => {
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成全专业综合管廊模块")).clicked() { self.spawn_industry_preset("integrated_corridor"); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成 C40 核心剪力墙 (BIM)")).clicked() { self.spawn_industry_preset("bim_shear_wall"); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成模块化水泵撬块 (MEP)")).clicked() { self.spawn_industry_preset("mfg_pump_skid"); }
                                                            if ui.button(crate::localize::tr(ui.ctx(),"生成 14m 预应力箱梁 (Bridge)")).clicked() { self.spawn_industry_preset("bridge_box_girder"); }
                                                        }
                                                    }
                                                },
                                            );
                                            ui.separator();

                                            match self.active_module {
                                                ModuleId::Sketch => self.sketch_ribbon(ui),
                                                ModuleId::Features => self.feature_ribbon(ui),
                                                ModuleId::Drawing2D => self.drawing_ribbon(ui),
                                                ModuleId::Props => self.props_ribbon(ui),
                                                ModuleId::Simulation => self.sim_ribbon(ui),
                                                ModuleId::Assembly => self.assembly_ribbon(ui),
                                                ModuleId::Motion4D => self.motion4d_ribbon(ui),
                                                ModuleId::Qto => {
                                                    // Authentic SOLIDWORKS Evaluate + Zero-Float NRM2 QTO Toolbar (13 Tools)
                                                    sw_ribbon_flyout_btn(ui, "fly_qto_meas", SwIcon::QtoMeasure, "测量", false, is_demo("qto_meas"), |ui| {
                                                        if ui.button(crate::localize::tr(ui.ctx(),"精确三维尺寸测量 (Exact-nm)")).clicked() {
                                                            if let Some(sel) = self.selected_id.and_then(|id| self.doc.entities.iter().find(|e| e.id == id)) {
                                                                self.notify(format!("精确测量 ({}): L={}mm × W={}mm × H={}mm", sel.name, sel.dims.length.to_decimal_mm(), sel.dims.width.to_decimal_mm(), sel.dims.height.to_decimal_mm()), false);
                                                            } else {self.notify("请先选择待测构件",true);}
                                                        }
                                                        if ui.button(crate::localize::tr(ui.ctx(),"空间最小净距 / 干涉检测")).clicked() { self.measure_clearance(); }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::MassScale, "质量属性", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Qto;
                                                        self.notify(format!("已知质量与计量: 共 {} 条子目，已知物理质量 {} kg", self.qto.lines.len(),self.qto.total_mass_kg), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::SectionCut, "截面属性", self.vp.section_view_enabled).clicked() {
                                                        self.vp.section_view_enabled = !self.vp.section_view_enabled;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ProbeSensor, "几何分析", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Qto;
                                                        self.geometry_check();
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::CostingBoq, "算量明细", self.drawer_open && self.drawer_mode == DrawerMode::Qto).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Qto;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ExtrudeCut, "洞口计量", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Qto;
                                                        self.opening_check();
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::RefPlane, "土方挖填", false).clicked() {
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::PropertyMgr;
                                                        self.notify(format!("地块土方: 挖方 {} m³ / 填方 {} m³ / 净平衡 {} m³", self.earthworks_res.cut_volume_m3, self.earthworks_res.fill_volume_m3, self.earthworks_res.net_balance_m3), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::CarbonLeaf, "6D碳排", false).clicked() {
                                                        self.notify(format!("6D 隐含碳总计: {} tCO2e", self.cost.total_embodied_carbon_tco2e), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::FeaStress, "模板钢筋", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Qto;
                                                        self.quantity_breakdown();
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::EyeVisible, "草稿核查", self.vp.highlight_drafts).clicked() {
                                                        self.vp.highlight_drafts = !self.vp.highlight_drafts;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ClearanceCheck, "干涉排查", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Assembly;
                                                        self.clash_report();
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::ExportArrow, "导出QTO", false).clicked() {
                                                        self.export_format("qto-csv");
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::RebuildTrafficLight, "重算量", false).clicked() {
                                                        self.refresh_document();
                                                        self.notify("已刷新工程量、来源校验与项目计量规则", false);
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
                                                            self.doc.costing_config.switch_standard(&pack.id);
                                                            self.recompute_all();
                                                            self.notify(format!("已热切换造价体系: {}", pack.name), false);
                                                        }
                                                    }
                                                    ui.separator();
                                                    sw_ribbon_flyout_btn(ui, "fly_cost_fx", SwIcon::CurrencyFx, "多币种", false, is_demo("cost_fx"), |ui| {
                                                        ui.label(RichText::new(crate::localize::tr(ui.ctx(),"零浮点汇兑切换 (Decimal FX)")).strong().size(11.0).color(SW_BLUE));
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
                                                        ui.label(RichText::new(crate::localize::tr(ui.ctx(),"快捷追加工程费用子目")).strong().size(11.0).color(SW_BLUE));
                                                        ui.separator();
                                                        if ui.button(crate::localize::tr(ui.ctx(),"+ 间接与措施费 (Indirects 3.5%)")).clicked() { self.add_quick_custom_fee("CUST-IND", "Site Indirects & Preliminaries", "Indirects", dec!(3.5)); }
                                                        if ui.button(crate::localize::tr(ui.ctx(),"+ 企业管理费 (Management 4.0%)")).clicked() { self.add_quick_custom_fee("CUST-MGT", "HQ Management Overhead", "Overheads", dec!(4.0)); }
                                                        if ui.button(crate::localize::tr(ui.ctx(),"+ 风险包干费 (Risk 5.0%)")).clicked() { self.add_quick_custom_fee("CUST-RSK", "EPC Risk & Escalation", "Risk", dec!(5.0)); }
                                                        if ui.button(crate::localize::tr(ui.ctx(),"+ 试验检测费 (Testing 1.2%)")).clicked() { self.add_quick_custom_fee("CUST-TST", "Third-Party NDT & Commissioning", "Testing", dec!(1.2)); }
                                                        if ui.button(crate::localize::tr(ui.ctx(),"+ 暂列金 / 利润 (Provisional 2.0%)")).clicked() { self.add_quick_custom_fee("CUST-PRV", "Employer Provisional Sum", "Provisional", dec!(2.0)); }
                                                    });
                                                    if sw_ribbon_btn(ui, SwIcon::DualTags, "CBS汇总", self.left_tab == LeftTab::CbsCost).clicked() {
                                                        self.left_pane_visible = true;
                                                        self.left_tab = LeftTab::CbsCost;
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::ParetoChart, "风险P80/90", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Costing;
                                                        self.notify(format!("固定系数风险估算: P50={} | P80={} | P90={}", self.cost.risk_band.p50_estimate, self.cost.risk_band.p80_estimate, self.cost.risk_band.p90_estimate), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::CarbonLeaf, "NRM3 LCC", false).clicked() {
                                                        self.notify(format!("{}: {}{} ({}: {}{})",crate::localize::tr(ui.ctx(),"30年全寿命 LCC"),self.cost.currency_symbol,self.cost.whole_life_cost_30yr,crate::localize::tr(ui.ctx(),"30年运维 OPEX"),self.cost.currency_symbol,self.cost.total_nrm3_30yr_opex), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::BenchmarkGauge, "预算红线", false).clicked() {
                                                        self.drawer_open = true;
                                                        self.drawer_mode = DrawerMode::Costing;
                                                        if let Some(rule)=self.custom_rules.iter().find(|r|r.metric=="grand_total_incl_tax"){
                                                            let total=self.cost.grand_total_incl_tax;
                                                            self.notify(format!("含税造价 {} {} / 预算上限 {} · 余额 {}",self.cost.currency.code(),total,rule.max_limit,rule.max_limit-total),total>rule.max_limit);
                                                        }else{self.notify("未设置含税预算规则",true);}
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::ExportArrow, "导出BOQ", false).clicked() {
                                                        self.export_format("boq-csv");
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::RebuildTrafficLight, "刷新算价", false).clicked() {
                                                        self.refresh_document();
                                                        self.notify("已完成零浮点 Decimal BOQ 全费用重算", false);
                                                    }
                                                }
                                                ModuleId::Audit => {
                                                    if sw_ribbon_btn(ui, SwIcon::RebuildTrafficLight,"重新审计",false).clicked(){self.refresh_document();self.run_review();}
                                                    if sw_ribbon_btn(ui,SwIcon::Print,"审计报告",false).clicked(){self.export_audit();}
                                                    for (icon,label,m) in [(SwIcon::DualTags,"赋码核查",ModuleId::Props),(SwIcon::Motion4D,"碰撞复核",ModuleId::Motion4D),(SwIcon::RuleBolt,"费用核对",ModuleId::Costing)]{
                                                        if sw_ribbon_btn(ui,icon,label,false).clicked(){self.switch_module(m);}
                                                    }
                                                    if sw_ribbon_btn(ui,SwIcon::ExportArrow,"导出BOQ",false).clicked(){self.export_format("boq-csv");}
                                                }
                                                ModuleId::SyncOperation => self.sync_ribbon(ui),
                                                ModuleId::Phase4Vo => {
                                                    // Phase 4: Variation Order, Pareto VE & Spatial Index Toolbar (12 Tools)
                                                    if sw_ribbon_btn(ui, SwIcon::SaveDisk, "锁定基准", false).clicked() {
                                                        self.lock_vo_baseline();
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::VoDiff, "变更核算", self.drawer_open && self.drawer_mode == DrawerMode::Vo).clicked() {
                                                        self.vo_compute_now();
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::EyeVisible, "差异高亮", self.vp.changes.is_some()).clicked() {
                                                        if self.vp.changes.take().is_none(){
                                                            let ids=self.changed_ids();
                                                            self.notify(format!("橙色标记相对基准新增或修改的 {} 个构件，删除项请查看变更核算",ids.len()),false);
                                                            self.vp.changes=Some(ids);
                                                        }
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::ParetoChart, "帕累托寻优", self.task_tab == TaskTab::Pareto).clicked() {
                                                        self.rank_options(None);
                                                    }
                                                    for (carbon,icon,label) in [(true,SwIcon::CarbonLeaf,"低碳优先"),(false,SwIcon::CurrencyFx,"成本优先")] {
                                                        if sw_ribbon_btn(ui,icon,label,false).clicked(){self.rank_options(Some(carbon));}
                                                    }
                                                    ui.separator();
                                                    if sw_ribbon_btn(ui, SwIcon::QuadViews, "空间索引", self.task_tab == TaskTab::Pareto).clicked() {
                                                        self.task_tab = TaskTab::Pareto;
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::BenchmarkGauge, "索引统计", false).clicked() {
                                                        self.task_tab = TaskTab::Pareto;
                                                        self.notify(format!("i128 空间网格索引: 当前 {} 构件 / {} 网格桶", self.spatial_stats.total_entities, self.spatial_stats.occupied_cells), false);
                                                    }
                                                    if sw_ribbon_btn(ui, SwIcon::RebuildTrafficLight, "升级Rev", false).clicked() {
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
    }
}

impl eframe::App for EngCraftDesktopApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        localize::set_context(ctx,self.ui_lang);
        self.invalidate_case();
        self.recovery_tick(ctx);
        if ctx.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND,egui::Key::S)){self.export_format("ecp");}
        if !ctx.wants_keyboard_input() && !cad::sketch_editing(self) && self.active_module!=ModuleId::Drawing2D {
            if ctx.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,egui::Key::Z) || i.consume_key(egui::Modifiers::COMMAND,egui::Key::Y)){self.context_history(true);}
            else if ctx.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND,egui::Key::Z)){self.context_history(false);}
        }
        if !ctx.wants_keyboard_input() {
            if ctx.input(|i| i.modifiers.shift && i.key_pressed(egui::Key::F9)) {
                self.snap_grid = !self.snap_grid;
                self.notify(format!("Shift+F9 栅格捕捉 (SNAP): {}", if self.snap_grid { "开" } else { "关" }), false);
            } else if ctx.input(|i| i.key_pressed(egui::Key::F9)) {
                self.left_pane_visible = !self.left_pane_visible;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::F3)) {
                self.osnap_enabled = !self.osnap_enabled;
                self.notify(format!("F3 对象捕捉 (OSNAP): {}", if self.osnap_enabled { "开" } else { "关" }), false);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::F7)) {
                self.vp.show_grid = !self.vp.show_grid;
                self.notify(format!("F7 绘图网格 (GRID): {}", if self.vp.show_grid { "显示" } else { "隐藏" }), false);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::F8)) {
                self.ortho_mode = !self.ortho_mode;
                self.notify(format!("F8 正交模式 (ORTHO): {}", if self.ortho_mode { "开" } else { "关" }), false);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::F10)) {
                self.polar_tracking = !self.polar_tracking;
                self.notify(format!("F10 极轴追踪 (POLAR): {}", if self.polar_tracking { "开" } else { "关" }), false);
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Q)) {
                self.refresh_document();
                self.notify("已重算工程量、造价和约束",false);
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::PageDown)) {
                if self.active_module!=ModuleId::SyncOperation { self.switch_module(self.active_module.cycle(1)); }
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::PageUp)) {
                if self.active_module!=ModuleId::Sketch { self.switch_module(self.active_module.cycle(-1)); }
            }
        }

        // 4D Timeline playback ticker
        if self.playing_4d {
            let now = ctx.input(|i| i.time);
            if now - self.last_tick >= 0.25 {
                self.last_tick = now;
                if self.external_mode(){self.imported_tick();}else{
                let max_d = self.activity_horizon();
                let next = self.active_day.unwrap_or(0) + if self.activity_mode(){1}else{5};
                if next > max_d {
                    self.playing_4d = false;
                    self.active_day = Some(max_d);
                } else {
                    self.active_day = Some(next);
                }
                }
            }
            ctx.request_repaint();
        }

        self.user_guide_window(ctx);
        self.invalidate_case();
        self.top_bar(ctx);
        self.invalidate_case();
        self.manager_windows(ctx);
        self.review_window(ctx);
        self.proposal_window(ctx);
        self.poll_exchange(ctx);
        if self.active_module == ModuleId::SyncOperation {
            self.sync_panel(ctx);
        }

        // ==================== 2. AUTHENTIC SOLIDWORKS BOTTOM STATUS BAR (#ECEEEF) ====================
        if !self.manager.hide_status {egui::TopBottomPanel::bottom("sw_statusbar")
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
                            RichText::new(crate::localize::tr_message(ui.ctx(),msg))
                                .strong()
                                .color(if is_err { SW_ERR } else { SW_BLUE })
                                .size(10.5),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        // Language Switcher (Simplified Chinese / English)
                        if ui
                            .small_button(RichText::new(self.ui_lang.badge()).strong().color(SW_BLUE).size(10.0))
                            .on_hover_text(self.ui_lang.text("切换界面语言：简体中文 / English","Switch UI language: English / Chinese"))
                            .clicked()
                        {
                            self.toggle_ui_language(ctx);
                        }
                        ui.separator();
                        // Official SOLIDWORKS Clickable Status Bar Unit System Selector
                        if ui
                            .small_button(RichText::new(self.unit_system.label()).strong().color(SW_BLUE).size(10.0))
                            .on_hover_text(crate::localize::tr(ui.ctx(),"点击切换单位制 (MMGS / MKS / IPS，底层恒定 Exact i128 nm)"))
                            .clicked()
                        {
                            self.unit_system = self.unit_system.next();
                            self.notify(format!("单位制已切换为 {}", self.unit_system.label()), false);
                        }
                        ui.separator();

                        // Autodesk-style Display Settings & Snap Toggles (GRID / SNAP / ORTHO / OSNAP / POLAR / DISPLAY)
                        let adsk_toggle = |ui: &mut Ui, label: &str, active: bool, tip: &str| -> bool {
                            let btn = egui::Button::new(
                                RichText::new(label)
                                    .size(10.0)
                                    .strong()
                                    .color(if active { Color32::WHITE } else { SW_MUTED }),
                            )
                            .fill(if active {
                                SW_BLUE
                            } else {
                                Color32::from_rgb(225, 229, 235)
                            })
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(2.0))
                            .min_size(Vec2::new(28.0, 16.0));
                            ui.add(btn).on_hover_text(tip).clicked()
                        };

                        ui.menu_button(
                            RichText::new(crate::localize::tr(ui.ctx(),"显示设置▼")).size(10.0).strong().color(SW_TEXT),
                            |ui| {
                                ui.label(RichText::new(crate::localize::tr(ui.ctx(),"Autodesk / 视口显示设置")).strong().size(10.5).color(SW_BLUE));
                                ui.separator();
                                ui.checkbox(&mut self.vp.show_grid, crate::localize::tr(ui.ctx(),"显示绘图网格 (GRID / F7)"));
                                ui.checkbox(&mut self.vp.show_ref_planes, crate::localize::tr(ui.ctx(),"显示基准面 (前/上/右)"));
                                ui.checkbox(&mut self.vp.section_view_enabled, crate::localize::tr(ui.ctx(),"剖面视图 (Section Cut)"));
                                ui.checkbox(&mut self.vp.show_fea_mesh, crate::localize::tr(ui.ctx(),"叠加示意网格（非求解网格）"));
                                ui.checkbox(&mut self.vp.exploded_view, crate::localize::tr(ui.ctx(),"爆炸视图 (Exploded)"));
                                ui.separator();
                                if ui.button(crate::localize::tr(ui.ctx(),"四视图 / 单视图切换")).clicked() {
                                    self.vp.mode = if self.vp.mode == ViewportMode::QuadView3D {
                                        ViewportMode::Single3D
                                    } else {
                                        ViewportMode::QuadView3D
                                    };
                                    ui.close_menu();
                                }
                            },
                        );
                        if adsk_toggle(ui, "极轴", self.polar_tracking, "草图直线每 15° 追踪，正交优先 (POLAR / F10)") {
                            self.polar_tracking = !self.polar_tracking;
                            self.notify(format!("极轴追踪: {}", if self.polar_tracking { "开" } else { "关" }), false);
                        }
                        if adsk_toggle(ui, "对象捕捉", self.osnap_enabled, "对象捕捉 OSNAP: 草图控制点 (F3)") {
                            self.osnap_enabled = !self.osnap_enabled;
                            self.notify(format!("对象捕捉 (OSNAP): {}", if self.osnap_enabled { "开" } else { "关" }), false);
                        }
                        if adsk_toggle(ui, "正交", self.ortho_mode, "草图直线正交限制 (ORTHO / F8)") {
                            self.ortho_mode = !self.ortho_mode;
                            self.notify(format!("正交模式 (ORTHO): {}", if self.ortho_mode { "开" } else { "关" }), false);
                        }
                        if adsk_toggle(ui, "捕捉", self.snap_grid, "栅格捕捉模式 (Shift+F9)") {
                            self.snap_grid = !self.snap_grid;
                            self.notify(format!("栅格捕捉 (SNAP): {}", if self.snap_grid { "开" } else { "关" }), false);
                        }
                        if adsk_toggle(ui, "网格", self.vp.show_grid, "显示/隐藏绘图网格 (GRID / F7)") {
                            self.vp.show_grid = !self.vp.show_grid;
                        }
                        ui.separator();

                        ui.label(
                            RichText::new(crate::localize::tr_message(ui.ctx(),format!("6D碳排: {} tCO2e", self.cost.total_embodied_carbon_tco2e)))
                                .monospace()
                                .size(10.0)
                                .color(SW_MUTED),
                        );
                        ui.separator();
                        ui.label(
                            RichText::new(format!("{}: {}{}",crate::localize::tr(ui.ctx(),"总造价"),self.cost.currency_symbol,self.cost.grand_total_incl_tax))
                                .strong()
                                .color(SW_OK)
                                .monospace()
                                .size(10.0),
                        );
                        ui.separator();
                        ui.label(
                            RichText::new(format!("{}: {}{}",crate::localize::tr(ui.ctx(),"直接BOQ"),self.cost.currency_symbol,self.cost.direct_cost_total))
                                .monospace()
                                .size(10.5)
                                .color(SW_TEXT),
                        );
                    });
                });
            });

        }
        // ==================== 3. AUTHENTIC SOLIDWORKS LEFT MANAGER PANE (ICON-ONLY TABS + COMPACT FEATURE TREE) ====================
        if self.left_pane_visible && self.active_module!=ModuleId::SyncOperation {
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
                                        .on_hover_text(crate::localize::tr(ui.ctx(),"展开 / 折叠 Display Pane 显示窗格"))
                                        .clicked()
                                    {
                                        self.display_pane_open = !self.display_pane_open;
                                    }
                                });
                            });
                        });

                    ScrollArea::vertical().show(ui, |ui| {
                        Frame::none().inner_margin(Margin::symmetric(5.0, 4.0)).show(ui, |ui| match self.left_tab {
                            LeftTab::FeaturePbs => self.manager_tree(ui),
                            LeftTab::PropertyMgr if self.cad_active() => self.cad_panel(ui),
                            LeftTab::PropertyMgr if self.active_module == ModuleId::Drawing2D => self.drawing_palette(ui),
                            LeftTab::PropertyMgr if self.active_module == ModuleId::Simulation => self.sim_panel(ui),
                            LeftTab::PropertyMgr if self.active_module == ModuleId::Assembly => self.assembly_panel(ui),
                            LeftTab::PropertyMgr if self.active_module == ModuleId::Motion4D => self.motion4d_panel(ui),
                            LeftTab::PropertyMgr if self.active_module == ModuleId::Qto => self.qto_panel(ui),
                            LeftTab::PropertyMgr if self.active_module == ModuleId::Costing => self.cost_panel(ui),
                            LeftTab::PropertyMgr if self.active_module == ModuleId::Audit => self.audit_panel(ui),
                            LeftTab::PropertyMgr if self.active_module == ModuleId::Phase4Vo => self.vo_panel(ui),
                            LeftTab::PropertyMgr => {
                                // SolidWorks Green ✓ / Red × Header + Blue Message Guidance Banner
                                Frame::none()
                                    .fill(Color32::from_rgb(233, 240, 250))
                                    .inner_margin(Margin::symmetric(6.0, 4.0))
                                    .rounding(Rounding::same(3.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            if ui.button(RichText::new(crate::localize::tr(ui.ctx(),"✓ 确定")).strong().color(SW_OK)).clicked() {
                                                if self.active_command != ActiveCommand::None {
                                                    self.confirm_active_command();
                                                } else if self.active_module==ModuleId::Props {
                                                    match self.props_apply_material_edits(){Ok(msg)=>self.notify(msg,false),Err(err)=>self.notify(err,true)}
                                                } else {
                                                    self.notify("当前无待确认命令", false);
                                                }
                                            }
                                            if ui.button(RichText::new(crate::localize::tr(ui.ctx(),"× 取消")).color(SW_ERR)).clicked() {
                                                if self.active_module==ModuleId::Props&&self.active_command==ActiveCommand::None{self.props_cancel_material_edits();}else{self.cancel_active_command();}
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
                                                RichText::new(if self.vp.line {"在视口中选择两点完成直线。Esc 取消。"} else if self.vp.rectangle_centered.is_some() {"在视口中选择两点定义矩形，再调整拉伸高度。"} else {"输入毫米尺寸，查看黄色预览后点击 ✓ 确认拉伸。" })
                                                    .size(10.5)
                                                    .color(Color32::from_rgb(113, 63, 18)),
                                            );
                                        });
                                }
                                ui.add_space(4.0);

                                if self.active_command == ActiveCommand::ExtrudeBoss && self.vp.rectangle_centered.is_none() {
                                    Self::group_box(ui, crate::localize::tr(ui.ctx(),"拉伸凸台 / 零浮点草图 (Exact mm)"), |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(crate::localize::tr(ui.ctx(),"名称:"));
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

                                self.props_dimension_editor(ui);

                                let sel_ent = self
                                    .selected_id
                                    .and_then(|id| self.doc.entities.iter().find(|e| e.id == id).cloned());
                                let tpls = default_paired_templates();
                                if self.active_module!=ModuleId::Props||self.sidebar.pages[3]==8{Self::group_box(ui, crate::localize::tr(ui.ctx(),"成对赋码"), |ui| {
                                    if let Some(ref e) = sel_ent {
                                        ui.label(RichText::new(crate::localize::tr_message(ui.ctx(),format!("构件: {}", e.name))).strong());
                                        match &e.classification {
                                            TagClassification::Classified { pbs, cbs } => {
                                                ui.label(RichText::new(format!("PBS: {}", pbs.full_code())).monospace().size(10.5).color(SW_BLUE));
                                                ui.label(RichText::new(format!("CBS: {} ({})", cbs.cbs_code, cbs.nrm_work_section)).monospace().size(10.5).color(SW_OK));
                                            }
                                            TagClassification::Draft => {
                                                ui.label(RichText::new(crate::localize::tr(ui.ctx(),"状态: DRAFT (PBS=∅, CBS=∅)")).color(SW_ERR).strong());
                                            }
                                        }
                                    }
                                    egui::ComboBox::from_id_salt("tpl_combo")
                                        .width(245.0)
                                        .selected_text(self.selected_tpl_idx.and_then(|i| tpls.get(i)).map_or(crate::localize::tr(ui.ctx(),"请选择适用模板"), |t| t.label.as_str()))
                                        .show_ui(ui, |ui| {
                                            for (i, t) in tpls.iter().enumerate() {
                                                ui.selectable_value(&mut self.selected_tpl_idx, Some(i), format!("{} [{}]", t.label, t.cbs_code));
                                            }
                                        });
                                    ui.horizontal(|ui| {
                                        if ui.button(crate::localize::tr(ui.ctx(),"◆ 成对赋码")).clicked() {
                                            self.assign_selected_template();
                                        }
                                        if ui.button(crate::localize::tr(ui.ctx(),"× 清空为草稿")).clicked() {
                                            if let Some(id) = self.selected_id {
                                                if let Some(e) = self.doc.entities.iter_mut().find(|e| e.id == id) {
                                                    e.classification = TagClassification::Draft;
                                                    self.recompute_all();
                                                    self.notify("已清空双标签降级为 Draft", false);
                                                }
                                            }
                                        }
                                    });
                                    if ui.small_button(crate::localize::tr(ui.ctx(),"▲ 测试仅填 PBS（验证拦截半标注）")).clicked() {
                                        self.test_half_tag_violation();
                                    }
                                });

                                }
                                if self.active_module!=ModuleId::Props||self.sidebar.pages[3]==9{Self::group_box(ui, crate::localize::tr(ui.ctx(),"材料绑定"), |ui| {
                                    if let Some(ref e) = sel_ent {
                                        let current_pid = e.property_id.clone().unwrap_or_default();
                                        let current_name = self
                                            .doc
                                            .property_library
                                            .get(&current_pid)
                                            .map(|p| p.name.clone())
                                            .unwrap_or_else(|| crate::localize::tr(ui.ctx(),"-- 未分配材料 --").into());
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
                                            self.assign_material(e.id,pid);
                                        }
                                        if let Some(prof) = self.doc.property_library.get(&current_pid) {
                                            ui.label(RichText::new(crate::localize::tr_message(ui.ctx(),format!("物理: ρ={} · E={}MPa · fy={}MPa", prof.physical.density_kg_m3, prof.physical.youngs_modulus_mpa, prof.physical.yield_strength_mpa))).monospace().size(10.0).color(SW_MUTED));
                                            ui.label(RichText::new(crate::localize::tr_message(ui.ctx(),format!("化学: {} · pH {}-{} · {}", prof.chemical.iso12944_corrosion_class, prof.chemical.ph_min, prof.chemical.ph_max, prof.chemical.fire_rating))).monospace().size(10.0).color(SW_MUTED));
                                            ui.label(RichText::new(crate::localize::tr_message(ui.ctx(),format!("电磁: σ={} · SE={}dB", prof.electromagnetic.electrical_conductivity_s_m, prof.electromagnetic.shielding_effectiveness_db))).monospace().size(10.0).color(SW_MUTED));
                                        }
                                    }
                                });

                                }
                                if self.active_module!=ModuleId::Props||self.sidebar.pages[3]==10{Self::group_box(ui, crate::localize::tr(ui.ctx(),"方程式 (mm)"), |ui| {
                                    let keys: Vec<String> = self.doc.params.defs.keys().cloned().collect();
                                    let mut apply_req: Option<(String, String)> = None;
                                    for k in keys {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(&k).monospace().size(10.5));
                                            let buf = self.param_drafts.entry(k.clone()).or_default();
                                            ui.add(egui::TextEdit::singleline(buf).desired_width(82.0));
                                            if ui.small_button(crate::localize::tr(ui.ctx(),"应用")).clicked() {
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

                                }
                                if self.active_module!=ModuleId::Props||self.sidebar.pages[3]==11{Self::group_box(ui, crate::localize::tr(ui.ctx(),"土方汇总"), |ui| {
                                    ui.label(
                                        RichText::new(crate::localize::tr_message(ui.ctx(),format!(
                                            "挖方 Cut: {} m³   填方 Fill: {} m³\n净平衡 Net: {} m³ · 面积 {} m²",
                                            self.earthworks_res.cut_volume_m3,
                                            self.earthworks_res.fill_volume_m3,
                                            self.earthworks_res.net_balance_m3,
                                            self.earthworks_res.footprint_area_m2
                                        )))
                                        .monospace()
                                        .size(10.5),
                                    );
                                });
                                }
                            }

                            LeftTab::CbsCost => {
                                Self::group_box(ui, crate::localize::tr(ui.ctx(),"造价体系与币种 (热插拔)"), |ui| {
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
                                        self.doc.costing_config.switch_standard(&pid);
                                        self.recompute_all();
                                        self.notify(format!("已切换造价体系包: {pid}"), false);
                                    }

                                    let cur = self.doc.costing_config.display_currency;
                                    let mut next_cur = None;
                                    egui::ComboBox::from_id_salt("currency_cb")
                                        .width(245.0)
                                        .selected_text(crate::localize::tr_message(ui.ctx(),format!("显示币种: {}", cur.code())))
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

                                Self::group_box(ui, crate::localize::tr(ui.ctx(),"CBS 科目汇总"), |ui| {
                                    for (k, v) in &self.cost.cbs_rollup {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(k).strong().monospace().color(SW_BLUE));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, v)).monospace().strong());
                                            });
                                        });
                                    }
                                });

                                Self::group_box(ui, crate::localize::tr(ui.ctx(),"添加自定义费用子目"), |ui| {
                                    ui.text_edit_singleline(&mut self.custom_fee_name);
                                    ui.horizontal(|ui| {
                                        ui.add(egui::TextEdit::singleline(&mut self.custom_fee_pct).desired_width(60.0));
                                        ui.label(crate::localize::tr(ui.ctx(),"% Direct"));
                                        if ui.button(crate::localize::tr(ui.ctx(),"添加")).clicked() {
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
                                Self::group_box(ui, crate::localize::tr(ui.ctx(),"显示管理器 (DisplayManager)"), |ui| {
                                    ui.label(RichText::new(crate::localize::tr(ui.ctx(),"场景背景亮度 (SolidWorks Scene)")).strong().size(11.0));
                                    ui.horizontal(|ui| {
                                        if ui.selectable_label(self.vp.scene_bg == SceneBackground::ClassicBlue, crate::localize::tr(ui.ctx(),"经典蓝白")).clicked() {
                                            self.vp.scene_bg = SceneBackground::ClassicBlue;
                                        }
                                        if ui.selectable_label(self.vp.scene_bg == SceneBackground::PlainWhite, crate::localize::tr(ui.ctx(),"纯白")).clicked() {
                                            self.vp.scene_bg = SceneBackground::PlainWhite;
                                        }
                                        if ui.selectable_label(self.vp.scene_bg == SceneBackground::StudioDark, crate::localize::tr(ui.ctx(),"深灰")).clicked() {
                                            self.vp.scene_bg = SceneBackground::StudioDark;
                                        }
                                    });
                                    ui.separator();
                                    ui.checkbox(&mut self.vp.show_origin, crate::localize::tr(ui.ctx(),"显示模型原点 (0,0,0)"));
                                    ui.checkbox(&mut self.vp.show_grid, crate::localize::tr(ui.ctx(),"显示工程网格"));
                                    ui.checkbox(&mut self.vp.section_view_enabled, crate::localize::tr(ui.ctx(),"启用 Z 向剖面视图 (Section View)"));
                                    if self.vp.section_view_enabled {
                                        self.vp.section_settings(ui);
                                    }
                                    ui.separator();
                                    ui.label(
                                        RichText::new(crate::localize::tr_message(ui.ctx(),format!(
                                            "隐藏构件: {} | 半透明构件: {}",
                                            self.hidden_ids.len(),
                                            self.transparent_ids.len()
                                        )))
                                        .monospace()
                                        .size(10.5)
                                        .color(SW_MUTED),
                                    );
                                    ui.horizontal(|ui| {
                                        if ui.button(crate::localize::tr(ui.ctx(),"全部显示")).clicked() {
                                            self.hidden_ids.clear();
                                        }
                                        if ui.button(crate::localize::tr(ui.ctx(),"重置透明")).clicked() {
                                            self.transparent_ids.clear();
                                        }
                                        if ui.button(crate::localize::tr(ui.ctx(),"回退复位")).clicked() {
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
                        (TaskTab::Tree, SwIcon::OpenFolder, "项目导航树"),
                        (TaskTab::Library, SwIcon::DesignLibraryBooks, "设计库 / 多物理场属性库 (Design Library)"),
                        (TaskTab::ViewPalette, SwIcon::ViewPaletteIcon, "视图调色板 (View Palette — 工程图/四视图)"),
                        (TaskTab::Appearances, SwIcon::BeachBallAppearance, "外观、布景与背景亮度 (Appearances & Scenes)"),
                        (TaskTab::Ai, SwIcon::AiSparkCube, "AI 自然语言建模 (MCP)"),
                        (TaskTab::Dxf, SwIcon::DxfConvert, "2D DXF 矢量图转 3D"),
                        (TaskTab::Pareto, SwIcon::ParetoChart, "帕累托寻优 & 万级空间索引"),
                    ] {
                        let active = self.task_tab == tab;
                        if sw_icon_btn(ui, icon, 16.0, active, tip).clicked() {
                            if tab==TaskTab::ViewPalette&&self.active_module==ModuleId::Drawing2D{self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;self.task_tab=TaskTab::None;}else{self.task_tab = if active { TaskTab::None } else { tab };}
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
                                    TaskTab::Tree => "项目导航",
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
                            TaskTab::ViewPalette if self.active_module==ModuleId::Drawing2D => self.drawing_palette(ui),
                            TaskTab::ViewPalette => {
                                Self::group_box(ui, crate::localize::tr(ui.ctx(),"标准工程视图与多视口切换"), |ui| {
                                    ui.label(RichText::new(crate::localize::tr(ui.ctx(),"参考 SOLIDWORKS View Palette，一键切换视图或生成 2D 工程图：")).size(10.5).color(SW_MUTED));
                                    ui.add_space(4.0);
                                    if ui.button(crate::localize::tr(ui.ctx(),"■ 打开 2D 工程图图纸 (ISO A3 三视图)")).clicked() {
                                        self.switch_module(ModuleId::Drawing2D);
                                    }
                                    if ui.button(crate::localize::tr(ui.ctx(),"■ 切换 3D 四视图分屏 (Quad Viewport)")).clicked() {
                                        self.vp.mode = ViewportMode::QuadView3D;
                                    }
                                    ui.separator();
                                    ui.horizontal(|ui| {
                                        if ui.button(crate::localize::tr(ui.ctx(),"等轴测 (ISO)")).clicked() { self.vp.mode = ViewportMode::Single3D; self.vp.reset_home(); }
                                        if ui.button(crate::localize::tr(ui.ctx(),"俯视 (Top)")).clicked() { self.vp.orient([0,0,1]); }
                                    });
                                    ui.horizontal(|ui| {
                                        if ui.button(crate::localize::tr(ui.ctx(),"前视 (Front)")).clicked() { self.vp.orient([0,-1,0]); }
                                        if ui.button(crate::localize::tr(ui.ctx(),"右视 (Right)")).clicked() { self.vp.orient([1,0,0]); }
                                    });
                                    ui.separator();
                                    if ui.button(crate::localize::tr(ui.ctx(),"↗ 导出 AutoCAD 2D 图纸 (.dxf)")).clicked() {
                                        self.export_format("dxf");
                                    }
                                });
                            }
                            TaskTab::Appearances => {
                                Self::group_box(ui, crate::localize::tr(ui.ctx(),"工作区布景与显示状态"), |ui| {
                                    ui.label(RichText::new(crate::localize::tr(ui.ctx(),"图形区域布景 (Scene Background)")).strong().size(11.0));
                                    if ui.selectable_label(self.vp.scene_bg == SceneBackground::ClassicBlue, crate::localize::tr(ui.ctx(),"● 经典 SolidWorks 蓝白渐变")).clicked() {
                                        self.vp.scene_bg = SceneBackground::ClassicBlue;
                                    }
                                    if ui.selectable_label(self.vp.scene_bg == SceneBackground::PlainWhite, crate::localize::tr(ui.ctx(),"● 纯白出版布景 (Plain White)")).clicked() {
                                        self.vp.scene_bg = SceneBackground::PlainWhite;
                                    }
                                    if ui.selectable_label(self.vp.scene_bg == SceneBackground::StudioDark, crate::localize::tr(ui.ctx(),"● 深色工业布景 (Studio Dark)")).clicked() {
                                        self.vp.scene_bg = SceneBackground::StudioDark;
                                    }
                                    ui.separator();
                                    ui.label(RichText::new(crate::localize::tr(ui.ctx(),"快捷实体显示控制")).strong().size(11.0));
                                    if ui.button(crate::localize::tr(ui.ctx(),"切换 Z 向剖面视图 (Section View)")).clicked() {
                                        self.vp.section_view_enabled = !self.vp.section_view_enabled;
                                    }
                                    if ui.button(crate::localize::tr(ui.ctx(),"恢复全部隐藏与半透明实体")).clicked() {
                                        self.hidden_ids.clear();
                                        self.transparent_ids.clear();
                                        self.rollback_limit = self.doc.entities.len();
                                    }
                                });
                            }
                            TaskTab::Library => {
                                self.catalog_panel(ui);
                                let search=self.catalog.query.trim().to_lowercase();
                                let mut assign_pid = None;
                                for (pid, p) in &self.doc.property_library.profiles {
                                    if !format!("{} {} {}",pid,p.name,p.category).to_lowercase().contains(&search){continue;}
                                    Self::group_box(ui, &p.name, |ui| {
                                        ui.label(RichText::new(crate::localize::tr_message(ui.ctx(),format!("物理: ρ={} · fy={}MPa", p.physical.density_kg_m3, p.physical.yield_strength_mpa))).monospace().size(10.0).color(SW_MUTED));
                                        ui.label(RichText::new(crate::localize::tr_message(ui.ctx(),format!("化学: {} · 电磁 SE={}dB", p.chemical.iso12944_corrosion_class, p.electromagnetic.shielding_effectiveness_db))).monospace().size(10.0).color(SW_MUTED));
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(crate::localize::tr_message(ui.ctx(),format!("综合单价: {} {}/{}", p.cost.composite_unit_rate(), p.cost.currency.code(), p.cost.unit))).monospace().size(10.5));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if ui.small_button(crate::localize::tr(ui.ctx(),"赋予")).clicked() {
                                                    assign_pid = Some(pid.clone());
                                                }
                                            });
                                        });
                                    });
                                }
                                if let Some(pid) = assign_pid {
                                    if let Some(id) = self.selected_id {
                                        self.assign_material(id,pid);
                                    }else{self.notify("请先选择构件",true);}
                                }
                            }
                            TaskTab::Ai => {
                                ui.menu_button(crate::localize::tr(ui.ctx(),"切换工作模块"), |ui| {
                                    for m in ModuleId::ALL {
                                        if ui.button(m.label()).clicked(){ self.assistant_switch(m); ui.close_menu(); }
                                    }
                                });
                                self.ai_panel(ui);
                            }
                            TaskTab::Dxf => {
                                Self::group_box(ui, crate::localize::tr(ui.ctx(),"2D DXF 矢量解析 → 参数化 3D"), |ui| {
                                    ui.add(egui::TextEdit::multiline(&mut self.dxf_text).font(egui::TextStyle::Monospace).desired_rows(12).desired_width(f32::INFINITY));
                                    if ui.button(crate::localize::tr(ui.ctx(),"预览 DXF 重建")).clicked(){self.preview_dxf(&self.dxf_text.clone());}
                                    self.proposal_controls(ui);
                                });
                            }
                            TaskTab::Pareto => {
                                Self::group_box(ui, crate::localize::tr(ui.ctx(),"帕累托价值工程 (Cost vs Carbon vs SF)"), |ui| {
                                    if ui.button(crate::localize::tr(ui.ctx(),"★ 对选中构件运行帕累托寻优")).clicked() {
                                        if let Some(id) = self.selected_id {
                                            self.run_pareto_for_entity(id);
                                        }
                                    }
                                    if let Some(ref rep) = self.pareto_report {
                                        for c in rep.candidates.iter().take(10) {
                                            let star = if c.is_pareto_optimal { format!(" {}",crate::localize::tr(ui.ctx(),"★最优")) } else { String::new() };
                                            let col = if c.is_pareto_optimal { SW_OK } else { SW_MUTED };
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}{} | {} {}mm | {}:{} | {}:{}kg | SF:{}",
                                                    c.option_id,
                                                    star,
                                                    c.material_id.replace("mat-", ""),
                                                    c.section_height_mm,
                                                    crate::localize::tr(ui.ctx(),"价"),c.direct_cost,
                                                    crate::localize::tr(ui.ctx(),"碳"),c.embodied_carbon_kgco2e,
                                                    c.safety_factor
                                                ))
                                                .monospace()
                                                .size(10.0)
                                                .color(col),
                                            );
                                        }
                                    }
                                });
                                Self::group_box(ui, crate::localize::tr(ui.ctx(),"i128 空间索引与实例化合批"), |ui| {
                                    ui.label(
                                        RichText::new(crate::localize::tr_message(ui.ctx(),format!(
                                            "总构件: {} · 占用网格: {}\n实例化合批: {} (DrawCall 降低 {}%)",
                                            self.spatial_stats.total_entities,
                                            self.spatial_stats.occupied_cells,
                                            self.spatial_stats.unique_instancing_batches,
                                            self.spatial_stats.draw_call_reduction_pct
                                        )))
                                        .monospace()
                                        .size(10.5),
                                    );
                                });
                            }
                            TaskTab::Tree => self.project_tree(ui),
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
                            if ui.selectable_label(model_active, RichText::new(crate::localize::tr(ui.ctx(),"模型")).strong().size(10.5)).clicked() {
                                self.switch_module(ModuleId::Features);
                            }
                            let draw_active = !self.drawer_open && self.vp.mode == ViewportMode::Drawing2D;
                            if ui.selectable_label(draw_active, RichText::new(crate::localize::tr(ui.ctx(),"图纸1 (A3)")).size(10.5)).clicked() {
                                self.drawer_open = false;
                                self.switch_module(ModuleId::Drawing2D);
                            }
                            ui.separator();
                            for (m, lbl) in [
                                (DrawerMode::Motion4D, "运动算例 1 (4D/5D)"),
                                (DrawerMode::Costing, "BOQ 全费用算价表"),
                                (DrawerMode::Qto, "精准算量"),
                                (DrawerMode::Sim, "解析仿真"),
                                (DrawerMode::Assembly, "装配碰撞"),
                                (DrawerMode::Vo, "VO 变更"),
                            ] {
                                let active = self.drawer_open && self.drawer_mode == m;
                                if ui.selectable_label(active, RichText::new(lbl).size(10.5)).clicked() {
                                    if active {
                                        self.drawer_open = false;
                                    } else {
                                        self.switch_module(match m {
                                            DrawerMode::Sim => ModuleId::Simulation,
                                            DrawerMode::Assembly => ModuleId::Assembly,
                                            DrawerMode::Motion4D => ModuleId::Motion4D,
                                            DrawerMode::Qto => ModuleId::Qto,
                                            DrawerMode::Costing => ModuleId::Costing,
                                            DrawerMode::Vo => ModuleId::Phase4Vo,
                                        });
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
                                        ui.label(RichText::new(crate::localize::tr(ui.ctx(),if self.cost.pricing_issues.is_empty(){"BOQ 工程量清单明细"}else{"BOQ 已计价明细（存在未计价项，非完整预算）"})).strong());
                                        ScrollArea::both().id_salt("boq_left_scroll").show(ui, |ui| {
                                            egui::Grid::new("boq_grid").striped(true).spacing([8.0, 3.0]).show(ui, |ui| {
                                                for h in ["序号","构件","分部","PBS","CBS","描述","单位","数量","单价","合价","损耗率%","备品备件","标签","自定义"]{ui.strong(crate::localize::tr(ui.ctx(),h));}
                                                ui.end_row();
                                                for (i,l) in self.cost.boq_lines.iter().enumerate() {
                                                    ui.label((i+1).to_string());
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
                                                    for text in [&l.standard_section,&l.pbs_code,&l.cbs_code,&l.description,&l.unit]{ui.label(text);}
                                                    for amount in [l.billable_quantity,l.composite_unit_rate,l.line_total,l.wastage_pct]{ui.label(amount.to_string());}
                                                    let e=self.doc.entities.iter().find(|e|e.id==l.entity_id);
                                                    for key in project::NOTES {ui.label(e.and_then(|e|e.property_overrides.get(key)).map(String::as_str).unwrap_or("—"));}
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
                                        ui.label(RichText::new(crate::localize::tr_message(ui.ctx(),format!("全费用汇总 ({})", self.cost.standard_pack_name))).strong());
                                        ScrollArea::both().id_salt("boq_right_scroll").show(ui, |ui| {
                                            egui::Grid::new("fee_grid").striped(true).spacing([8.0, 3.0]).show(ui, |ui| {
                                                ui.strong(crate::localize::tr(ui.ctx(),"费用项目"));
                                                ui.strong(crate::localize::tr(ui.ctx(),"金额"));
                                                ui.strong(crate::localize::tr(ui.ctx(),"计费依据"));
                                                ui.end_row();
                                                ui.strong(crate::localize::tr(ui.ctx(),"直接 BOQ 合计"));
                                                ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, self.cost.direct_cost_total)).monospace().strong().color(SW_BLUE));
                                                ui.label(RichText::new(crate::localize::tr_engine(ui.ctx(),"Direct L/M/P/S")).size(10.0).color(SW_MUTED));
                                                ui.end_row();
                                                for f in &self.cost.fee_lines {
                                                    ui.label(RichText::new(&f.name).size(11.0));
                                                    ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, f.amount)).monospace().size(10.5));
                                                    ui.label(RichText::new(crate::localize::tr_engine(ui.ctx(),&f.basis_label)).monospace().size(10.0).color(SW_MUTED));
                                                    ui.end_row();
                                                }
                                                ui.label(RichText::new(crate::localize::tr(ui.ctx(),"含税总造价 (Grand Total)")).strong().color(SW_OK));
                                                ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, self.cost.grand_total_incl_tax)).monospace().strong().color(SW_OK));
                                                ui.label(RichText::new(format!("P80={} / P90={}", self.cost.risk_band.p80_estimate, self.cost.risk_band.p90_estimate)).monospace().size(10.0));
                                                ui.end_row();
                                                ui.small(crate::localize::tr(ui.ctx(),"固定系数估算（非概率模拟）"));
                                            });
                                        });
                                    },
                                );
                            });
                        }
                        DrawerMode::Qto => {
                            ScrollArea::both().id_salt("qto_scroll").show(ui, |ui| {
                                egui::Grid::new("qto_grid").striped(true).spacing([10.0, 3.0]).show(ui, |ui| {
                                    ui.strong(crate::localize::tr(ui.ctx(),"构件 / 复合子目"));
                                    ui.strong("PBS (RIBA/Uniclass)");
                                    ui.strong("CBS");
                                    ui.strong(crate::localize::tr(ui.ctx(),"计费量"));
                                    ui.strong(crate::localize::tr(ui.ctx(),"零浮点扣减审计公式"));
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
                            if self.external_mode(){self.external_drawer(ui);}
                            else if self.activity_mode(){ui.label(crate::localize::tr(ui.ctx(),"独立活动计划的已计价直接成本曲线与时段检查显示在活动面板；非项目旧5D现金流。"));}
                            else{ScrollArea::both().id_salt("m4d_scroll").show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let max_d = self.constraints.total_schedule_days.max(1);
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
                                    ui.strong(crate::localize::tr(ui.ctx(),"月度周期"));
                                    ui.strong(crate::localize::tr(ui.ctx(),"活跃构件"));
                                    ui.strong(crate::localize::tr(ui.ctx(),"当期资金"));
                                    ui.strong(crate::localize::tr(ui.ctx(),"累计资金 (5D S-Curve)"));
                                    ui.end_row();
                                    for pt in &self.constraints.cash_flow_s_curve {
                                        ui.label(&pt.label);
                                        ui.label(format!("{}", pt.active_entity_count));
                                        ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, pt.period_cost)).monospace());
                                        ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, pt.cumulative_cost)).monospace().strong().color(SW_BLUE));
                                        ui.end_row();
                                    }
                                });
                            });}
                        }
                        DrawerMode::Sim => {
                            ScrollArea::both().id_salt("sim_scroll").show(ui, |ui| {
                                if let Some(sim) = self.sim_result.clone() {
                                    let loc_ctx=ui.ctx().clone();
                                    ui.columns(2, |cols| {
                                        cols[0].label(RichText::new(format!("{} — {:?}", sim.entity_name, sim.domain)).strong());
                                        cols[0].label(RichText::new(crate::localize::tr_message(&loc_ctx,&sim.solver_backend)).color(SW_MUTED));
                                        cols[0].label(RichText::new(crate::localize::tr_message(&loc_ctx,format!("{}: {} {} (筛查限值 {})",crate::localize::tr_message(&loc_ctx,&sim.primary_metric_name),sim.primary_value,sim.primary_unit,sim.allowable_limit))).monospace().strong().color(if sim.passed { SW_OK } else { SW_ERR }));
                                        cols[0].label(RichText::new(format!("{}: {} {}", crate::localize::tr_message(&loc_ctx,&sim.secondary_metric_name),sim.secondary_value, sim.secondary_unit)).monospace());
                                        cols[0].label(crate::localize::tr_message(&loc_ctx,&sim.summary));
                                        if cols[0].button(crate::localize::tr(&loc_ctx,if sim.plate.is_some(){"导出解析计算明细"}else{"导出未执行的复核模板"})).clicked(){self.export_solver();}
                                        if cols[0].button(crate::localize::tr(&loc_ctx,"导出完整计算记录 JSON")).clicked(){self.export_current_case();}
                                        cols[1].label(RichText::new(crate::localize::tr(&loc_ctx,if sim.plate.is_some(){"解析计算记录（非有限元结果）"}else{"未执行的外部求解器模板（非求解结果）"})).strong());
                                        cols[1].add(
                                            egui::TextEdit::multiline(&mut sim.solver_deck_preview.clone())
                                                .font(egui::TextStyle::Monospace)
                                                .desired_rows(7)
                                                .desired_width(f32::INFINITY),
                                        );
                                    });
                                } else {
                                    ui.label(crate::localize::tr(ui.ctx(),"请在05仿真选择构件、设置载荷后运行解析筛查；历史算例不会自动成为当前结果。"));
                                }
                            });
                        }
                        DrawerMode::Assembly => {
                            if self.instance_mode(){ui.label(crate::localize::tr(ui.ctx(),"独立实例检查与数量统计显示在实例属性面板；源构件工程量不变。"));}
                            else{ScrollArea::both().id_salt("asm_scroll").show(ui, |ui| {
                                let loc_ctx=ui.ctx().clone();
                                    ui.columns(2, |cols| {
                                    cols[0].label(RichText::new(crate::localize::tr(&loc_ctx,"空间碰撞与工程约束校核")).strong());
                                    for c in &self.constraints.checks {
                                        cols[0].horizontal(|ui| {
                                            ui.label(RichText::new(if c.passed { "✓" } else { "▲" }).color(if c.passed { SW_OK } else { SW_ERR }));
                                            ui.strong(crate::localize::tr_message(&loc_ctx,&c.title));
                                            ui.label(RichText::new(crate::localize::tr_message(&loc_ctx,&c.actual_value)).monospace().color(SW_MUTED));
                                        });
                                    }
                                    cols[1].label(RichText::new(crate::localize::tr(&loc_ctx,"DfMA 40尺高柜运输包络校核")).strong());
                                    for r in &self.constraints.dfma_reports {
                                        cols[1].label(
                                            RichText::new(format!(
                                                "{} | {}×{}×{} mm | {}",
                                                r.assembly_group,
                                                r.envelope_length_mm,
                                                r.envelope_width_mm,
                                                r.envelope_height_mm,
                                                crate::localize::tr(&loc_ctx,if r.fits_40ft_hc_container { "40ft HC PASS" } else { "超限/需拆分" })
                                            ))
                                            .monospace()
                                            .size(11.0),
                                        );
                                    }
                                });
                            });}
                        }
                        DrawerMode::Vo => {
                            ScrollArea::both().id_salt("vo_scroll").show(ui, |ui| {
                                if let Some(ref vo) = self.vo_report {
                                    ui.label(
                                        RichText::new(crate::localize::tr_message(ui.ctx(),format!(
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
                                        )))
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
                                    ui.label(crate::localize::tr(ui.ctx(),"请选择模块11变更并执行变更核算。"));
                                }
                            });
                        }
                    });
                }
            });

        // ==================== 6. CENTER 3D GRAPHICS VIEWPORT ====================
        let active_cmd_lbl = match self.active_command {
            ActiveCommand::ExtrudeBoss if self.vp.line => Some("绘制直线"),
            ActiveCommand::ExtrudeBoss if self.vp.rectangle_centered.is_some() => Some("绘制矩形"),
            ActiveCommand::ExtrudeBoss => Some("拉伸凸台"),
            ActiveCommand::EditDualTags => Some("PBS+CBS赋码"),
            ActiveCommand::None => None,
        };
        let ghost = if self.active_command == ActiveCommand::ExtrudeBoss && self.vp.rectangle_centered.is_none() {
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
                if self.vp.mode==ViewportMode::Drawing2D {self.drawing_canvas(ui);return;}
                if self.cad_canvas(ui){return;}
                let inst_mode=self.instance_mode();
                let external_scene=self.external_scene();
                let (paths,markers,fit)=self.motion_overlays();self.vp.motion_paths=paths;self.vp.motion_markers=markers;self.vp.motion_fit_points=fit;
                if external_scene.is_some(){ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"施工模拟 / 当前位姿 · 红色为当前重叠/候选 · 不改源模型"));}
                let activity_scene=self.activity_scene();
                if activity_scene.is_some(){ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),if self.activity_is_preview(){"活动排程候选回放（未提交）"}else{"独立活动计划/实际记录回放（非施工形态模拟）"}));}
                let preview_id=if inst_mode{self.instance_selected()}else{self.cad_preview().map(|e|e.id).or(self.selected_id)};
                let inst_scene=self.instance_scene();
                if inst_mode{
                    ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),if self.instance_has_current_preview(){"独立实例预览（未提交；源几何不变）"}else{"独立实例装配空间（不计入项目BOQ）"}));
                }
                let model_preview=if inst_mode||activity_scene.is_some()||external_scene.is_some(){None}else{self.model_scene()};
                let assembly_preview=if model_preview.is_none()&&!inst_mode{self.assembly_preview_scene()}else{None};
                if assembly_preview.is_some(){ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"装配定位预览（未提交）"));}
                let preview=external_scene.as_ref().or(activity_scene.as_ref()).or(inst_scene.as_ref()).or(model_preview.as_ref()).or(assembly_preview.as_ref());
                let items=preview.map(|v|v.as_slice()).unwrap_or(&self.doc.entities);
                let display_day=if activity_scene.is_some(){self.activity_display_day()}else if preview.is_some(){None}else{self.active_day};
                let empty=HashSet::new();
                vp_action = show_viewport(
                    ui,
                    &mut self.vp,
                    &self.doc.project_code,
                    &self.doc.sketches,
                    items,
                    if model_preview.is_some()||inst_mode||external_scene.is_some(){&empty}else{&self.hidden_ids},
                    &self.transparent_ids,
                    if preview.is_some(){items.len()}else{self.rollback_limit},
                    preview_id,
                    display_day,
                    if inst_mode{None}else{self.sim_result.as_ref()},
                    if inst_mode{None}else{active_cmd_lbl},
                    if inst_mode{None}else{ghost},
                    prop_mgr_open,
                );
            });

        // Official SOLIDWORKS 2026 Welcome Dialog Box (Part / Assembly / Drawing Quick Switcher)
        if self.welcome_open {
            let mut open = self.welcome_open;
            egui::Window::new(crate::localize::tr(ctx,"欢迎使用 Engos")).id(egui::Id::new("engos-welcome-dialog"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.menu_button(crate::localize::tr(ui.ctx(),"新建空白工程"),|ui|{
                        ui.label(crate::localize::tr(ui.ctx(),"将替换当前工作区，请先保存未保存的修改。"));
                        if ui.button(crate::localize::tr(ui.ctx(),"确认新建空白工程")).clicked(){self.start_project();ui.close_menu();}
                    });
                    ui.label(RichText::new(crate::localize::tr(ui.ctx(),"选择文档与工程视图模式 (零浮点 i128 nm 内核):")).strong());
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
                        if ui.button(crate::localize::tr(ui.ctx(),"打开本地工程包 (.ecp)")).clicked() {
                            self.load_local_ecp();
                            self.welcome_open = false;
                        }
                        if ui.button(crate::localize::tr(ui.ctx(),"AI 自然语言快速建模")).clicked() {
                            self.task_tab = TaskTab::Ai;
                            self.welcome_open = false;
                        }
                    });
                });
            if !open {
                self.welcome_open = false;
            }
        }

        // Independent instances never dispatch design source editing actions.
        if self.external_mode(){if let ViewportAction::SelectEntity(id)=vp_action{self.selected_id=Some(id);}return;}
        if self.instance_mode(){self.instance_dispatch(vp_action);return;}
        // Dispatch SolidWorks + Autodesk Viewport Actions
        if self.unconfirmed_feature() {
            if let ViewportAction::SelectEntity(id)=vp_action{self.pick_model_target(id);}
            return;
        }
        match vp_action {
            ViewportAction::None => {}
            ViewportAction::StartLine => self.cad_shortcut("L"),
            ViewportAction::SketchLine([x,y,x2,y2]) => {
                use eng_core::sketch::SketchPoint2D;
                let id = format!("sk-{}",self.doc.sketches.len()+1);
                self.doc.sketches.push(Sketch2D{
                    name:format!("直线 {id}"), id, plane:"XY".into(),
                    elevation:FixedLength::from_mm(300),
                    points:vec![SketchPoint2D::from_mm(x.into(),y.into()),SketchPoint2D::from_mm(x2.into(),y2.into())],
                    closed:false, constraints:vec![],
                });
                self.active_command=ActiveCommand::None;
                self.left_tab=LeftTab::FeaturePbs;
                self.recompute_all();
                self.notify("已保存直线草图 · L 继续绘制",false);
            }
            ViewportAction::SketchBounds([x,y,w,d]) => {
                [self.sketch_x,self.sketch_y,self.sketch_w,self.sketch_d]=[x,y,w,d].map(|n|n.to_string());
                self.vp.orient([1,-1,1]);
                self.notify("轮廓已完成 · 可调整高度，Enter 确认拉伸，Esc 取消",false);
            }
            ViewportAction::SelectEntity(id) => self.selected_id = Some(id),
            ViewportAction::ConfirmActiveCommand => self.confirm_active_command(),
            ViewportAction::CancelActiveCommand => self.cancel_active_command(),
            ViewportAction::EditEntityProperties(id) => {
                self.switch_module(ModuleId::Props);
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
            ViewportAction::StartExtrudeCommand => self.cad_shortcut("E"),
            ViewportAction::StartSketchCommand => self.cad_shortcut("R"),
            ViewportAction::InspectQto => self.switch_module(ModuleId::Qto),
            ViewportAction::OpenSheet => self.switch_module(ModuleId::Drawing2D),
            ViewportAction::OpenAppearancesPane => self.task_tab = TaskTab::Appearances,
        }
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let start_drawing = args.iter().any(|a| a == "--drawing");
    let start_props = args.iter().any(|a| a == "--props");
    let start_quad = args.iter().any(|a| a == "--quad");
    let start_section = args.iter().any(|a| a == "--section");
    let start_extrude = args.iter().any(|a| a == "--extrude");
    let start_sim = args.iter().any(|a| a == "--sim");
    let start_assembly = args.iter().any(|a| a == "--assembly");
    let start_4d = args.iter().any(|a| a == "--4d");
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
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Engos · 工程设计与协同")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([1024.0, 680.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/engos_icon_256.png")) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Engos",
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
            } else if start_props {
                app.switch_module(ModuleId::Props);
                app.props_state.active_tab = props::PropDimTab::Physical;
            } else if start_quad {
                app.vp.mode = ViewportMode::QuadView3D;
            } else if start_extrude {
                app.switch_module(ModuleId::Sketch);
                app.vp.flyout_tree_expanded = true;
            } else if start_sim {
                app.switch_module(ModuleId::Simulation);
                app.vp.show_fea_mesh = true;
                app.sim_run_with_state(SimulationDomain::PhysicalStructural);
            } else if start_assembly {
                app.switch_module(ModuleId::Assembly);
                app.vp.exploded_view = true;
                app.drawer_open = false;
            } else if start_4d {
                app.switch_module(ModuleId::Motion4D);
                app.active_day = Some(45);
            } else if args.iter().any(|a| a == "--qto") {
                app.switch_module(ModuleId::Qto);
            } else if start_boq {
                app.switch_module(ModuleId::Costing);
            }
            if start_ref_planes {
                app.vp.show_ref_planes = true;
            }
            if start_section {
                app.vp.section_view_enabled = true;
            }
            if start_boq {
                app.switch_module(ModuleId::Costing);
            }
            if let Some(f) = start_flyout.clone() {
                app.demo_flyout_id = Some(f);
            }
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod toolbar_tests;
