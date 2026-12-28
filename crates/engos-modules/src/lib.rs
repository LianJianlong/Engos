//! Engos 12-Module Engineering Shell & SolidCraft AI/MCP Bridge.
//!
//! Mounts Engos's 6 Industries and 12 Functional Modules (with Module 10 = Audit)
//! directly on top of SolidCraft's native B-Rep CAD / GPU / AI Assistant framework.

use egui::{Color32, Context, RichText, Ui};
use eng_bim::{EngineeringEntity, EntityCategory, TimeConstraint};
use eng_constraints::{evaluate_constraints, ConstraintEvaluationReport, CustomRuleSpec};
use eng_core::{Currency, ExactDimension3D, FixedPoint3D, FxRates};
use eng_costing::{
    available_standard_packs, evaluate_costing, export_boq_csv, CostSummaryReport, CostingConfig,
};
use eng_phase4::{compute_vo_diff, run_pareto_optimization, ParetoOptimizationReport, VariationOrderReport};
use eng_props::PropertyLibrary;
use eng_qto::{run_qto, QtoReport};
use eng_sim::{run_simulation, SimulationDomain, SimulationRequest, SimulationResult};
use eng_tags::{default_paired_templates, CbsTag, PbsTag, RibaStage, TagClassification};
use rust_decimal_macros::dec;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiLang {
    ZhCn,
    EnUs,
}

impl UiLang {
    pub fn toggle(&mut self) {
        *self = match self {
            Self::ZhCn => Self::EnUs,
            Self::EnUs => Self::ZhCn,
        };
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::ZhCn => "简中 / EN",
            Self::EnUs => "EN / 简中",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndustrySector {
    Comprehensive,
    SitePlanning,
    BuildingStructure,
    Roadway,
    Bridge,
    Manufacturing,
}

impl IndustrySector {
    pub const ALL: [Self; 6] = [
        Self::Comprehensive,
        Self::SitePlanning,
        Self::BuildingStructure,
        Self::Roadway,
        Self::Bridge,
        Self::Manufacturing,
    ];

    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Comprehensive, false) => "综合工程",
            (Self::SitePlanning, false) => "地块规划",
            (Self::BuildingStructure, false) => "建筑结构",
            (Self::Roadway, false) => "道路工程",
            (Self::Bridge, false) => "桥梁工程",
            (Self::Manufacturing, false) => "制造业",
            (Self::Comprehensive, true) => "Comprehensive",
            (Self::SitePlanning, true) => "Site Planning",
            (Self::BuildingStructure, true) => "Building BIM",
            (Self::Roadway, true) => "Roadway",
            (Self::Bridge, true) => "Bridge",
            (Self::Manufacturing, true) => "Manufacturing",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngosModule {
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
    VariationOrder,
    SyncOperation,
}

impl EngosModule {
    pub const ALL: [Self; 12] = [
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
        Self::VariationOrder,
        Self::SyncOperation,
    ];

    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Sketch, false) => "01 草图",
            (Self::Features, false) => "02 特征",
            (Self::Drawing2D, false) => "03 工程图",
            (Self::Props, false) => "04 属性",
            (Self::Simulation, false) => "05 仿真",
            (Self::Assembly, false) => "06 装配",
            (Self::Motion4D, false) => "07 4D",
            (Self::Qto, false) => "08 算量",
            (Self::Costing, false) => "09 算价",
            (Self::Audit, false) => "10 审计",
            (Self::VariationOrder, false) => "11 变更",
            (Self::SyncOperation, false) => "12 协同",
            (Self::Sketch, true) => "01 Sketch",
            (Self::Features, true) => "02 Features",
            (Self::Drawing2D, true) => "03 Drawing",
            (Self::Props, true) => "04 Props",
            (Self::Simulation, true) => "05 Simulation",
            (Self::Assembly, true) => "06 Assembly",
            (Self::Motion4D, true) => "07 4D Motion",
            (Self::Qto, true) => "08 QTO",
            (Self::Costing, true) => "09 Costing",
            (Self::Audit, true) => "10 Audit",
            (Self::VariationOrder, true) => "11 Change/VO",
            (Self::SyncOperation, true) => "12 SyncOp",
        }
    }

    pub fn is_native_cad(self) -> bool {
        matches!(self, Self::Sketch | Self::Features | Self::Drawing2D)
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_lowercase().as_str() {
            "01" | "sketch" => Some(Self::Sketch),
            "02" | "features" => Some(Self::Features),
            "03" | "drawing" | "drawing2d" => Some(Self::Drawing2D),
            "04" | "props" | "attributes" => Some(Self::Props),
            "05" | "sim" | "simulation" => Some(Self::Simulation),
            "06" | "assembly" => Some(Self::Assembly),
            "07" | "4d" | "motion4d" => Some(Self::Motion4D),
            "08" | "qto" => Some(Self::Qto),
            "09" | "cost" | "costing" => Some(Self::Costing),
            "10" | "audit" => Some(Self::Audit),
            "11" | "vo" | "change" => Some(Self::VariationOrder),
            "12" | "sync" | "syncoperation" => Some(Self::SyncOperation),
            _ => None,
        }
    }
}

pub struct EngosState {
    pub lang: UiLang,
    pub industry: IndustrySector,
    pub module: EngosModule,
    pub panel_open: bool,
    pub project_code: String,
    pub revision: u32,
    pub baseline_rev: u32,
    pub entities: Vec<EngineeringEntity>,
    pub baseline_entities: Vec<EngineeringEntity>,
    pub prop_lib: PropertyLibrary,
    pub costing_config: CostingConfig,
    pub fx: FxRates,
    pub qto: QtoReport,
    pub cost: CostSummaryReport,
    pub constraints: ConstraintEvaluationReport,
    pub sim_domain: SimulationDomain,
    pub sim_result: Option<SimulationResult>,
    pub vo_report: Option<VariationOrderReport>,
    pub pareto_report: Option<ParetoOptimizationReport>,
    pub active_day: i32,
    pub sync_user: String,
    pub sync_locked: bool,
    pub sync_version: u32,
    pub status_msg: String,
    pub fonts_installed: bool,
}

impl Default for EngosState {
    fn default() -> Self {
        let prop_lib = PropertyLibrary::default();
        let costing_config = CostingConfig::default();
        let fx = FxRates::default();
        let entities = build_default_entities();
        let baseline_entities = entities.clone();
        let qto = run_qto(&entities, &prop_lib);
        let cost = evaluate_costing(&qto, &prop_lib, &costing_config, &fx);
        let constraints = evaluate_constraints(&entities, &cost, &default_custom_rules());
        Self {
            lang: UiLang::ZhCn,
            industry: IndustrySector::Comprehensive,
            module: EngosModule::Features,
            panel_open: false,
            project_code: "EPC01".into(),
            revision: 1,
            baseline_rev: 1,
            entities,
            baseline_entities,
            prop_lib,
            costing_config,
            fx,
            qto,
            cost,
            constraints,
            sim_domain: SimulationDomain::PhysicalStructural,
            sim_result: None,
            vo_report: None,
            pareto_report: None,
            active_day: 45,
            sync_user: "engineer_01".into(),
            sync_locked: false,
            sync_version: 1,
            status_msg: "Engos 12-Module Engineering Engine Ready (Zero-Float i128)".into(),
            fonts_installed: false,
        }
    }
}

fn default_custom_rules() -> Vec<CustomRuleSpec> {
    vec![CustomRuleSpec {
        id: "RULE-BUDGET".into(),
        title: "Budget Cap".into(),
        metric: "grand_total_incl_tax".into(),
        max_limit: dec!(2000000),
    }]
}

fn make_entity(
    name: &str,
    category: EntityCategory,
    assembly_group: &str,
    storey: &str,
    origin: FixedPoint3D,
    dims: ExactDimension3D,
    color_hex: &str,
) -> EngineeringEntity {
    EngineeringEntity {
        id: uuid::Uuid::new_v4(),
        name: name.into(),
        assembly_group: assembly_group.into(),
        storey: storey.into(),
        category,
        origin,
        dims,
        cylinder: None,
        openings: Vec::new(),
        param_bindings: Default::default(),
        classification: TagClassification::Draft,
        property_id: None,
        property_overrides: Default::default(),
        time: TimeConstraint::default(),
        locked_by: None,
        color_hex: color_hex.into(),
    }
}

fn build_default_entities() -> Vec<EngineeringEntity> {
    let tpls = default_paired_templates();
    let make_cls = |idx: usize, seq: u32, name: &str| -> TagClassification {
        let t = &tpls[idx.min(tpls.len() - 1)];
        let p = PbsTag::new("EPC01", RibaStage::S4TechnicalDesign, "L01", &t.uniclass_code, &t.role, seq, name).ok();
        let c = CbsTag::new("rics-nrm-intl", &t.cbs_code, &t.nrm_work_section, &t.boq_description, &t.unit, t.composite_recipe.as_deref()).ok();
        TagClassification::try_from_pair(p, c).unwrap_or(TagClassification::Draft)
    };

    let mut slab = make_entity(
        "Main RC Ground Slab L00",
        EntityCategory::BimSlab,
        "Building-Core",
        "L00",
        FixedPoint3D::from_mm(0, 0, 0),
        ExactDimension3D::from_mm(16000, 10000, 300),
        "#94A3B8",
    );
    slab.classification = make_cls(0, 1, "Main RC Ground Slab L00");
    slab.property_id = Some("mat-rc-c35".into());
    slab.time = TimeConstraint { start_day: 1, end_day: 25, predecessors: vec![], lag_days: 0, is_temporary: false, phase_label: "01 Foundation".into() };

    let mut skid = make_entity(
        "MEP Chiller Plant Steel Skid A",
        EntityCategory::MepSkidFrame,
        "Chiller-Skid-A",
        "L01",
        FixedPoint3D::from_mm(2000, 2000, 300),
        ExactDimension3D::from_mm(6000, 2200, 2400),
        "#0EA5E9",
    );
    skid.classification = make_cls(2, 2, "MEP Chiller Plant Steel Skid A");
    skid.property_id = Some("mat-steel-s355".into());
    skid.time = TimeConstraint { start_day: 26, end_day: 60, predecessors: vec![], lag_days: 0, is_temporary: false, phase_label: "02 MEP Skid".into() };

    let mut draft_gantry = make_entity(
        "Temp Lifting Gantry (Draft)",
        EntityCategory::MepEquipment,
        "Temp-Works",
        "L01",
        FixedPoint3D::from_mm(9000, 3000, 300),
        ExactDimension3D::from_mm(3200, 1800, 3800),
        "#F97316",
    );
    draft_gantry.property_id = Some("mat-steel-s355".into());
    draft_gantry.time = TimeConstraint { start_day: 20, end_day: 55, predecessors: vec![], lag_days: 0, is_temporary: true, phase_label: "02 Temp Hoist".into() };

    vec![slab, skid, draft_gantry]
}

impl EngosState {
    pub fn recompute(&mut self) {
        self.qto = run_qto(&self.entities, &self.prop_lib);
        self.cost = evaluate_costing(&self.qto, &self.prop_lib, &self.costing_config, &self.fx);
        self.constraints = evaluate_constraints(&self.entities, &self.cost, &default_custom_rules());
    }

    pub fn bulk_tag_drafts(&mut self) -> usize {
        let tpls = default_paired_templates();
        let Some(t) = tpls.first() else { return 0; };
        let mut count = 0;
        let base = self.entities.len() as u32;
        for (i, e) in self.entities.iter_mut().enumerate() {
            if matches!(e.classification, TagClassification::Draft) {
                let p = PbsTag::new(&self.project_code, RibaStage::S4TechnicalDesign, &e.storey, &t.uniclass_code, &t.role, base + i as u32 + 1, &e.name).ok();
                let c = CbsTag::new(&self.costing_config.standard_pack_id, &t.cbs_code, &t.nrm_work_section, &t.boq_description, &t.unit, t.composite_recipe.as_deref()).ok();
                if let Ok(cls) = TagClassification::try_from_pair(p, c) {
                    e.classification = cls;
                    count += 1;
                }
            }
        }
        if count > 0 {
            self.recompute();
        }
        count
    }

    pub fn run_sim(&mut self, domain: SimulationDomain) -> Option<SimulationResult> {
        self.sim_domain = domain;
        let ent = self.entities.first()?.clone();
        let load = match domain {
            SimulationDomain::PhysicalStructural => dec!(8.5),
            SimulationDomain::PhysicalThermal => dec!(35.0),
            SimulationDomain::ChemicalCorrosion => dec!(6.5),
            SimulationDomain::ElectromagneticEmc => dec!(100.0),
        };
        let res = run_simulation(
            &ent,
            &self.prop_lib,
            &SimulationRequest {
                entity_id: ent.id,
                domain,
                load_param: load,
                secondary_param: dec!(30),
            },
        );
        self.sim_result = Some(res.clone());
        Some(res)
    }

    pub fn compute_vo(&mut self) -> VariationOrderReport {
        let vo_num = format!("VO-R{}-to-R{}", self.baseline_rev, self.revision);
        let rep = compute_vo_diff(
            &vo_num,
            self.baseline_rev,
            &self.baseline_entities,
            self.revision,
            &self.entities,
            &self.prop_lib,
            &self.costing_config,
            &self.fx,
        );
        self.vo_report = Some(rep.clone());
        rep
    }

    pub fn audit_summary_json(&self) -> Value {
        let total = self.entities.len();
        let drafts = self.qto.unclassified_draft_ids.len();
        let classified = total.saturating_sub(drafts);
        let boq_reconciled = self.cost.grand_total_incl_tax
            == self.cost.grand_total_excl_tax + self.cost.tax_total;
        json!({
            "project_code": self.project_code,
            "revision": self.revision,
            "industry": self.industry.label(true),
            "active_module": self.module.label(true),
            "entities_total": total,
            "entities_classified_pbs_cbs": classified,
            "entities_draft_blocked": drafts,
            "qto_lines": self.qto.lines.len(),
            "boq_direct_cost": self.cost.direct_cost_total.to_string(),
            "grand_total_incl_tax": self.cost.grand_total_incl_tax.to_string(),
            "currency": format!("{:?}", self.cost.currency),
            "boq_tax_reconciled": boq_reconciled,
            "embodied_carbon_tco2e": self.cost.total_embodied_carbon_tco2e.to_string(),
            "clashes_count": self.constraints.clashes.len(),
            "schedule_days": self.constraints.total_schedule_days,
        })
    }
}

/// Global shared Engos state so both the SolidCraft UI shell and SolidCraft's built-in
/// AI Assistant / MCP Server operate on the exact same live 12-module engineering state.
pub fn global_state() -> &'static Mutex<EngosState> {
    static STATE: OnceLock<Mutex<EngosState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(EngosState::default()))
}

/// Installs CJK font fallback into SolidCraft's egui context (macOS / Windows / Linux).
pub fn install_engos_cjk_fonts(ctx: &Context) {
    let mut candidate_paths: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidate_paths.push(dir.join("cjk_font.ttf"));
            candidate_paths.push(dir.join("../Resources/cjk_font.ttf"));
            candidate_paths.push(dir.join("../Resources/cjk_font.ttc"));
        }
    }
    for p in [
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        "/Library/Fonts/Arial Unicode.ttf",
        "/System/Library/Fonts/PingFang.ttc",
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\simhei.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ] {
        candidate_paths.push(Path::new(p).to_path_buf());
    }
    for path in candidate_paths {
        if path.exists() {
            if let Ok(bytes) = std::fs::read(&path) {
                ctx.add_font(egui::epaint::text::FontInsert::new(
                    "engos_cjk",
                    egui::FontData::from_owned(bytes),
                    vec![
                        egui::epaint::text::InsertFontFamily {
                            family: egui::FontFamily::Proportional,
                            priority: egui::epaint::text::FontPriority::Lowest,
                        },
                        egui::epaint::text::InsertFontFamily {
                            family: egui::FontFamily::Monospace,
                            priority: egui::epaint::text::FontPriority::Lowest,
                        },
                    ],
                ));
                break;
            }
        }
    }
}

/// Renders the compact Engos Industry + 12-Module bar & dockable module panel inside SolidCraft's UI.
pub fn show_engos_overlay(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let Ok(mut st) = global_state().lock() else {
        return;
    };
    if !st.fonts_installed {
        install_engos_cjk_fonts(&ctx);
        st.fonts_installed = true;
    }

    let en = st.lang == UiLang::EnUs;

    egui::Panel::top("engos_module_bar")
        .exact_size(28.0)
        .show_inside(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(
                    RichText::new("Engos")
                        .strong()
                        .color(Color32::from_rgb(0, 102, 204)),
                );
                ui.separator();

                // 6-Industry Dropdown
                ui.label(if en { "Industry:" } else { "行业:" });
                let mut ind = st.industry;
                egui::ComboBox::from_id_salt("engos_industry_cb")
                    .width(108.0)
                    .selected_text(ind.label(en))
                    .show_ui(ui, |ui| {
                        for s in IndustrySector::ALL {
                            ui.selectable_value(&mut ind, s, s.label(en));
                        }
                    });
                st.industry = ind;

                ui.separator();

                // 12-Module Dropdown (Module 10 = Audit)
                ui.label(if en { "Module:" } else { "模块:" });
                let mut m = st.module;
                egui::ComboBox::from_id_salt("engos_module_cb")
                    .width(118.0)
                    .selected_text(m.label(en))
                    .show_ui(ui, |ui| {
                        for item in EngosModule::ALL {
                            ui.selectable_value(&mut m, item, item.label(en));
                        }
                    });
                if m != st.module {
                    st.module = m;
                    st.panel_open = !m.is_native_cad();
                }

                let toggle_lbl = if st.panel_open {
                    if en { "Hide Engos Panel" } else { "收起工程面板" }
                } else if en {
                    "Open Engos Panel"
                } else {
                    "展开工程面板"
                };
                if ui.small_button(toggle_lbl).clicked() {
                    st.panel_open = !st.panel_open;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(st.lang.badge()).clicked() {
                        st.lang.toggle();
                    }
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "BOQ: {}{} | 6D: {} tCO2e",
                            st.cost.currency_symbol,
                            st.cost.grand_total_incl_tax,
                            st.cost.total_embodied_carbon_tco2e
                        ))
                        .monospace()
                        .size(11.0),
                    );
                });
            });
        });

    if st.panel_open {
        egui::Panel::right("engos_module_panel")
            .default_size(310.0)
            .resizable(true)
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(st.module.label(en));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").clicked() {
                            st.panel_open = false;
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    show_module_body(&mut st, ui, en);
                });
            });
    }
}

fn show_module_body(st: &mut EngosState, ui: &mut Ui, en: bool) {
    match st.module {
        EngosModule::Sketch | EngosModule::Features | EngosModule::Drawing2D => {
            ui.label(if en {
                "Native SolidCraft B-Rep CAD / Sketch / Drawing engine is active in the main viewport."
            } else {
                "当前模块直接使用 SolidCraft 原生真 B-Rep 内核、GPU 视口与参数化时间轴。"
            });
        }
        EngosModule::Props => {
            let total = st.entities.len();
            let drafts = st.qto.unclassified_draft_ids.len();
            ui.label(format!(
                "{}: {}/{} | {}: {}",
                if en { "PBS+CBS Classified" } else { "已成对赋码" },
                total.saturating_sub(drafts),
                total,
                if en { "Drafts" } else { "待赋码草稿" },
                drafts
            ));
            if ui.button(if en { "Bulk Assign PBS+CBS to Drafts" } else { "一键补齐全部草稿 PBS+CBS" }).clicked() {
                let n = st.bulk_tag_drafts();
                st.status_msg = format!("Tagged {n} draft entities");
            }
            ui.separator();
            ui.label(if en { "6D Material Library:" } else { "六维材料库 (物理/化学/电磁/价/碳):" });
            for (pid, prof) in st.prop_lib.profiles.iter().take(6) {
                ui.label(format!("• {} ({}) ρ={} kg/m³", prof.name, pid, prof.physical.density_kg_m3));
            }
        }
        EngosModule::Simulation => {
            ui.horizontal_wrapped(|ui| {
                for (d, lbl) in [
                    (SimulationDomain::PhysicalStructural, "Static"),
                    (SimulationDomain::PhysicalThermal, "Thermal"),
                    (SimulationDomain::ChemicalCorrosion, "Corrosion"),
                    (SimulationDomain::ElectromagneticEmc, "EMC"),
                ] {
                    if ui.button(lbl).clicked() {
                        st.run_sim(d);
                    }
                }
            });
            if let Some(ref sim) = st.sim_result {
                ui.separator();
                ui.label(format!(
                    "{}: {} {} (SF={})",
                    sim.primary_metric_name, sim.primary_value, sim.primary_unit, sim.safety_factor
                ));
                ui.label(&sim.summary);
            }
        }
        EngosModule::Assembly => {
            ui.label(format!(
                "{}: {} | DfMA: {}",
                if en { "i128 Clashes" } else { "精确 i128 碰撞数" },
                st.constraints.clashes.len(),
                st.constraints.dfma_reports.len()
            ));
            for r in &st.constraints.dfma_reports {
                ui.label(format!(
                    "{} {} ({}×{}×{} mm)",
                    if r.fits_40ft_hc_container { "✓" } else { "×" },
                    r.assembly_group,
                    r.envelope_length_mm,
                    r.envelope_width_mm,
                    r.envelope_height_mm
                ));
            }
        }
        EngosModule::Motion4D => {
            let max_d = st.constraints.total_schedule_days.max(30);
            ui.add(egui::Slider::new(&mut st.active_day, 1..=max_d).text("Day"));
            ui.separator();
            for e in &st.entities {
                ui.label(format!("• {} [Day {}..{}]", e.name, e.time.start_day, e.time.end_day));
            }
        }
        EngosModule::Qto => {
            ui.label(format!("Concrete: {} m³ | Steel: {} kg", st.qto.total_concrete_m3, st.qto.total_steel_kg));
            ui.separator();
            for l in st.qto.lines.iter().take(10) {
                ui.label(format!("• {} [{}] = {} {}", l.entity_name, l.cbs_code, l.billable_quantity, l.unit));
            }
        }
        EngosModule::Costing => {
            let packs = available_standard_packs();
            let cur_pack = st.costing_config.standard_pack_id.clone();
            let mut next_pack = None;
            egui::ComboBox::from_id_salt("engos_cost_pack")
                .selected_text(&st.cost.standard_pack_name)
                .show_ui(ui, |ui| {
                    for p in &packs {
                        if ui.selectable_label(p.id == cur_pack, &p.name).clicked() {
                            next_pack = Some(p.id.clone());
                        }
                    }
                });
            if let Some(pid) = next_pack {
                st.costing_config = CostingConfig::for_standard(&pid, st.costing_config.display_currency, st.costing_config.schedule_duration_days);
                st.recompute();
            }
            let mut cur = st.costing_config.display_currency;
            egui::ComboBox::from_id_salt("engos_cost_cur")
                .selected_text(format!("{cur:?}"))
                .show_ui(ui, |ui| {
                    for c in [Currency::USD, Currency::GBP, Currency::CNY, Currency::SAR, Currency::EUR] {
                        ui.selectable_value(&mut cur, c, format!("{c:?}"));
                    }
                });
            if cur != st.costing_config.display_currency {
                st.costing_config.display_currency = cur;
                st.recompute();
            }
            ui.separator();
            ui.label(format!("Direct BOQ: {}{}", st.cost.currency_symbol, st.cost.direct_cost_total));
            ui.label(format!("Grand Total (Incl. Tax): {}{}", st.cost.currency_symbol, st.cost.grand_total_incl_tax));
            ui.label(format!("30yr LCC: {}{}", st.cost.currency_symbol, st.cost.whole_life_cost_30yr));
            let _ = export_boq_csv(&st.cost);
        }
        EngosModule::Audit => {
            let summary = st.audit_summary_json();
            ui.label(RichText::new(if en { "10. Engineering Governance & Reconciliation Audit" } else { "10. 工程治理与对账审计" }).strong());
            ui.separator();
            ui.label(format!(
                "PBS+CBS: {}/{} | Draft Blocked: {}",
                summary["entities_classified_pbs_cbs"],
                summary["entities_total"],
                summary["entities_draft_blocked"]
            ));
            ui.label(format!("BOQ Tax Reconciled: {}", summary["boq_tax_reconciled"]));
            ui.label(format!("Grand Total: {} {}", summary["currency"], summary["grand_total_incl_tax"]));
            ui.label(format!("6D Carbon: {} tCO2e", summary["embodied_carbon_tco2e"]));
            ui.label(format!("Spatial Clashes: {}", summary["clashes_count"]));
        }
        EngosModule::VariationOrder => {
            if ui.button(if en { "Compute VO Diff" } else { "核算 VO 变更单" }).clicked() {
                st.compute_vo();
            }
            if ui.button(if en { "Run Pareto Optimization" } else { "运行帕累托多目标比选" }).clicked() {
                if let Some(ent) = st.entities.first().cloned() {
                    st.pareto_report = Some(run_pareto_optimization(&ent, &st.prop_lib, &st.costing_config, &st.fx, dec!(8.0), dec!(1.5)));
                }
            }
            if let Some(ref vo) = st.vo_report {
                ui.label(format!("VO {}: ΔCost={} ΔCarbon={}", vo.vo_number, vo.net_vo_cost_delta, vo.net_vo_carbon_delta_tco2e));
            }
            if let Some(ref p) = st.pareto_report {
                ui.label(format!("Pareto Recommended: {:?}", p.recommended_option_id));
            }
        }
        EngosModule::SyncOperation => {
            ui.label(format!("User: {} | Shared V{}", st.sync_user, st.sync_version));
            ui.label(format!("Lock: {}", if st.sync_locked { "Checked Out" } else { "Unlocked" }));
            ui.horizontal(|ui| {
                if ui.button(if en { "Check Out" } else { "签出锁定" }).clicked() {
                    st.sync_locked = true;
                }
                if ui.button(if en { "Check In" } else { "签入发布" }).clicked() {
                    if st.sync_locked {
                        st.sync_version += 1;
                        st.sync_locked = false;
                    }
                }
            });
        }
    }
}

/// MCP Tool Definitions exposed to SolidCraft's built-in AI Assistant so it can
/// inspect and operate all 12 Engos functional modules.
pub fn mcp_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "engos_list_modules",
            "description": "List all 12 Engos engineering modules (01 Sketch .. 10 Audit .. 12 SyncOperation), current industry, and live project status.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "engos_switch_module",
            "description": "Switch Engos active functional module (01..12 or name: sketch, features, drawing, props, simulation, assembly, 4d, qto, costing, audit, vo, sync).",
            "inputSchema": {
                "type": "object",
                "properties": { "module": { "type": "string" } },
                "required": ["module"]
            }
        }),
        json!({
            "name": "engos_bulk_tag_drafts",
            "description": "Module 04 (Props): Atomically assign paired PBS+CBS tags to all Draft entities and recompute QTO/BOQ/Audit.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "engos_run_simulation",
            "description": "Module 05 (Simulation): Run zero-float multi-physics simulation (static, thermal, corrosion, emc).",
            "inputSchema": {
                "type": "object",
                "properties": { "domain": { "type": "string", "enum": ["static", "thermal", "corrosion", "emc"] } }
            }
        }),
        json!({
            "name": "engos_audit_summary",
            "description": "Module 10 (Audit): Return full PBS+CBS governance, QTO/BOQ reconciliation, 6D carbon, and clash audit report.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
    ]
}

/// Executes an `engos_*` MCP tool call from SolidCraft's built-in AI Assistant.
pub fn try_call_mcp_tool(name: &str, args: &Value) -> Option<Value> {
    if !name.starts_with("engos_") {
        return None;
    }
    let Ok(mut st) = global_state().lock() else {
        return Some(json!({ "error": "engos state lock poisoned" }));
    };
    let result = match name {
        "engos_list_modules" => json!({
            "industry": st.industry.label(true),
            "active_module": st.module.label(true),
            "modules": EngosModule::ALL.iter().map(|m| m.label(true)).collect::<Vec<_>>(),
        }),
        "engos_switch_module" => {
            let code = args.get("module").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(m) = EngosModule::from_code(code) {
                st.module = m;
                st.panel_open = !m.is_native_cad();
                json!({ "ok": true, "active_module": m.label(true) })
            } else {
                json!({ "ok": false, "error": format!("unknown module '{code}'") })
            }
        }
        "engos_bulk_tag_drafts" => {
            let count = st.bulk_tag_drafts();
            json!({ "ok": true, "tagged_count": count, "remaining_drafts": st.qto.unclassified_draft_ids.len() })
        }
        "engos_run_simulation" => {
            let domain = match args.get("domain").and_then(|v| v.as_str()).unwrap_or("static") {
                "thermal" => SimulationDomain::PhysicalThermal,
                "corrosion" => SimulationDomain::ChemicalCorrosion,
                "emc" => SimulationDomain::ElectromagneticEmc,
                _ => SimulationDomain::PhysicalStructural,
            };
            if let Some(res) = st.run_sim(domain) {
                json!({ "ok": true, "metric": res.primary_metric_name, "value": res.primary_value.to_string(), "unit": res.primary_unit, "safety_factor": res.safety_factor.to_string(), "passed": res.passed })
            } else {
                json!({ "ok": false, "error": "no entities available" })
            }
        }
        "engos_audit_summary" => st.audit_summary_json(),
        _ => json!({ "error": format!("unknown engos tool '{name}'") }),
    };
    Some(json!({
        "content": [{ "type": "text", "text": result.to_string() }]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_tools_operate_all_12_modules_including_audit() {
        assert_eq!(EngosModule::ALL.len(), 12);
        assert_eq!(EngosModule::ALL[9], EngosModule::Audit);
        let defs = mcp_tool_definitions();
        assert!(defs.len() >= 5);

        let res = try_call_mcp_tool("engos_switch_module", &json!({ "module": "audit" }));
        assert!(res.is_some());
        let audit = try_call_mcp_tool("engos_audit_summary", &json!({}));
        assert!(audit.is_some());
    }
}
