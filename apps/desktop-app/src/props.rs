use super::*;
use eng_props::{
    BatchAssignmentRule, CarbonProps, ChemicalProps, CostProps, ElectromagneticProps,
    PhysicalProps, PropertyProfile,
};
use rust_decimal::Decimal;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum PropDimTab {
    #[default]
    Overview,
    Physical,
    Chemical,
    Electromagnetic,
    Cost,
    Carbon,
    Custom,
    BatchRules,
}

impl PropDimTab {
    pub(super) const ALL: [PropDimTab; 8] = [
        PropDimTab::Overview,
        PropDimTab::Physical,
        PropDimTab::Chemical,
        PropDimTab::Electromagnetic,
        PropDimTab::Cost,
        PropDimTab::Carbon,
        PropDimTab::Custom,
        PropDimTab::BatchRules,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            PropDimTab::Overview => "总览",
            PropDimTab::Physical => "物理",
            PropDimTab::Chemical => "化学",
            PropDimTab::Electromagnetic => "电磁",
            PropDimTab::Cost => "价格",
            PropDimTab::Carbon => "6D碳",
            PropDimTab::Custom => "自定义",
            PropDimTab::BatchRules => "规则",
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct PropsState {
    pub(super) active_tab: PropDimTab,
    pub(super) loaded_profile_id: Option<String>,
    pub(super) riba_stage: RibaStage,
    // Editable material drafts (zero-float string buffers parsed to Decimal)
    pub(super) mat_name: String,
    pub(super) mat_category: String,
    // Physical
    pub(super) density: String,
    pub(super) youngs: String,
    pub(super) poisson: String,
    pub(super) yield_str: String,
    pub(super) thermal_k: String,
    pub(super) specific_heat: String,
    pub(super) thermal_exp: String,
    // Chemical
    pub(super) composition: String,
    pub(super) corrosion_class: String,
    pub(super) ph_min: String,
    pub(super) ph_max: String,
    pub(super) corrosion_rate: String,
    pub(super) fire_rating: String,
    // Electromagnetic
    pub(super) elec_cond: String,
    pub(super) rel_perm: String,
    pub(super) rel_permit: String,
    pub(super) loss_tan: String,
    pub(super) shielding_db: String,
    // Cost
    pub(super) cost_unit: String,
    pub(super) labor_rate: String,
    pub(super) material_rate: String,
    pub(super) plant_rate: String,
    pub(super) subcontract_rate: String,
    pub(super) wastage_pct: String,
    // Carbon
    pub(super) embodied_carbon: String,
    pub(super) design_life: String,
    pub(super) annual_maint_pct: String,
    // Custom key-value drafts
    pub(super) new_custom_key: String,
    pub(super) new_custom_val: String,
    // New material clone name
    pub(super) new_mat_name: String,
    // New batch rule drafts
    pub(super) new_rule_name: String,
    pub(super) new_rule_cat: String,
    pub(super) new_rule_uniclass: String,
    pub(super) new_rule_cbs: String,
    pub(super) new_rule_prop_id: String,
}

impl Default for PropsState {
    fn default() -> Self {
        Self {
            active_tab: PropDimTab::Overview,
            loaded_profile_id: None,
            riba_stage: RibaStage::S4TechnicalDesign,
            mat_name: String::new(),
            mat_category: String::new(),
            density: "7850".into(),
            youngs: "210000".into(),
            poisson: "0.30".into(),
            yield_str: "355".into(),
            thermal_k: "50.0".into(),
            specific_heat: "490".into(),
            thermal_exp: "12.0".into(),
            composition: String::new(),
            corrosion_class: "C4".into(),
            ph_min: "5.5".into(),
            ph_max: "11.5".into(),
            corrosion_rate: "0.02".into(),
            fire_rating: "A1 Non-Combustible".into(),
            elec_cond: "6000000".into(),
            rel_perm: "100".into(),
            rel_permit: "1.0".into(),
            loss_tan: "0.001".into(),
            shielding_db: "65".into(),
            cost_unit: "kg".into(),
            labor_rate: "1.50".into(),
            material_rate: "2.20".into(),
            plant_rate: "0.40".into(),
            subcontract_rate: "0.30".into(),
            wastage_pct: "5.0".into(),
            embodied_carbon: "1.55".into(),
            design_life: "50".into(),
            annual_maint_pct: "1.2".into(),
            new_custom_key: "供应商".into(),
            new_custom_val: "EngCraft Certified".into(),
            new_mat_name: String::new(),
            new_rule_name: "新建批量材料规则".into(),
            new_rule_cat: String::new(),
            new_rule_uniclass: "Ss_".into(),
            new_rule_cbs: String::new(),
            new_rule_prop_id: "mat-steel-s355".into(),
        }
    }
}

impl PropsState {
    pub(super) fn load_from_profile(&mut self, prof: &PropertyProfile) {
        self.loaded_profile_id = Some(prof.id.clone());
        self.mat_name = prof.name.clone();
        self.mat_category = prof.category.clone();
        self.density = prof.physical.density_kg_m3.to_string();
        self.youngs = prof.physical.youngs_modulus_mpa.to_string();
        self.poisson = prof.physical.poisson_ratio.to_string();
        self.yield_str = prof.physical.yield_strength_mpa.to_string();
        self.thermal_k = prof.physical.thermal_conductivity_w_mk.to_string();
        self.specific_heat = prof.physical.specific_heat_j_kgk.to_string();
        self.thermal_exp = prof.physical.thermal_expansion_1e6_k.to_string();
        self.composition = prof.chemical.composition.clone();
        self.corrosion_class = prof.chemical.iso12944_corrosion_class.clone();
        self.ph_min = prof.chemical.ph_min.to_string();
        self.ph_max = prof.chemical.ph_max.to_string();
        self.corrosion_rate = prof.chemical.corrosion_rate_mm_yr.to_string();
        self.fire_rating = prof.chemical.fire_rating.clone();
        self.elec_cond = prof.electromagnetic.electrical_conductivity_s_m.to_string();
        self.rel_perm = prof.electromagnetic.relative_permeability.to_string();
        self.rel_permit = prof.electromagnetic.relative_permittivity.to_string();
        self.loss_tan = prof.electromagnetic.loss_tangent.to_string();
        self.shielding_db = prof.electromagnetic.shielding_effectiveness_db.to_string();
        self.cost_unit = prof.cost.unit.clone();
        self.labor_rate = prof.cost.labor_rate.to_string();
        self.material_rate = prof.cost.material_rate.to_string();
        self.plant_rate = prof.cost.plant_rate.to_string();
        self.subcontract_rate = prof.cost.subcontract_rate.to_string();
        self.wastage_pct = prof.cost.wastage_pct.to_string();
        self.embodied_carbon = prof.carbon.embodied_carbon_kgco2e_per_unit.to_string();
        self.design_life = prof.carbon.design_life_years.to_string();
        self.annual_maint_pct = prof.carbon.annual_maintenance_pct.to_string();
    }

    fn parse_dec(label: &str, raw: &str) -> Result<Decimal, String> {
        Decimal::from_str(raw.trim()).map_err(|_| format!("{label} 必须为精确十进制数字: '{raw}'"))
    }

    pub(super) fn build_profile(&self, base: &PropertyProfile) -> Result<PropertyProfile, String> {
        let design_life: u32 = self
            .design_life
            .trim()
            .parse()
            .map_err(|_| format!("设计寿命必须为正整数: '{}'", self.design_life))?;
        let profile = PropertyProfile {
            id: base.id.clone(),
            name: if self.mat_name.trim().is_empty() {
                base.name.clone()
            } else {
                self.mat_name.trim().to_string()
            },
            category: if self.mat_category.trim().is_empty() {
                base.category.clone()
            } else {
                self.mat_category.trim().to_string()
            },
            physical: PhysicalProps {
                density_kg_m3: Self::parse_dec("密度 ρ", &self.density)?,
                youngs_modulus_mpa: Self::parse_dec("弹性模量 E", &self.youngs)?,
                poisson_ratio: Self::parse_dec("泊松比 ν", &self.poisson)?,
                yield_strength_mpa: Self::parse_dec("屈服强度 fy", &self.yield_str)?,
                thermal_conductivity_w_mk: Self::parse_dec("导热率 k", &self.thermal_k)?,
                specific_heat_j_kgk: Self::parse_dec("比热容 c", &self.specific_heat)?,
                thermal_expansion_1e6_k: Self::parse_dec("线膨胀系数 α", &self.thermal_exp)?,
            },
            chemical: ChemicalProps {
                composition: self.composition.trim().to_string(),
                iso12944_corrosion_class: self.corrosion_class.trim().to_string(),
                ph_min: Self::parse_dec("pH 下限", &self.ph_min)?,
                ph_max: Self::parse_dec("pH 上限", &self.ph_max)?,
                corrosion_rate_mm_yr: Self::parse_dec("年腐蚀速率", &self.corrosion_rate)?,
                fire_rating: self.fire_rating.trim().to_string(),
            },
            electromagnetic: ElectromagneticProps {
                electrical_conductivity_s_m: Self::parse_dec("电导率 σ", &self.elec_cond)?,
                relative_permeability: Self::parse_dec("相对磁导率 μr", &self.rel_perm)?,
                relative_permittivity: Self::parse_dec("相对介电常数 εr", &self.rel_permit)?,
                loss_tangent: Self::parse_dec("损耗角正切", &self.loss_tan)?,
                shielding_effectiveness_db: Self::parse_dec("EMC 屏蔽效能", &self.shielding_db)?,
            },
            cost: CostProps {
                unit: self.cost_unit.trim().to_string(),
                currency: base.cost.currency,
                labor_rate: Self::parse_dec("人工单价", &self.labor_rate)?,
                material_rate: Self::parse_dec("材料单价", &self.material_rate)?,
                plant_rate: Self::parse_dec("机械单价", &self.plant_rate)?,
                subcontract_rate: Self::parse_dec("分包单价", &self.subcontract_rate)?,
                wastage_pct: Self::parse_dec("损耗率 %", &self.wastage_pct)?,
            },
            carbon: CarbonProps {
                embodied_carbon_kgco2e_per_unit: Self::parse_dec(
                    "隐含碳因子",
                    &self.embodied_carbon,
                )?,
                design_life_years: design_life,
                annual_maintenance_pct: Self::parse_dec("年维护费率 %", &self.annual_maint_pct)?,
            },
            custom: base.custom.clone(),
        };
        let p = &profile.physical;
        let c = &profile.cost;
        let chem = &profile.chemical;
        if p.density_kg_m3 <= dec!(0)
            || p.youngs_modulus_mpa < dec!(0)
            || p.poisson_ratio <= dec!(-1)
            || p.poisson_ratio >= dec!(0.5)
            || p.yield_strength_mpa < dec!(0)
            || p.thermal_conductivity_w_mk < dec!(0)
            || p.specific_heat_j_kgk < dec!(0)
        {
            return Err(
                "密度须为正，泊松比须在 (-1, 0.5) 内，模量、强度、导热率和比热不得为负".into(),
            );
        }
        if chem.ph_min < dec!(0)
            || chem.ph_max > dec!(14)
            || chem.ph_min > chem.ph_max
            || chem.corrosion_rate_mm_yr < dec!(0)
        {
            return Err("请检查 pH 上下限（0–14）及非负腐蚀速率".into());
        }
        if design_life == 0
            || c.unit.is_empty()
            || [
                c.labor_rate,
                c.material_rate,
                c.plant_rate,
                c.subcontract_rate,
                c.wastage_pct,
                profile.carbon.annual_maintenance_pct,
                profile.electromagnetic.electrical_conductivity_s_m,
            ]
            .iter()
            .any(|v| *v < Decimal::ZERO)
        {
            return Err("请填写计价单位和正设计寿命，单价、费率和电导率不得为负".into());
        }
        Ok(profile)
    }
}

impl EngCraftDesktopApp {
    pub(super) fn props_sync_selected_profile(&mut self) {
        let pid = self
            .selected_id
            .and_then(|id| self.doc.entities.iter().find(|e| e.id == id))
            .and_then(|e| e.property_id.clone());
        if pid != self.props_state.loaded_profile_id {
            if let Some(ref p) = pid {
                if let Some(prof) = self.doc.property_library.get(p).cloned() {
                    self.props_state.load_from_profile(&prof);
                } else {
                    self.props_state.loaded_profile_id = None;
                }
            } else {
                self.props_state.loaded_profile_id = None;
            }
        }
    }

    pub(super) fn props_bulk_tag_drafts(&mut self) -> usize {
        let tpls = default_paired_templates();
        let Some(t) = self
            .selected_tpl_idx
            .and_then(|i| tpls.get(i))
            .or_else(|| tpls.first())
        else {
            return 0;
        };
        let project_code = self.doc.project_code.clone();
        let std_id = self.doc.costing_config.standard_pack_id.clone();
        let stage = self.props_state.riba_stage;
        let mut seq = self
            .doc
            .entities
            .iter()
            .filter_map(|e| e.classification.pbs().map(|p| p.sequence))
            .max()
            .unwrap_or(0);
        let mut n = 0usize;
        for e in &mut self.doc.entities {
            if e.locked_by.is_none() && matches!(e.classification, TagClassification::Draft) {
                let Some(next) = seq.checked_add(1) else {
                    break;
                };
                seq = next;
                let pbs = PbsTag::new(
                    &project_code,
                    stage,
                    &e.storey,
                    &t.uniclass_code,
                    &t.role,
                    seq,
                    &e.name,
                );
                let cbs = CbsTag::new(
                    &std_id,
                    &t.cbs_code,
                    &t.nrm_work_section,
                    &t.boq_description,
                    &t.unit,
                    t.composite_recipe.as_deref(),
                );
                if let (Ok(p), Ok(c)) = (pbs, cbs) {
                    if let Ok(cls) = TagClassification::try_from_pair(Some(p), Some(c)) {
                        e.classification = cls;
                        n += 1;
                    }
                }
            }
        }
        if n > 0 {
            self.recompute_all();
        }
        n
    }

    pub(super) fn props_select_next_draft(&mut self) -> bool {
        let items = &self.doc.entities;
        let start = items
            .iter()
            .position(|e| Some(e.id) == self.selected_id)
            .map_or(0, |i| i + 1);
        if let Some(ent) = items[start..]
            .iter()
            .chain(&items[..start])
            .find(|e| matches!(e.classification, TagClassification::Draft))
        {
            self.selected_id = Some(ent.id);
            let name = ent.name.clone();
            self.props_sync_selected_profile();
            self.notify(format!("已定位待赋码草稿构件: {name}"), false);
            true
        } else {
            self.notify("全部构件均已完成 PBS+CBS 原子成对赋码", false);
            false
        }
    }

    pub(super) fn props_apply_material_edits(&mut self) -> Result<String, String> {
        let Some(pid) = self.props_state.loaded_profile_id.clone() else {
            return Err("当前构件尚未分配材料属性包".into());
        };
        let Some(base) = self.doc.property_library.get(&pid).cloned() else {
            return Err(format!("属性库中未找到材料 {pid}"));
        };
        let updated = self.props_state.build_profile(&base)?;
        if base == updated {
            return Ok("材料参数未改变".into());
        }
        if self
            .doc
            .entities
            .iter()
            .any(|e| e.property_id.as_ref() == Some(&pid) && e.locked_by.is_some())
        {
            return Err("共享材料关联锁定构件，请为当前未锁定构件克隆材料".into());
        }
        let name = updated.name.clone();
        self.doc
            .property_library
            .profiles
            .insert(pid.clone(), updated);
        self.recompute_all();
        Ok(format!(
            "已更新六维材料属性 [{name}] 并同步重算 QTO/造价/碳排"
        ))
    }

    pub(super) fn props_clone_as_custom_material(
        &mut self,
        custom_name: &str,
    ) -> Result<String, String> {
        let trimmed = custom_name.trim();
        if trimmed.is_empty() {
            return Err("请输入新自定义材料名称".into());
        }
        let base = self
            .props_state
            .loaded_profile_id
            .as_deref()
            .and_then(|pid| self.doc.property_library.get(pid))
            .or_else(|| self.doc.property_library.profiles.values().next())
            .cloned()
            .ok_or_else(|| "属性库为空，无法克隆".to_string())?;
        let selected = self
            .doc
            .entities
            .iter()
            .find(|e| Some(e.id) == self.selected_id)
            .ok_or("请先选择构件")?;
        if selected.locked_by.is_some() {
            return Err("当前构件已锁定".into());
        }
        let mut prof = self.props_state.build_profile(&base)?;
        let new_id = format!("mat-custom-{}", Uuid::new_v4());
        prof.id = new_id.clone();
        prof.name = trimmed.to_string();
        self.doc
            .property_library
            .profiles
            .insert(new_id.clone(), prof.clone());
        if let Some(sel_id) = self.selected_id {
            if let Some(ent) = self.doc.entities.iter_mut().find(|e| e.id == sel_id) {
                ent.property_id = Some(new_id.clone());
            }
        }
        self.props_state.load_from_profile(&prof);
        self.recompute_all();
        Ok(format!(
            "已新建自定义材料 [{trimmed}] ({new_id}) 并赋予当前构件"
        ))
    }

    pub(super) fn props_ribbon(&mut self, ui: &mut Ui) {
        let demo_fly = self.demo_flyout_id.clone();
        let is_demo = |id: &str| demo_fly.as_deref() == Some(id);

        sw_ribbon_flyout_btn(
            ui,
            "fly_prop_tag",
            SwIcon::DualTags,
            "成对赋码",
            self.active_command == ActiveCommand::EditDualTags,
            is_demo("prop_tag"),
            |ui| {
                ui.label(
                    RichText::new("PBS+CBS 原子双标签治理")
                        .strong()
                        .size(11.0)
                        .color(SW_BLUE),
                );
                ui.separator();
                if ui.button("按当前选中模板成对赋码").clicked() {
                    self.assign_selected_template();
                }
                if ui.button("定位下一个待赋码草稿构件").clicked() {
                    self.props_select_next_draft();
                }
                if ui.button("一键全量补齐草稿 PBS+CBS").clicked() {
                    let n = self.props_bulk_tag_drafts();
                    self.notify(format!("已批量成对赋码 {n} 个草稿构件"), false);
                }
            },
        );
        if sw_ribbon_btn(ui, SwIcon::ClearX, "清空Draft", false).clicked() {
            if let Some(id) = self.selected_id {
                if let Some(e) = self.doc.entities.iter_mut().find(|e| e.id == id) {
                    if e.locked_by.is_some() {
                        self.notify("构件已锁定", true);
                        return;
                    }
                    if matches!(e.classification, TagClassification::Draft) {
                        self.notify("构件已经是草稿", false);
                        return;
                    }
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
        if sw_ribbon_btn(
            ui,
            SwIcon::RuleBolt,
            "规则批配",
            self.props_state.active_tab == PropDimTab::BatchRules,
        )
        .clicked()
        {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.props_state.active_tab = PropDimTab::BatchRules;
            self.preview_rules();
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::FeaStress,
            "物理属性",
            self.props_state.active_tab == PropDimTab::Physical,
        )
        .clicked()
        {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.props_state.active_tab = PropDimTab::Physical;
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::FeaChem,
            "化学属性",
            self.props_state.active_tab == PropDimTab::Chemical,
        )
        .clicked()
        {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.props_state.active_tab = PropDimTab::Chemical;
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::FeaEmc,
            "电磁属性",
            self.props_state.active_tab == PropDimTab::Electromagnetic,
        )
        .clicked()
        {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.props_state.active_tab = PropDimTab::Electromagnetic;
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::CurrencyFx,
            "价格属性",
            self.props_state.active_tab == PropDimTab::Cost,
        )
        .clicked()
        {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.props_state.active_tab = PropDimTab::Cost;
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::CarbonLeaf,
            "6D碳排",
            self.props_state.active_tab == PropDimTab::Carbon,
        )
        .clicked()
        {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.props_state.active_tab = PropDimTab::Carbon;
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::NoteAnnotation,
            "自定义属性",
            self.props_state.active_tab == PropDimTab::Custom,
        )
        .clicked()
        {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.props_state.active_tab = PropDimTab::Custom;
        }
        ui.separator();
        if sw_ribbon_btn(
            ui,
            SwIcon::DesignLibraryBooks,
            "内置属性库",
            self.task_tab == TaskTab::Library,
        )
        .clicked()
        {
            self.task_tab = TaskTab::Library;
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::BeachBallAppearance,
            "外观显示",
            self.left_tab == LeftTab::DisplayMgr,
        )
        .clicked()
        {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::DisplayMgr;
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::ParetoChart,
            "材料比选",
            self.task_tab == TaskTab::Pareto,
        )
        .clicked()
        {
            if let Some(id) = self.selected_id {
                self.run_pareto_for_entity(id);
            }
        }
    }

    pub(super) fn props_dimension_editor(&mut self, ui: &mut Ui) {
        self.props_sync_selected_profile();

        // Compact 6D dimension tab strip (SOLIDWORKS / SolidCraft PropertyManager style)
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
            for tab in PropDimTab::ALL {
                let active = self.props_state.active_tab == tab;
                let text = RichText::new(tab.label()).size(10.5).color(if active {
                    Color32::WHITE
                } else {
                    SW_TEXT
                });
                let btn = egui::Button::new(text)
                    .fill(if active {
                        SW_BLUE
                    } else {
                        Color32::from_rgb(236, 240, 246)
                    })
                    .rounding(Rounding::same(3.0))
                    .min_size(Vec2::new(30.0, 20.0));
                if ui.add(btn).clicked() {
                    self.props_state.active_tab = tab;
                }
            }
        });
        ui.add_space(4.0);

        // Governance progress summary banner
        let total = self.doc.entities.len();
        let drafts = self.qto.unclassified_draft_ids.len();
        let classified = total.saturating_sub(drafts);
        Frame::none()
            .fill(if drafts == 0 {
                Color32::from_rgb(220, 242, 232)
            } else {
                Color32::from_rgb(254, 243, 215)
            })
            .rounding(Rounding::same(3.0))
            .inner_margin(Margin::symmetric(6.0, 4.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("双标签治理: {classified}/{total} 已赋码"))
                            .size(10.5)
                            .strong()
                            .color(if drafts == 0 {
                                SW_OK
                            } else {
                                Color32::from_rgb(146, 64, 14)
                            }),
                    );
                    if drafts > 0 {
                        if ui.small_button("定位草稿").clicked() {
                            self.props_select_next_draft();
                        }
                    }
                });
            });
        ui.add_space(4.0);

        match self.props_state.active_tab {
            PropDimTab::Overview => {}
            PropDimTab::Physical => {
                Self::group_box(ui, "1D 物理力学与热工属性 (Exact Decimal)", |ui| {
                    Self::prop_row(ui, "密度 ρ (kg/m³):", &mut self.props_state.density);
                    Self::prop_row(ui, "弹性模量 E (MPa):", &mut self.props_state.youngs);
                    Self::prop_row(ui, "泊松比 ν:", &mut self.props_state.poisson);
                    Self::prop_row(ui, "屈服强度 fy (MPa):", &mut self.props_state.yield_str);
                    Self::prop_row(ui, "导热率 k (W/m·K):", &mut self.props_state.thermal_k);
                    Self::prop_row(
                        ui,
                        "比热容 c (J/kg·K):",
                        &mut self.props_state.specific_heat,
                    );
                    Self::prop_row(ui, "线膨胀 α (1e-6/K):", &mut self.props_state.thermal_exp);
                    self.props_apply_bar(ui);
                });
            }
            PropDimTab::Chemical => {
                Self::group_box(ui, "2D 化学成分与防腐防火 (ISO 12944)", |ui| {
                    Self::prop_row(ui, "化学成分:", &mut self.props_state.composition);
                    Self::prop_row(
                        ui,
                        "防腐等级 (C1-CX):",
                        &mut self.props_state.corrosion_class,
                    );
                    Self::prop_row(ui, "pH 耐受下限:", &mut self.props_state.ph_min);
                    Self::prop_row(ui, "pH 耐受上限:", &mut self.props_state.ph_max);
                    Self::prop_row(
                        ui,
                        "腐蚀速率 (mm/yr):",
                        &mut self.props_state.corrosion_rate,
                    );
                    Self::prop_row(ui, "防火等级:", &mut self.props_state.fire_rating);
                    self.props_apply_bar(ui);
                });
            }
            PropDimTab::Electromagnetic => {
                Self::group_box(ui, "3D 电磁与 EMC 屏蔽属性", |ui| {
                    Self::prop_row(ui, "电导率 σ (S/m):", &mut self.props_state.elec_cond);
                    Self::prop_row(ui, "相对磁导率 μr:", &mut self.props_state.rel_perm);
                    Self::prop_row(ui, "相对介电常数 εr:", &mut self.props_state.rel_permit);
                    Self::prop_row(ui, "损耗角正切 tanδ:", &mut self.props_state.loss_tan);
                    Self::prop_row(ui, "EMC 屏蔽 SE (dB):", &mut self.props_state.shielding_db);
                    self.props_apply_bar(ui);
                });
            }
            PropDimTab::Cost => {
                Self::group_box(ui, "4D/5D 综合单价与损耗率 (Decimal)", |ui| {
                    Self::prop_row(ui, "计价单位:", &mut self.props_state.cost_unit);
                    Self::prop_row(ui, "人工单价:", &mut self.props_state.labor_rate);
                    Self::prop_row(ui, "材料单价:", &mut self.props_state.material_rate);
                    Self::prop_row(ui, "机械单价:", &mut self.props_state.plant_rate);
                    Self::prop_row(ui, "分包单价:", &mut self.props_state.subcontract_rate);
                    Self::prop_row(ui, "材料损耗率 (%):", &mut self.props_state.wastage_pct);
                    if let Some(ref pid) = self.props_state.loaded_profile_id {
                        if let Some(p) = self.doc.property_library.get(pid) {
                            ui.label(
                                RichText::new(format!(
                                    "当前综合单价: {} {}/{}",
                                    p.cost.composite_unit_rate(),
                                    p.cost.currency.symbol(),
                                    p.cost.unit
                                ))
                                .monospace()
                                .size(10.5)
                                .color(SW_BLUE),
                            );
                        }
                    }
                    self.props_apply_bar(ui);
                });
            }
            PropDimTab::Carbon => {
                Self::group_box(
                    ui,
                    "6D 隐含碳因子与全生命周期 (WLCA/NRM3)",
                    |ui| {
                        Self::prop_row(
                            ui,
                            "隐含碳 (kgCO2e/单位):",
                            &mut self.props_state.embodied_carbon,
                        );
                        Self::prop_row(ui, "设计寿命 (年):", &mut self.props_state.design_life);
                        Self::prop_row(
                            ui,
                            "年运维费率 (%):",
                            &mut self.props_state.annual_maint_pct,
                        );
                        ui.label(
                            RichText::new(format!(
                                "全项目隐含碳总计: {} tCO2e",
                                self.cost.total_embodied_carbon_tco2e
                            ))
                            .monospace()
                            .size(10.5)
                            .color(SW_OK),
                        );
                        self.props_apply_bar(ui);
                    },
                );
            }
            PropDimTab::Custom => {
                Self::group_box(ui, "自定义扩展属性 & 克隆自定义材料", |ui| {
                    if let Some(pid) = self.props_state.loaded_profile_id.clone() {
                        let blocked =
                            self.doc.entities.iter().any(|e| {
                                e.locked_by.is_some() && e.property_id.as_ref() == Some(&pid)
                            });
                        if blocked {
                            ui.label("材料关联锁定构件，禁止变更共享属性");
                        }
                        let pairs: Vec<(String, String)> = self
                            .doc
                            .property_library
                            .get(&pid)
                            .map(|p| {
                                p.custom
                                    .iter()
                                    .map(|(k, v)| (k.clone(), v.clone()))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let mut remove_key: Option<String> = None;
                        if pairs.is_empty() {
                            ui.label(RichText::new("暂无自定义键值对").size(10.5).color(SW_MUTED));
                        } else {
                            for (k, v) in &pairs {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{k}: {v}")).monospace().size(10.5),
                                    );
                                    if ui.add_enabled(!blocked, egui::Button::new("×")).clicked() {
                                        remove_key = Some(k.clone());
                                    }
                                });
                            }
                        }
                        if let Some(k) = remove_key {
                            if let Some(prof) = self.doc.property_library.profiles.get_mut(&pid) {
                                prof.custom.remove(&k);
                                self.recompute_all();
                                self.notify(format!("已删除自定义属性 {k}"), false);
                            }
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.props_state.new_custom_key)
                                    .desired_width(75.0)
                                    .hint_text("键"),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.props_state.new_custom_val)
                                    .desired_width(110.0)
                                    .hint_text("值"),
                            );
                            if ui
                                .add_enabled(!blocked, egui::Button::new("+ 添加"))
                                .clicked()
                            {
                                let k = self.props_state.new_custom_key.trim().to_string();
                                let v = self.props_state.new_custom_val.trim().to_string();
                                if !k.is_empty() {
                                    if let Some(prof) =
                                        self.doc.property_library.profiles.get_mut(&pid)
                                    {
                                        prof.custom.insert(k.clone(), v);
                                        self.recompute_all();
                                        self.notify(format!("已添加自定义属性 {k}"), false);
                                    }
                                }
                            }
                        });
                    }
                    ui.separator();
                    ui.label(RichText::new("克隆当前参数为新材料:").size(10.5).strong());
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.props_state.new_mat_name)
                                .desired_width(155.0)
                                .hint_text("如 C50 高强混凝土"),
                        );
                        if ui.small_button("新建材料").clicked() {
                            let name = self.props_state.new_mat_name.clone();
                            match self.props_clone_as_custom_material(&name) {
                                Ok(msg) => {
                                    self.props_state.new_mat_name.clear();
                                    self.notify(msg, false);
                                }
                                Err(err) => self.notify(err, true),
                            }
                        }
                    });
                });
            }
            PropDimTab::BatchRules => {
                Self::group_box(ui, "树联动规则批配引擎 (Batch Rules)", |ui| {
                    ui.label("从上到下优先匹配，空条件匹配全部");
                    let mut move_up = None;
                    let mut changed = false;
                    for (i, rule) in self.doc.property_library.rules.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            changed |= ui.checkbox(&mut rule.enabled, "").changed();
                            if i > 0 && ui.small_button("↑").on_hover_text("提高优先级").clicked()
                            {
                                move_up = Some(i)
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{} → {}",
                                    rule.name, rule.assign_property_id
                                ))
                                .size(10.5),
                            );
                        });
                    }
                    ui.separator();
                    if let Some(i) = move_up {
                        self.doc.property_library.rules.swap(i - 1, i);
                        changed = true;
                    }
                    if changed {
                        self.recompute_all();
                    }
                    Self::prop_row(ui, "类别:", &mut self.props_state.new_rule_cat);
                    Self::prop_row(ui, "CBS 前缀:", &mut self.props_state.new_rule_cbs);
                    Self::prop_row(ui, "规则名:", &mut self.props_state.new_rule_name);
                    Self::prop_row(
                        ui,
                        "Uniclass 前缀:",
                        &mut self.props_state.new_rule_uniclass,
                    );
                    Self::prop_row(ui, "目标材料 ID:", &mut self.props_state.new_rule_prop_id);
                    ui.horizontal(|ui| {
                        if ui.small_button("+ 添加规则").clicked() {
                            let id = format!(
                                "rule-custom-{}",
                                self.doc.property_library.rules.len() + 1
                            );
                            let rule = BatchAssignmentRule {
                                id,
                                name: self.props_state.new_rule_name.trim().to_string(),
                                match_category: if self.props_state.new_rule_cat.trim().is_empty() {
                                    None
                                } else {
                                    Some(self.props_state.new_rule_cat.trim().to_string())
                                },
                                match_uniclass_prefix: if self
                                    .props_state
                                    .new_rule_uniclass
                                    .trim()
                                    .is_empty()
                                {
                                    None
                                } else {
                                    Some(self.props_state.new_rule_uniclass.trim().to_string())
                                },
                                match_cbs_prefix: if self.props_state.new_rule_cbs.trim().is_empty()
                                {
                                    None
                                } else {
                                    Some(self.props_state.new_rule_cbs.trim().to_string())
                                },
                                assign_property_id: self
                                    .props_state
                                    .new_rule_prop_id
                                    .trim()
                                    .to_string(),
                                enabled: true,
                            };
                            if rule.name.is_empty()
                                || self
                                    .doc
                                    .property_library
                                    .get(&rule.assign_property_id)
                                    .is_none()
                            {
                                self.notify("规则名不能为空，目标材料须存在", true);
                                return;
                            }
                            self.doc.property_library.rules.push(rule);
                            self.recompute_all();
                            self.notify("已新增批量配属规则", false);
                        }
                        if ui.small_button("预览批配").clicked() {
                            self.preview_rules();
                        }
                    });
                });
            }
        }
    }

    fn prop_row(ui: &mut Ui, label: &str, buf: &mut String) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(10.5));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(buf).desired_width(110.0));
            });
        });
    }

    fn props_apply_bar(&mut self, ui: &mut Ui) {
        if let Some(pid) = &self.props_state.loaded_profile_id {
            let count = self
                .doc
                .entities
                .iter()
                .filter(|e| e.property_id.as_ref() == Some(pid))
                .count();
            ui.label(format!(
                "共享修改影响 {count} 个构件。仅改当前构件请使用克隆。"
            ));
        }
        ui.horizontal(|ui| {
            if ui
                .button(RichText::new("✓ 应用六维属性修改").color(SW_OK).strong())
                .clicked()
            {
                match self.props_apply_material_edits() {
                    Ok(msg) => self.notify(msg, false),
                    Err(err) => self.notify(err, true),
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn props_state_parses_and_updates_six_dim_profile() {
        let lib = eng_props::PropertyLibrary::default();
        let base = lib.get("mat-steel-s355").expect("default steel profile");
        let mut st = PropsState::default();
        st.load_from_profile(base);
        st.density = "7900".into();
        st.material_rate = "3.50".into();
        st.embodied_carbon = "1.80".into();
        st.shielding_db = "72".into();

        let updated = st.build_profile(base).expect("valid decimal edits");
        assert_eq!(updated.physical.density_kg_m3, dec!(7900));
        assert_eq!(updated.cost.material_rate, dec!(3.50));
        assert_eq!(updated.carbon.embodied_carbon_kgco2e_per_unit, dec!(1.80));
        assert_eq!(updated.electromagnetic.shielding_effectiveness_db, dec!(72));
    }

    #[test]
    fn props_state_rejects_invalid_decimal_input() {
        let lib = eng_props::PropertyLibrary::default();
        let base = lib.get("mat-steel-s355").expect("default steel profile");
        let mut st = PropsState::default();
        st.load_from_profile(base);
        st.density = "not-a-number".into();
        assert!(st.build_profile(base).is_err());
    }
}

#[test]
fn bulk_codes_follow_largest_existing_sequence() {
    let mut a = EngCraftDesktopApp::initial();
    let tagged = a
        .doc
        .entities
        .iter_mut()
        .find(|e| e.classification.pbs().is_some())
        .unwrap();
    if let TagClassification::Classified { pbs, .. } = &mut tagged.classification {
        pbs.sequence = 80000;
    }
    let id = tagged.id;
    let other = a.doc.entities.iter_mut().find(|e| e.id != id).unwrap();
    other.classification = TagClassification::Draft;
    let other_id = other.id;
    assert!(a.props_bulk_tag_drafts() > 0);
    assert!(
        a.doc
            .entities
            .iter()
            .find(|e| e.id == other_id)
            .unwrap()
            .classification
            .pbs()
            .unwrap()
            .sequence
            > 80000
    );
}

#[derive(PartialEq)]
pub(super) struct Plan {
    revision: u32,
    changes: Vec<(Uuid, String)>,
    rows: Vec<String>,
    locked: usize,
    conflicts: usize,
    missing: usize,
    projected: Option<(Decimal, Decimal, Decimal)>,
}
impl EngCraftDesktopApp {
    fn rule_plan(&self) -> Plan {
        let mut plan = Plan {
            revision: self.doc.revision,
            changes: vec![],
            rows: vec![],
            locked: 0,
            conflicts: 0,
            missing: 0,
            projected: None,
        };
        for e in &self.doc.entities {
            let mut matches = self.doc.property_library.rules.iter().filter(|r| {
                r.enabled
                    && r.match_category
                        .as_ref()
                        .is_none_or(|v| v == e.category.as_str())
                    && r.match_uniclass_prefix.as_ref().is_none_or(|v| {
                        e.classification
                            .pbs()
                            .is_some_and(|p| p.uniclass_code.starts_with(v))
                    })
                    && r.match_cbs_prefix.as_ref().is_none_or(|v| {
                        e.classification
                            .cbs()
                            .is_some_and(|p| p.cbs_code.starts_with(v))
                    })
            });
            let Some(rule) = matches.next() else { continue };
            let pid = &rule.assign_property_id;
            let conflict = matches.any(|r| r.assign_property_id != *pid);
            if conflict {
                plan.conflicts += 1
            }
            let status = if e.locked_by.is_some() {
                plan.locked += 1;
                "锁定跳过"
            } else if self.doc.property_library.get(pid).is_none() {
                plan.missing += 1;
                "材料不存在"
            } else if e.property_id.as_ref() == Some(pid) {
                "不变"
            } else {
                plan.changes.push((e.id, pid.clone()));
                "待更新"
            };
            plan.rows.push(format!(
                "{} · {} → {} · {} · {}{}",
                e.name,
                e.property_id.as_deref().unwrap_or("未分配"),
                pid,
                rule.name,
                status,
                if conflict {
                    "（冲突，采用首条）"
                } else {
                    ""
                }
            ));
        }
        if plan.missing == 0 && !plan.changes.is_empty() {
            let changes: BTreeMap<_, _> = plan.changes.iter().cloned().collect();
            let mut entities = self.doc.entities.clone();
            for e in &mut entities {
                if let Some(pid) = changes.get(&e.id) {
                    e.property_id = Some(pid.clone());
                }
            }
            let q = run_qto(&entities, &self.doc.property_library);
            let cost = evaluate_costing(
                &q,
                &self.doc.property_library,
                &self.doc.costing_config,
                &self.fx,
            );
            plan.projected = Some((
                q.total_mass_kg,
                cost.grand_total_incl_tax,
                cost.total_embodied_carbon_tco2e,
            ));
        }
        plan
    }
    pub(super) fn preview_rules(&mut self) {
        self.manager.rules = Some(self.rule_plan())
    }
    fn apply_rules(&mut self, p: &Plan) -> Result<usize, String> {
        if p != &self.rule_plan() {
            return Err("工程或规则已变化，请重新预览".into());
        }
        if p.missing > 0 {
            return Err("请先修复缺失材料".into());
        }
        let changes: BTreeMap<_, _> = p.changes.iter().cloned().collect();
        for e in &mut self.doc.entities {
            if let Some(pid) = changes.get(&e.id) {
                e.property_id = Some(pid.clone())
            }
        }
        if !changes.is_empty() {
            self.recompute_all();
            self.props_sync_selected_profile();
        }
        Ok(changes.len())
    }
    pub(super) fn rule_window(&mut self, ctx: &egui::Context) {
        let Some(p) = self.manager.rules.take() else {
            return;
        };
        let (mut open, mut apply, mut refresh) = (true, false, false);
        egui::Window::new("材料批配预览")
            .open(&mut open)
            .default_width(510.)
            .show(ctx, |ui| {
                ui.label(format!(
                    "R{} · 命中 {} · 更新 {} · 锁定 {} · 冲突 {} · 缺材料 {}",
                    p.revision,
                    p.rows.len(),
                    p.changes.len(),
                    p.locked,
                    p.conflicts,
                    p.missing
                ));
                if let Some((mass, total, carbon)) = p.projected {
                    ui.label(format!(
                        "计量质量 {} → {} kg\n含税总价 {} → {} {}\n隐含碳 {} → {} tCO₂e",
                        self.qto.total_mass_kg,
                        mass,
                        self.cost.grand_total_incl_tax,
                        total,
                        self.cost.currency.code(),
                        self.cost.total_embodied_carbon_tco2e,
                        carbon
                    ));
                }
                ui.label("冲突时采用列表中第一条匹配规则。确认将覆盖原材料。");
                ui.horizontal(|ui| {
                    apply = ui
                        .add_enabled(
                            p.missing == 0
                                && !p.changes.is_empty()
                                && self.doc.revision == p.revision,
                            egui::Button::new("确认批配"),
                        )
                        .clicked();
                    refresh = ui.button("刷新预览").clicked();
                });
                egui::ScrollArea::vertical()
                    .max_height(350.)
                    .show(ui, |ui| {
                        for row in &p.rows {
                            ui.label(row);
                        }
                    });
            });
        if apply {
            match self.apply_rules(&p) {
                Ok(n) => self.notify(format!("已更新 {n} 个构件"), false),
                Err(e) => self.notify(e, true),
            }
        } else if refresh {
            self.preview_rules()
        } else if open {
            self.manager.rules = Some(p)
        }
    }
}

#[test]
fn rules_require_current_preview_and_preserve_locks() {
    let mut a = EngCraftDesktopApp::initial();
    let rev = a.doc.revision;
    let mut rule = BatchAssignmentRule {
        id: "r".into(),
        name: "R1".into(),
        enabled: true,
        match_category: None,
        match_cbs_prefix: None,
        match_uniclass_prefix: None,
        assign_property_id: "mat-steel-s355".into(),
    };
    a.doc.property_library.rules = vec![rule.clone()];
    rule.assign_property_id = "unknown".into();
    a.doc.property_library.rules.push(rule);
    a.doc.entities[0].property_id = None;
    a.doc.entities[1].locked_by = Some("locked".into());
    let locked = a.doc.entities[1].clone();
    let p = a.rule_plan();
    assert!(p.conflicts > 0 && p.locked > 0);
    assert_eq!(a.doc.revision, rev);
    a.doc.property_library.rules.swap(0, 1);
    assert!(a.apply_rules(&p).is_err());
    assert!(a.apply_rules(&a.rule_plan()).is_err());
    a.doc.property_library.rules.swap(0, 1);
    a.apply_rules(&p).unwrap();
    assert_eq!(
        p.projected,
        Some((
            a.qto.total_mass_kg,
            a.cost.grand_total_incl_tax,
            a.cost.total_embodied_carbon_tco2e
        ))
    );
    assert_eq!(
        a.doc.entities[0].property_id.as_deref(),
        Some("mat-steel-s355")
    );
    assert_eq!(a.doc.entities[1], locked);
    assert_eq!(a.doc.revision, rev + 1);
}
#[test]
fn invalid_clones_do_not_mutate_library() {
    let mut a = EngCraftDesktopApp::initial();
    a.props_sync_selected_profile();
    let before = a.doc.property_library.profiles.clone();
    a.props_state.poisson = "0.7".into();
    assert!(a.props_clone_as_custom_material("bad").is_err());
    assert_eq!(before, a.doc.property_library.profiles);
}

impl EngCraftDesktopApp {
    pub(super) fn assign_material(&mut self, id: Uuid, pid: String) {
        if self.doc.property_library.get(&pid).is_none() {
            self.notify("目标材料不存在", true);
            return;
        }
        let Some(e) = self.doc.entities.iter_mut().find(|e| e.id == id) else {
            self.notify("构件已删除", true);
            return;
        };
        if e.locked_by.is_some() {
            self.notify("构件已锁定", true);
            return;
        }
        if e.property_id.as_ref() == Some(&pid) {
            self.notify("材料未改变", false);
            return;
        }
        e.property_id = Some(pid.clone());
        self.recompute_all();
        self.props_sync_selected_profile();
        self.notify(format!("已绑定材料 {pid}"), false);
    }
}
