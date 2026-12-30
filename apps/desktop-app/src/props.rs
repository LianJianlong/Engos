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
    pub(super) source_reference:String,
    preview:Option<MaterialPreview>,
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
            source_reference:String::new(),
            preview:None,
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
            new_custom_key: String::new(),
            new_custom_val: String::new(),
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
        self.preview=None;
        self.source_reference=prof.custom.get("engos.source.reference").cloned().unwrap_or_default();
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
        let mut profile = PropertyProfile {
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
        if !self.source_reference.trim().is_empty(){profile.custom.insert("engos.source.reference".into(),self.source_reference.trim().into());}
        profile.validate()?;
        Ok(profile)
    }
}

#[derive(Debug,Clone,PartialEq,Eq)]
struct MaterialPreview{
    revision:u32,selected:Option<Uuid>,before:PropertyProfile,after:PropertyProfile,targets:Vec<Uuid>,
    fingerprint:String, old_totals:[Decimal;3],new_totals:[Decimal;3],issues:Vec<String>
}
impl EngCraftDesktopApp {
    fn material_summary(q:&QtoReport,c:&CostSummaryReport)->[Decimal;3]{[q.total_mass_kg,c.direct_cost_total,c.total_embodied_carbon_tco2e]}
    fn material_preview(&self)->Result<MaterialPreview,String>{
        let pid=self.props_state.loaded_profile_id.as_ref().ok_or("当前构件未分配材料")?;
        let base=self.doc.property_library.get(pid).ok_or("材料不存在")?;
        let updated=self.props_state.build_profile(base)?;
        if base==&updated{return Err("材料参数未改变".into());}
        if self.props_state.source_reference.trim().is_empty(){return Err("填写来源文档/假设说明，不得将库内示例当作已核证数据".into());}
        let targets=self.doc.entities.iter().filter(|e|e.property_id.as_ref()==Some(pid)).collect::<Vec<_>>();
        if targets.iter().any(|e|e.locked_by.is_some()){return Err("共享材料关联锁定构件，请为当前未锁定构件克隆材料".into());}
        let mut lib=self.doc.property_library.clone();lib.upsert(updated.clone());
        let q=run_qto(&self.doc.entities,&lib);let c=evaluate_costing(&q,&lib,&self.doc.costing_config,&self.fx);
        let fingerprint=eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value((&self.doc.entities,&self.doc.property_library,&self.doc.costing_config,&self.fx)).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?);
        Ok(MaterialPreview{revision:self.doc.revision,selected:self.selected_id,before:base.clone(),after:updated,targets:targets.iter().map(|e|e.id).collect(),fingerprint,old_totals:Self::material_summary(&self.qto,&self.cost),new_totals:Self::material_summary(&q,&c),issues:c.pricing_issues})
    }
    fn material_changed(&mut self,operation:&str,before:serde_json::Value,after:serde_json::Value,targets:Vec<Uuid>){
        let rev_before=self.doc.revision;
        let old=Self::material_summary(&self.qto,&self.cost);
        for i in [2,3,4,7,8,9,10]{if self.doc.workflow.steps[i]==eng_bundle::StepStatus::Done{self.doc.workflow.steps[i]=eng_bundle::StepStatus::Pending;self.doc.workflow.needs_review[i]=true;}}
        self.recompute_all();
        let new=Self::material_summary(&self.qto,&self.cost);
        self.doc.material_audit.push(serde_json::json!({"id":Uuid::new_v4(),"operation":operation,"at":Utc::now(),"revision_before":rev_before,"revision_after":self.doc.revision,"targets":targets,"before":before,"after":after,"old_summary_mass_kg_direct_cost_carbon_t":old,"new_summary_mass_kg_direct_cost_carbon_t":new,"pricing_issues":self.cost.pricing_issues}));
        self.props_state.preview=None;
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

    pub(super) fn props_cancel_material_edits(&mut self){
        if let Some(p)=self.props_state.loaded_profile_id.as_ref().and_then(|id|self.doc.property_library.get(id)).cloned(){self.props_state.load_from_profile(&p);}
        else{self.props_state.preview=None;}
        self.notify("已取消未提交的材料修改；工程未改变",false);
    }
    pub(super) fn props_apply_material_edits(&mut self) -> Result<String, String> {
        let preview=self.props_state.preview.clone().ok_or("请先预览材料修改")?;
        let current=self.material_preview()?;
        if preview!=current{return Err("材料预览已过期：输入、工程、范围或锁定发生变化，请重新预览".into());}
        let name=current.after.name.clone();
        let before=serde_json::to_value(current.before).map_err(|e|e.to_string())?;
        let after=serde_json::to_value(&current.after).map_err(|e|e.to_string())?;
        self.doc.property_library.upsert(current.after);
        self.material_changed("shared_profile_update",before,after,current.targets);
        Ok(format!("已确认材料 [{name}]；重算并记录审计"))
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
        if selected.property_id.as_deref()!=Some(base.id.as_str()){return Err("当前构件的材料来源已变化，请重新选择".into());}
        let mut prof = self.props_state.build_profile(&base)?;
        if self.props_state.source_reference.trim().is_empty(){return Err("填写来源文档或假设说明".into());}
        let selected_id=selected.id;
        let previous=selected.property_id.clone();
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
        self.material_changed("clone_and_assign",serde_json::json!({"property_id":previous}),serde_json::to_value(&prof).unwrap(),vec![selected_id]);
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
        if !self.cost.pricing_issues.is_empty(){ui.colored_label(SW_ERR,format!("材料、计价完整性异常 {} 项；总额仅为已计部分",self.cost.pricing_issues.len()));}
        if self.props_state.loaded_profile_id.is_none()&&!matches!(self.props_state.active_tab,PropDimTab::Overview|PropDimTab::BatchRules){
            ui.small("先选择已分配材料的构件；没有材料时不显示默认示例参数。");return;
        }
        match self.props_state.active_tab {
            PropDimTab::Overview => {
                if let Some(id)=self.selected_id{
                    if let Some(e)=self.doc.entities.iter().find(|e|e.id==id){
                        ui.strong(&e.name);
                        let m=eng_qto::measure_entity_exact(e);
                        ui.label(format!("计量净体积 {} m³（NRM口径）",m.net_volume_m3));
                        if let Some(p)=e.property_id.as_ref().and_then(|k|self.doc.property_library.get(k)){
                            ui.label(format!("材料：{} · {} kg/m³",p.name,p.physical.density_kg_m3));
                            ui.small(format!("参数依据：{}（未独立核证）",p.source_description()));
                        }else{ui.colored_label(SW_ERR,"未绑定有效材料");}
                        if let Some(l)=self.qto.lines.iter().find(|l|l.entity_id==id&&!l.is_composite_subitem){
                            ui.label(format!("计量质量：{} kg",l.mass_kg));
                            ui.label(format!("含损耗计价数量：{} {}",l.billable_quantity,l.unit));
                            ui.collapsing("计算依据",|ui|{ui.small(&l.formula_audit);});
                        }else{ui.small("尚无正式QTO行；草稿或材料/计量单位异常。");}
                        if let Some(l)=self.cost.boq_lines.iter().find(|l|l.entity_id==id&&l.line_id.ends_with("-MAIN")){
                            ui.label(format!("直接费 {} {} · 隐含碳 {} kgCO₂e",l.line_total,self.cost.currency.code(),l.embodied_carbon_kgco2e));
                        }else{ui.colored_label(SW_ERR,"尚无有效计价行");}
                        ui.collapsing(format!("工程材料审计记录 {} 条",self.doc.material_audit.len()),|ui|{
                            for entry in self.doc.material_audit.iter().rev().take(12){
                                let rev=entry["revision_after"].as_u64().unwrap_or_default();
                                ui.label(format!("R{} · {} · {}",rev,entry["operation"].as_str().unwrap_or("历史记录"),entry["at"].as_str().unwrap_or("")));
                                if let (Some(b),Some(a))=(entry["before"]["physical"]["density_kg_m3"].as_str(),entry["after"]["physical"]["density_kg_m3"].as_str()){ui.small(format!("密度 {b} → {a} kg/m³"));}
                                ui.small(format!("已计质量/直接费/碳排：{} → {}",entry["old_summary_mass_kg_direct_cost_carbon_t"],entry["new_summary_mass_kg_direct_cost_carbon_t"]));
                            }
                        });
                    }
                }
            }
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
                                    if ui.add_enabled(!blocked&&!k.starts_with("engos.source."), egui::Button::new("×")).clicked() {
                                        remove_key = Some(k.clone());
                                    }
                                });
                            }
                        }
                        if let Some(k) = remove_key {
                            if let Some(prof) = self.doc.property_library.profiles.get_mut(&pid) {
                                let before=prof.custom.remove(&k);
                                let targets=self.doc.entities.iter().filter(|e|e.property_id.as_ref()==Some(&pid)).map(|e|e.id).collect();
                                self.material_changed("remove_custom_property",serde_json::json!({"property_id":pid,"key":k,"value":before}),serde_json::json!({"property_id":pid,"key":k,"value":null}),targets);
                                self.notify(format!("已删除自定义属性 {k}"), false);
                            }
                        }
                        ui.separator();
                        ui.small("来源文档/假设说明（供克隆时填写）");
                        ui.add(egui::TextEdit::singleline(&mut self.props_state.source_reference));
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
                                if k.starts_with("engos.source."){self.notify("来源字段须通过材料预览及确认修改",true);}
                                else if !k.is_empty() {
                                    if let Some(prof) =
                                        self.doc.property_library.profiles.get_mut(&pid)
                                    {
                                        let before=prof.custom.insert(k.clone(),v.clone());
                                        let targets=self.doc.entities.iter().filter(|e|e.property_id.as_ref()==Some(&pid)).map(|e|e.id).collect();
                                        self.material_changed("upsert_custom_property",serde_json::json!({"property_id":pid,"key":k,"value":before}),serde_json::json!({"property_id":pid,"key":k,"value":v}),targets);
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
        ui.small("来源文档/假设说明（输入依据，不代表软件认证）");
        ui.add(egui::TextEdit::singleline(&mut self.props_state.source_reference).hint_text("例：试算假设/产品数据表编号"));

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
        if ui.button("预览材料修改").clicked(){
            self.props_state.preview=None;
            match self.material_preview(){Ok(p)=>self.props_state.preview=Some(p),Err(e)=>self.notify(e,true)}
        }
        if let Some(p)=&self.props_state.preview{
            ui.label(format!("影响 {} 个构件 · R{}",p.targets.len(),p.revision));
            ui.label(format!("计量质量 {} → {} kg",p.old_totals[0],p.new_totals[0]));
            ui.label(format!("已计直接费 {} → {} {}",p.old_totals[1],p.new_totals[1],self.cost.currency.code()));
            ui.label(format!("已计隐含碳 {} → {} tCO₂e",p.old_totals[2],p.new_totals[2]));
            if !p.issues.is_empty(){ui.colored_label(SW_ERR,format!("仍有 {} 项未计价/材料异常",p.issues.len()));}
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(self.props_state.preview.is_some(),egui::Button::new("取消预览")).clicked(){self.props_state.preview=None;}
            if ui
                .add_enabled(self.props_state.preview.is_some(),egui::Button::new(RichText::new("✓ 应用六维属性修改").color(SW_OK).strong()))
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
            } else if self.doc.property_library.get(pid).is_none_or(|p|p.validate().is_err()) {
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
        let Some(profile)=self.doc.property_library.get(&pid)else{self.notify("目标材料不存在",true);return;};
        if let Err(e)=profile.validate(){self.notify(e,true);return;}
        let profile=profile.clone();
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
        let before=e.property_id.clone();
        let before_profile=before.as_ref().and_then(|id|self.doc.property_library.get(id)).cloned();
        e.property_id = Some(pid.clone());
        self.material_changed("assign_material",serde_json::json!({"property_id":before,"profile":before_profile}),serde_json::to_value(&profile).unwrap(),vec![id]);
        self.props_sync_selected_profile();
        self.notify(format!("已绑定材料 {pid}"), false);
    }
}

#[cfg(test)]
mod material_acceptance{
    use super::*;
    fn app()->EngCraftDesktopApp{
        let mut a=EngCraftDesktopApp::blank();
        let mut e=seed::build_seed_project().entities[1].clone();
        e.id=Uuid::new_v4();e.name="试算矩形构件".into();e.origin=FixedPoint3D::ORIGIN;
        e.dims=ExactDimension3D::from_mm(4000,2000,300);e.openings.clear();e.cylinder=None;
        e.property_overrides.clear();e.param_bindings=Default::default();
        let pid="test-material-04a".to_string();
        let mut mat=a.doc.property_library.get("mat-steel-s355").unwrap().clone();
        mat.id=pid.clone();mat.name="试算材料（非产品数据）".into();
        mat.physical.density_kg_m3=dec!(2000);
        mat.cost.unit="kg".into();mat.cost.currency=Currency::USD;
        mat.cost.material_rate=dec!(2);mat.cost.labor_rate=Decimal::ZERO;mat.cost.plant_rate=Decimal::ZERO;mat.cost.subcontract_rate=Decimal::ZERO;
        mat.cost.wastage_pct=dec!(5);mat.carbon.embodied_carbon_kgco2e_per_unit=dec!(0.4);
        mat.custom.insert("engos.source.reference".into(),"合成验收算例（非产品或EPD）".into());
        a.doc.property_library.upsert(mat);e.property_id=Some(pid);
        let pbs=e.classification.pbs().unwrap().clone();
        e.classification=TagClassification::Classified{pbs,cbs:CbsTag::new("rics-nrm-intl","CBS-TEST-04A","TEST","Synthetic test","kg",None).unwrap()};
        let id=e.id;a.doc.entities.push(e);a.selected_id=Some(id);a.recompute_all();a.switch_module(ModuleId::Props);a.props_sync_selected_profile();
        a.props_state.active_tab=PropDimTab::Physical;a
    }
    fn click(a:&mut EngCraftDesktopApp,label:&str){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,900.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.props_dimension_editor(ui));});
        let _=run(a,vec![]);let out=run(a,vec![]);
        let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).unwrap_or_else(||panic!("missing control {label}"));
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    fn capture(a:&mut EngCraftDesktopApp,name:&str){
        let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE")else{return};
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);ctx.set_pixels_per_point(1.);
        let render=|a:&mut EngCraftDesktopApp|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1600.,1000.))),..Default::default()},|ctx|{
            a.top_bar(ctx);
            egui::SidePanel::left("property-capture").exact_width(465.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|a.props_dimension_editor(ui));});
            egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx,|ui|{
                show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,&a.doc.entities,&a.hidden_ids,&a.transparent_ids,a.rollback_limit,a.selected_id,None,None,None,None,true);
            });
        });
        let _=render(a);let _=render(a);let out=render(a);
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
        std::fs::write(dir.join(format!("{name}.json")),serde_json::to_vec(&serde_json::json!({"size":[1600,1000],"atlas_size":font.size,"meshes":meshes})).unwrap()).unwrap();
    }
    #[test]
    fn locked_shared_source_can_be_cloned_for_unlocked_entity_only(){
        let mut a=app();
        let selected=a.selected_id.unwrap();
        let pid=a.doc.entities[0].property_id.clone().unwrap();
        let mut other=a.doc.entities[0].clone();other.id=Uuid::new_v4();other.name="锁定共享构件".into();other.locked_by=Some("reviewer".into());
        if let TagClassification::Classified{ref mut pbs,..}=other.classification{pbs.sequence+=1;}
        a.doc.entities.push(other.clone());a.recompute_all();
        a.props_state.density="2500".into();
        assert!(a.material_preview().is_err());
        let count=a.doc.property_library.profiles.len();
        a.props_clone_as_custom_material("试算孤立克隆").unwrap();
        assert_eq!(a.doc.property_library.profiles.len(),count+1);
        assert_eq!(a.doc.entities[1],other);assert_eq!(a.doc.property_library.get(&pid).unwrap().physical.density_kg_m3,dec!(2000));
        let new=a.doc.entities[0].property_id.clone().unwrap();assert_ne!(new,pid);
        assert_eq!(a.doc.property_library.get(&new).unwrap().physical.density_kg_m3,dec!(2500));
        assert_eq!(a.qto.total_mass_kg,dec!(10800));assert_eq!(a.doc.material_audit.len(),1);
        let rev=a.doc.revision;a.assign_material(other.id,new.clone());assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.entities[1],other);
        a.assign_material(selected,pid.clone());assert_eq!(a.doc.entities[0].property_id.as_deref(),Some(pid.as_str()));assert_eq!(a.doc.material_audit.len(),2);
    }
    #[test]
    fn exact_material_preview_confirm_audit_persist_and_invalid_guards(){
        let mut a=app();let pid=a.doc.entities[0].property_id.clone().unwrap();
        assert_eq!(a.qto.total_mass_kg,dec!(4800));
        assert_eq!(a.cost.direct_cost_total,dec!(10080));
        assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(2.016));
        assert!(a.cost.pricing_issues.is_empty(),"{:?}",a.cost.pricing_issues);
        let old_rev=a.doc.revision;
        a.props_state.density="2500".into();
        click(&mut a,"预览材料修改");
        let p=a.props_state.preview.clone().unwrap();
        assert_eq!(p.old_totals,[dec!(4800),dec!(10080),dec!(2.016)]);
        assert_eq!(p.new_totals,[dec!(6000),dec!(12600),dec!(2.520)]);
        assert_eq!(a.doc.revision,old_rev);assert!(a.doc.material_audit.is_empty());
        capture(&mut a,"04A_material_preview");
        click(&mut a,"取消预览");assert!(a.props_state.preview.is_none());assert_eq!(a.doc.revision,old_rev);
        click(&mut a,"预览材料修改");
        a.props_state.density="2600".into();
        assert!(a.props_apply_material_edits().is_err());
        assert_eq!(a.doc.revision,old_rev);
        a.props_state.density="2500".into();
        a.doc.entities[0].locked_by=Some("locked".into());
        assert!(a.props_apply_material_edits().is_err());
        a.doc.entities[0].locked_by=None;
        click(&mut a,"预览材料修改");click(&mut a,"✓ 应用六维属性修改");
        assert_eq!(a.doc.revision,old_rev+1);assert_eq!(a.qto.total_mass_kg,dec!(6000));
        assert_eq!(a.qto.lines[0].billable_quantity,dec!(6300));assert_eq!(a.cost.direct_cost_total,dec!(12600));
        assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(2.520));
        assert_eq!(a.doc.material_audit.len(),1);assert!(a.doc.material_audit[0]["after"]["custom"]["engos.source.reference"].is_string());
        assert!(a.qto.lines[0].formula_audit.contains("合成验收算例"));
        a.props_state.active_tab=PropDimTab::Overview;capture(&mut a,"04A_material_committed");
        let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();
        a.replace_document(doc);assert_eq!(a.doc.material_audit.len(),1);assert_eq!(a.cost.direct_cost_total,dec!(12600));
        a.props_state.active_tab=PropDimTab::Physical;a.props_sync_selected_profile();
        a.props_state.density="-1".into();assert!(a.material_preview().is_err());
        a.props_state.density="2500".into();a.props_state.cost_unit="box".into();assert!(a.material_preview().is_err());
        a.props_state.cost_unit="m3".into();
        let p=a.material_preview().unwrap();assert_eq!(p.new_totals[1],Decimal::ZERO);assert!(!p.issues.is_empty());
        a.props_state.preview=Some(p);a.props_apply_material_edits().unwrap();
        assert!(a.cost.boq_lines.is_empty());assert!(!a.cost.pricing_issues.is_empty());assert!(!a.qto.material_issues.is_empty());assert_eq!(a.qto.lines[0].billable_quantity,dec!(6000));
        a.props_state.active_tab=PropDimTab::Overview;capture(&mut a,"04A_unit_mismatch");
        assert!(a.constraints.checks.iter().filter(|c|c.id=="rule-budget"||c.id=="rule-carbon").all(|c|!c.passed));
        let rev=a.doc.revision;a.assign_material(a.doc.entities[0].id,"missing".into());assert_eq!(a.doc.revision,rev);
        a.doc.entities[0].property_id=None;a.recompute_all();assert_eq!(a.qto.total_mass_kg,Decimal::ZERO);assert!(a.qto.lines.is_empty());assert!(!a.qto.material_issues.is_empty());
        assert!(!a.cost.pricing_issues.is_empty());assert_eq!(a.doc.property_library.get(&pid).unwrap().cost.unit,"m3");
    }
}
