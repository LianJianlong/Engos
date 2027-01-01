use super::*;
mod batch;
mod catalog_import;
mod attribute_templates;
pub(super) use batch::Plan;
use batch::{Scope,BatchKind};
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
            PropDimTab::Carbon => "碳与寿命",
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
    catalog_import:catalog_import::State,
    attribute_templates:attribute_templates::State,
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
    carbon_source_key:String,
    carbon_scope_confirmation:String,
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
    batch_scope:Scope,
    batch_material_id:String,
    batch_priority_conflicts:bool,
    batch_replace_tags:bool,
    allow_global_rule:bool,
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
            catalog_import:Default::default(),
            attribute_templates:Default::default(),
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
            carbon_source_key:String::new(),
            carbon_scope_confirmation:String::new(),
            design_life: "50".into(),
            annual_maint_pct: "1.2".into(),
            new_custom_key: String::new(),
            new_custom_val: String::new(),
            new_mat_name: String::new(),
            new_rule_name: String::new(),
            new_rule_cat: String::new(),
            new_rule_uniclass: String::new(),
            new_rule_cbs: String::new(),
            new_rule_prop_id: String::new(),
            batch_scope:Scope::Current,
            batch_material_id:String::new(),
            batch_priority_conflicts:false,
            batch_replace_tags:false,
            allow_global_rule:false,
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
        let authority=eng_props::carbon_source::binding(prof);
        self.carbon_source_key=authority.as_ref().map(|b|b.key.clone()).unwrap_or_default();
        self.carbon_scope_confirmation=authority.map(|b|b.applicability).unwrap_or_default();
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
        use eng_props::carbon_source as cs;
        if self.carbon_source_key.is_empty(){profile.custom.remove(cs::KEY);}
        else{
            let same=cs::binding(base).is_some_and(|b|b.key==self.carbon_source_key&&b.applicability==self.carbon_scope_confirmation);
            if !same{cs::bind(&mut profile,&self.carbon_source_key,&self.carbon_scope_confirmation)?;}
            if cs::evidence(&profile).is_none(){return Err("Pinned carbon binding changed; remove or explicitly reselect and confirm applicability".into());}
        }
        Ok(profile)
    }
}

#[derive(Debug,Clone,PartialEq,Eq)]
struct MaterialPreview{
    revision:u32,selected:Option<Uuid>,before:PropertyProfile,after:PropertyProfile,targets:Vec<Uuid>,
    fingerprint:String, old_totals:[Decimal;3],new_totals:[Decimal;3],issues:Vec<String>
}
impl EngCraftDesktopApp {
    pub(crate) fn material_has_pending(&self)->bool{self.props_state.catalog_import.candidate.is_some()||self.props_state.attribute_templates.pending()||self.material_draft_pending()}
    fn material_draft_pending(&self)->bool{
        if self.props_state.preview.is_some(){return true;}
        let Some(id)=&self.props_state.loaded_profile_id else{return false;};
        let Some(base)=self.doc.property_library.get(id) else{return true;};
        let mut original=self.props_state.clone();original.load_from_profile(base);
        let draft=&self.props_state;
        let equal=[(&draft.carbon_source_key,&original.carbon_source_key),(&draft.carbon_scope_confirmation,&original.carbon_scope_confirmation),(&draft.mat_name,&original.mat_name),(&draft.mat_category,&original.mat_category),(&draft.source_reference,&original.source_reference),(&draft.density,&original.density),(&draft.youngs,&original.youngs),(&draft.poisson,&original.poisson),(&draft.yield_str,&original.yield_str),(&draft.thermal_k,&original.thermal_k),(&draft.specific_heat,&original.specific_heat),(&draft.thermal_exp,&original.thermal_exp),(&draft.composition,&original.composition),(&draft.corrosion_class,&original.corrosion_class),(&draft.ph_min,&original.ph_min),(&draft.ph_max,&original.ph_max),(&draft.corrosion_rate,&original.corrosion_rate),(&draft.fire_rating,&original.fire_rating),(&draft.elec_cond,&original.elec_cond),(&draft.rel_perm,&original.rel_perm),(&draft.rel_permit,&original.rel_permit),(&draft.loss_tan,&original.loss_tan),(&draft.shielding_db,&original.shielding_db),(&draft.cost_unit,&original.cost_unit),(&draft.labor_rate,&original.labor_rate),(&draft.material_rate,&original.material_rate),(&draft.plant_rate,&original.plant_rate),(&draft.subcontract_rate,&original.subcontract_rate),(&draft.wastage_pct,&original.wastage_pct),(&draft.embodied_carbon,&original.embodied_carbon),(&draft.design_life,&original.design_life),(&draft.annual_maint_pct,&original.annual_maint_pct)].iter().all(|(a,b)|a==b);
        !equal&&draft.build_profile(base).map_or(true,|p|p!=*base)
    }
    pub(super) fn material_mutation_guard(&self,own_draft:bool)->Result<(),String>{
        if self.props_state.catalog_import.candidate.is_some()||self.props_state.attribute_templates.pending(){return Err("Resolve material import candidate first / 请先处理材料导入候选".into());}
        if self.doc.revision==u32::MAX||self.doc.material_audit.len()>=4096{return Err("材料审计或工程修订已达上限，旧记录保留".into());}
        if self.collaboration_pending().iter().any(|r|!own_draft||*r!="材料草稿"){return Err("请先确认或取消其他工作候选".into());}
        Ok(())
    }
    fn material_selection_matches(&self)->bool{
        self.selected_id.and_then(|id|self.doc.entities.iter().find(|e|e.id==id)).and_then(|e|e.property_id.as_ref())==self.props_state.loaded_profile_id.as_ref()
    }
        fn material_summary(q:&QtoReport,c:&CostSummaryReport)->[Decimal;3]{[q.total_mass_kg,c.direct_cost_total,c.total_embodied_carbon_tco2e]}
    fn material_preview(&self)->Result<MaterialPreview,String>{
        self.material_mutation_guard(true)?;
        if !self.material_selection_matches(){return Err("材料草稿属于先前构件；先丢弃或返回原构件".into());}
        if self.selected_id.and_then(|id|self.doc.entities.iter().find(|e|e.id==id)).is_some_and(|e|e.is_reference_geometry()){return Err("参照几何不得赋实体材料或商业标签 / Reference geometry cannot receive solid material or commercial tags".into());}
        let pid=self.props_state.loaded_profile_id.as_ref().ok_or("当前构件未分配材料")?;
        let base=self.doc.property_library.get(pid).ok_or("材料不存在")?;
        let updated=self.props_state.build_profile(base)?;
        if base==&updated{return Err("材料参数未改变".into());}
        if self.props_state.source_reference.trim().is_empty(){return Err("填写来源文档/假设说明，不得将库内示例当作已核证数据".into());}
        let targets=self.doc.entities.iter().filter(|e|e.property_id.as_ref()==Some(pid)).collect::<Vec<_>>();
        if targets.iter().any(|e|e.locked_by.is_some()){return Err("共享材料关联锁定构件，请为当前未锁定构件克隆材料".into());}
        let mut lib=self.doc.property_library.clone();lib.upsert(updated.clone());
        let q=eng_qto::run_qto_with_policy(&self.doc.entities,&lib,self.doc.costing_config.quantity_precision.as_ref());let c=evaluate_costing(&q,&lib,&self.doc.costing_config,&self.fx);
        let fingerprint=eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value((&self.doc.entities,&self.doc.property_library,&self.doc.costing_config,&self.fx)).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?);
        Ok(MaterialPreview{revision:self.doc.revision,selected:self.selected_id,before:base.clone(),after:updated,targets:targets.iter().map(|e|e.id).collect(),fingerprint,old_totals:Self::material_summary(&self.qto,&self.cost),new_totals:Self::material_summary(&q,&c),issues:c.pricing_issues})
    }
    pub(super) fn material_changed(&mut self,operation:&str,before:serde_json::Value,after:serde_json::Value,targets:Vec<Uuid>){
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
            if self.material_has_pending(){return;}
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

    #[cfg(test)]
    pub(super) fn props_bulk_tag_drafts(&mut self)->usize{
        let Some(index)=self.selected_tpl_idx else{return 0;};
        let plan=self.make_batch_plan(batch::Request{scope:Scope::All,anchor:self.selected_id,kind:BatchKind::Classify{index,stage:self.props_state.riba_stage,replace:false},priority_conflicts:false});
        self.commit_batch(&plan).unwrap_or(0)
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
        else{self.props_state.preview=None;self.props_state.loaded_profile_id=None;}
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
        self.material_mutation_guard(true)?;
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
        if selected.is_reference_geometry(){return Err("参照几何不得赋实体材料或商业标签 / Reference geometry cannot receive solid material or commercial tags".into());}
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
                    RichText::new(crate::localize::tr(ui.ctx(),"PBS+CBS 原子双标签治理"))
                        .strong()
                        .size(11.0)
                        .color(SW_BLUE),
                );
                ui.separator();
                if ui.button(crate::localize::tr(ui.ctx(),"按当前选中模板成对赋码")).clicked() {
                    self.assign_selected_template();
                }
                if ui.button(crate::localize::tr(ui.ctx(),"定位下一个待赋码草稿构件")).clicked() {
                    self.props_select_next_draft();
                }
                if ui.button(crate::localize::tr(ui.ctx(),"一键全量补齐草稿 PBS+CBS")).clicked() {
                    self.preview_classify(Scope::All,false);
                }
            },
        );
        if sw_ribbon_btn(ui, SwIcon::ClearX, "清空Draft", false).clicked() {self.preview_clear_tags();}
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
            self.props_state.active_tab = PropDimTab::BatchRules;self.sidebar.pages[3]=0;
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
            self.props_state.active_tab = PropDimTab::Physical;self.sidebar.pages[3]=0;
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
            self.props_state.active_tab = PropDimTab::Chemical;self.sidebar.pages[3]=0;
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
            self.props_state.active_tab = PropDimTab::Electromagnetic;self.sidebar.pages[3]=0;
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
            self.props_state.active_tab = PropDimTab::Cost;self.sidebar.pages[3]=0;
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
            self.props_state.active_tab = PropDimTab::Carbon;self.sidebar.pages[3]=0;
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
            self.props_state.active_tab = PropDimTab::Custom;self.sidebar.pages[3]=0;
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

    // The production legacy panel is shared with the actual entry-point tests.
    pub(super) fn props_legacy_assignment_panel(&mut self,ui:&mut Ui) {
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
            ui.small(crate::localize::tr(ui.ctx(),"当前构件赋码与清空须预览确认。"));
            egui::ComboBox::from_id_salt("tpl_combo")
                .width(245.0)
                .selected_text(self.selected_tpl_idx.and_then(|i| tpls.get(i)).map_or(crate::localize::tr(ui.ctx(),"请选择适用模板"), |t| t.label.as_str()))
                .show_ui(ui, |ui| {
                    for (i, t) in tpls.iter().enumerate() {
                        ui.selectable_value(&mut self.selected_tpl_idx, Some(i), format!("{} [{}]", t.label, t.cbs_code));
                    }
                });
            ui.horizontal(|ui| {
                if crate::icons::action_button(ui,crate::icons::SwIcon::DualTags,"◆ 成对赋码",true,false).clicked() {
                    self.assign_selected_template();
                }
                if crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"× 清空为草稿",true,false).clicked() {
                    self.preview_clear_tags();
                }
            });
            if crate::icons::action_button(ui,SwIcon::VoDiff,"▲ 测试仅填 PBS（验证拦截半标注）",true,false).clicked() {
                self.test_half_tag_violation();
            }
        });

        }
        if self.active_module!=ModuleId::Props||self.sidebar.pages[3]==9{Self::group_box(ui, crate::localize::tr(ui.ctx(),"材料绑定"), |ui| {
            if let Some(ref e) = sel_ent {
                ui.small(crate::localize::tr(ui.ctx(),"选择材料仅建立候选；确认后绑定。"));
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
    }

    pub(super) fn props_library_panel(&mut self,ui:&mut Ui){
            self.attribute_template_panel(ui);
            self.catalog_import_panel(ui);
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
                            if crate::icons::action_button(ui,crate::icons::SwIcon::TreeMaterial,"赋予",true,false).clicked() {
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

    pub(super) fn props_dimension_editor(&mut self, ui: &mut Ui) {
        self.props_sync_selected_profile();

        let mut page=if self.sidebar.pages[3]>=8{self.sidebar.pages[3]}else{PropDimTab::ALL.iter().position(|t|*t==self.props_state.active_tab).unwrap_or(0)};
        let mut nodes:Vec<_>=PropDimTab::ALL.iter().enumerate().map(|(i,t)|crate::compact_ui::TreeEntry::new(i,t.label(),if i==0{SwIcon::TreePart}else if i==7{SwIcon::RuleBolt}else{SwIcon::TreeMaterial})).collect();
        nodes.extend([crate::compact_ui::TreeEntry::new(8,"成对赋码",SwIcon::DualTags),crate::compact_ui::TreeEntry::new(9,"材料绑定",SwIcon::TreeMaterial),crate::compact_ui::TreeEntry::new(10,"方程式",SwIcon::RuleBolt),crate::compact_ui::TreeEntry::new(11,"土方汇总",SwIcon::TreePart)]);
        crate::compact_ui::tree(ui,"属性",&nodes,&mut page);self.sidebar.pages[3]=page;ui.separator();
        if self.material_has_pending()&&!self.material_selection_matches(){
            ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"材料草稿属于先前构件；先丢弃或返回原构件"));
            if crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"丢弃材料修改",true,false).clicked(){self.props_cancel_material_edits();self.props_sync_selected_profile();}
            return;
        }
        if page>=8{return;}self.props_state.active_tab=PropDimTab::ALL[page];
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
                        RichText::new(crate::localize::tr_message(ui.ctx(),format!("双标签治理: {classified}/{total} 已赋码")))
                            .size(10.5)
                            .strong()
                            .color(if drafts == 0 {
                                SW_OK
                            } else {
                                Color32::from_rgb(146, 64, 14)
                            }),
                    );
                    if drafts > 0 {
                        if crate::icons::action_button(ui,SwIcon::SearchGlass,"定位草稿",true,false).clicked() {
                            self.props_select_next_draft();
                        }
                    }
                });
            });
        ui.add_space(4.0);
        if !self.cost.pricing_issues.is_empty(){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("材料、计价完整性异常 {} 项；总额仅为已计部分",self.cost.pricing_issues.len())));}
        if self.props_state.loaded_profile_id.is_none()&&!matches!(self.props_state.active_tab,PropDimTab::Overview|PropDimTab::BatchRules){
            ui.small(crate::localize::tr(ui.ctx(),"先选择已分配材料的构件；没有材料时不显示默认示例参数。"));return;
        }
        match self.props_state.active_tab {
            PropDimTab::Overview => {
                if let Some(id)=self.selected_id{
                    if let Some(e)=self.doc.entities.iter().find(|e|e.id==id){
                        ui.strong(&e.name);
                        if e.is_reference_geometry(){ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"参照外包（非实体）"));return;}
                        let trace=match eng_qto::measurement_trace(e){
                            Ok(t)=>t,Err(_)=>{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"几何或计量依据无效 · 实体净量待复核"));return;}
                        };
                        if let Some(v)=trace.physical_net_volume_m3{ui.label(format!("{} {} m³",crate::localize::tr(ui.ctx(),"物理净体积"),v));}
                        else{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"实体净量未知 · 不以包络代替"));}
                        if let Some(v)=trace.contractual_net_volume_m3{ui.label(format!("{} {} m³",crate::localize::tr(ui.ctx(),"商业净体积（项目规则）"),v));}
                        if let Some(p)=e.property_id.as_ref().and_then(|k|self.doc.property_library.get(k)){
                            ui.label(crate::localize::tr_message(ui.ctx(),format!("材料：{} · {} kg/m³",p.name,p.physical.density_kg_m3)));
                            ui.small(crate::localize::tr_message(ui.ctx(),format!("参数依据：{}（未独立核证）",p.source_description())));
                        }else{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"未绑定有效材料"));}
                        if let Some(l)=self.qto.lines.iter().find(|l|l.entity_id==id&&!l.is_composite_subitem){
                            ui.label(crate::localize::tr_message(ui.ctx(),format!("计量质量：{} kg",l.mass_kg)));
                            ui.label(crate::localize::tr_message(ui.ctx(),format!("含损耗计价数量：{} {}",l.billable_quantity,l.unit)));
                            ui.collapsing(crate::localize::tr(ui.ctx(),"计算依据"),|ui|{ui.small(&l.formula_audit);});
                        }else{ui.small(crate::localize::tr(ui.ctx(),"尚无正式QTO行；草稿或材料/计量单位异常。"));}
                        if let Some(l)=self.cost.boq_lines.iter().find(|l|l.entity_id==id&&l.line_id.ends_with("-MAIN")){
                            ui.label(crate::localize::tr_message(ui.ctx(),format!("直接费 {} {} · 隐含碳 {} kgCO₂e",l.line_total,self.cost.currency.code(),l.embodied_carbon_kgco2e)));
                        }else{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"尚无有效计价行"));}
                        ui.collapsing(crate::localize::tr_message(ui.ctx(),format!("工程材料审计记录 {} 条",self.doc.material_audit.len())),|ui|{
                            for entry in self.doc.material_audit.iter().rev().take(12){
                                let rev=entry["revision_after"].as_u64().unwrap_or_default();
                                ui.label(format!("R{} · {} · {}",rev,entry["operation"].as_str().unwrap_or("历史记录"),entry["at"].as_str().unwrap_or("")));
                                if let (Some(b),Some(a))=(entry["before"]["physical"]["density_kg_m3"].as_str(),entry["after"]["physical"]["density_kg_m3"].as_str()){ui.small(crate::localize::tr_message(ui.ctx(),format!("密度 {b} → {a} kg/m³")));}
                                if let Some(v)=entry["rule_set_revision"].as_u64(){ui.small(crate::localize::tr_message(ui.ctx(),format!("规则库 V{v}（仅设置变更，未赋值）")));}
                                else{ui.small(crate::localize::tr_message(ui.ctx(),format!("已计质量/直接费/碳排：{} → {}",entry["old_summary_mass_kg_direct_cost_carbon_t"],entry["new_summary_mass_kg_direct_cost_carbon_t"])));}
                            }
                        });
                    }
                }
            }
            PropDimTab::Physical => {
                Self::group_box(ui, crate::localize::tr(ui.ctx(),"1D 物理力学与热工属性 (Exact Decimal)"), |ui| {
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
                Self::group_box(ui, crate::localize::tr(ui.ctx(),"2D 化学成分与防腐防火 (ISO 12944)"), |ui| {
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
                Self::group_box(ui, crate::localize::tr(ui.ctx(),"3D 电磁与 EMC 屏蔽属性"), |ui| {
                    Self::prop_row(ui, "电导率 σ (S/m):", &mut self.props_state.elec_cond);
                    Self::prop_row(ui, "相对磁导率 μr:", &mut self.props_state.rel_perm);
                    Self::prop_row(ui, "相对介电常数 εr:", &mut self.props_state.rel_permit);
                    Self::prop_row(ui, "损耗角正切 tanδ:", &mut self.props_state.loss_tan);
                    Self::prop_row(ui, "EMC 屏蔽 SE (dB):", &mut self.props_state.shielding_db);
                    self.props_apply_bar(ui);
                });
            }
            PropDimTab::Cost => {
                Self::group_box(ui, crate::localize::tr(ui.ctx(),"4D/5D 综合单价与损耗率 (Decimal)"), |ui| {
                    Self::prop_row(ui, "计价单位:", &mut self.props_state.cost_unit);
                    Self::prop_row(ui, "人工单价:", &mut self.props_state.labor_rate);
                    Self::prop_row(ui, "材料单价:", &mut self.props_state.material_rate);
                    Self::prop_row(ui, "机械单价:", &mut self.props_state.plant_rate);
                    Self::prop_row(ui, "分包单价:", &mut self.props_state.subcontract_rate);
                    Self::prop_row(ui, "材料损耗率 (%):", &mut self.props_state.wastage_pct);
                    if let Some(ref pid) = self.props_state.loaded_profile_id {
                        if let Some(p) = self.doc.property_library.get(pid) {
                            ui.label(
                                RichText::new(crate::localize::tr_message(ui.ctx(),format!(
                                    "当前综合单价: {} {}/{}",
                                    p.cost.composite_unit_rate(),
                                    p.cost.currency.symbol(),
                                    p.cost.unit
                                )))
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
                    crate::localize::tr(ui.ctx(),"材料碳来源（A1–A3）及维护输入"),
                    |ui| {
                        self.carbon_source_panel(ui);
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
                            RichText::new(crate::localize::tr_message(ui.ctx(),format!(
                                "全项目隐含碳总计: {} tCO2e",
                                self.cost.total_embodied_carbon_tco2e
                            )))
                            .monospace()
                            .size(10.5)
                            .color(SW_OK),
                        );
                        self.props_apply_bar(ui);
                    },
                );
            }
            PropDimTab::Custom => {
                Self::group_box(ui, crate::localize::tr(ui.ctx(),"自定义扩展属性 & 克隆自定义材料"), |ui| {
                    if let Some(pid) = self.props_state.loaded_profile_id.clone() {
                        let blocked =
                            self.doc.entities.iter().any(|e| {
                                e.locked_by.is_some() && e.property_id.as_ref() == Some(&pid)
                            })||self.material_mutation_guard(false).is_err();
                        if blocked {
                            ui.label(crate::localize::tr(ui.ctx(),"材料关联锁定构件或其他候选待处理，禁止直接变更共享属性"));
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
                            ui.label(RichText::new(crate::localize::tr(ui.ctx(),"暂无自定义键值对")).size(10.5).color(SW_MUTED));
                        } else {
                            for (k, v) in &pairs {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{k}: {v}")).monospace().size(10.5),
                                    );
                                    if crate::icons::action_button_target(ui,SwIcon::Trash,"删除自定义属性",k,"×",!blocked&&!k.starts_with("engos.source."),false).clicked() {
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
                        ui.small(crate::localize::tr(ui.ctx(),"来源文档/假设说明（供克隆时填写）"));
                        ui.add(egui::TextEdit::singleline(&mut self.props_state.source_reference));
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.props_state.new_custom_key)
                                    .desired_width(75.0)
                                    .hint_text(crate::localize::tr(ui.ctx(),"键")),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.props_state.new_custom_val)
                                    .desired_width(110.0)
                                    .hint_text(crate::localize::tr(ui.ctx(),"值")),
                            );
                            if crate::icons::action_button(ui,SwIcon::InsertComponent,"+ 添加",!blocked,false)
                                .clicked()
                            {
                                let k = self.props_state.new_custom_key.trim().to_string();
                                let v = self.props_state.new_custom_val.trim().to_string();
                                if self.material_mutation_guard(false).is_err(){self.notify("请先确认或取消其他工作候选",true);}
                                else if k.starts_with("engos.source."){self.notify("来源字段须通过材料预览及确认修改",true);}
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
                    ui.label(RichText::new(crate::localize::tr(ui.ctx(),"克隆当前参数为新材料:")).size(10.5).strong());
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.props_state.new_mat_name)
                                .desired_width(155.0)
                                .hint_text(crate::localize::tr(ui.ctx(),"如 C50 高强混凝土")),
                        );
                        if crate::icons::action_button(ui,SwIcon::NewDoc,"新建材料",true,false).clicked() {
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
            PropDimTab::BatchRules => {self.batch_editor(ui);}

        }
    }

    fn prop_row(ui: &mut Ui, label: &str, buf: &mut String) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(crate::localize::tr(ui.ctx(),label)).size(10.5));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(buf).desired_width(110.0));
            });
        });
    }

    fn carbon_source_panel(&mut self,ui:&mut egui::Ui){
        use eng_props::carbon_source as cs;
        ui.small(crate::localize::tr(ui.ctx(),"仅材料A1–A3；不含A4/A5/B/C/D、全寿命或产品EPD认证。"));
        let committed=self.props_state.loaded_profile_id.as_ref().and_then(|id|self.doc.property_library.get(id)).and_then(cs::evidence);
        if committed.is_none()||self.material_has_pending(){ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"碳来源待核：仅试算，不得作为权威审计通过。"));}
        else{ui.colored_label(SW_OK,crate::localize::tr(ui.ctx(),"已绑定可追溯通用A1–A3来源；非产品EPD。"));}
        if let Some(record)=cs::records().into_iter().find(|r|r.applicable(&self.props_state.mat_category,&self.props_state.cost_unit,&self.props_state.mat_name)){
            ui.label(format!("SYKE FI · {} / v{}",record.id,record.version));
            ui.small(record.name);
            ui.small(format!("A1-A3 Conservative {} kg CO2e/kg · {} kg/{} → {} kg CO2e/{}",record.conservative,record.kg_per_unit,record.unit,record.factor(),record.unit));
            ui.small(format!("DB {} / 2026-12-15",cs::DATA_VERSION));
            if crate::icons::action_button(ui,SwIcon::TreeMaterial,"选择SYKE碳因子",true,false).clicked(){
                self.props_state.carbon_source_key=record.key.into();self.props_state.embodied_carbon=record.factor().to_string();self.props_state.carbon_scope_confirmation.clear();self.props_state.preview=None;
            }
        }else{ui.small(crate::localize::tr(ui.ctx(),"当前材料身份/单位无匹配权威记录；C35/45仅普通预拌混凝土，钢筋另计。"));}
        if !self.props_state.carbon_source_key.is_empty(){
            ui.small(crate::localize::tr(ui.ctx(),"确认芬兰项目及材料适用性；预拌混凝土不含钢筋，钢筋另计；请输入依据。"));
            ui.add(egui::TextEdit::multiline(&mut self.props_state.carbon_scope_confirmation).desired_rows(2));
            if crate::icons::action_button(ui,SwIcon::ClearX,"移除碳来源绑定",true,false).clicked(){
                self.props_state.carbon_source_key.clear();self.props_state.carbon_scope_confirmation.clear();self.props_state.preview=None;
            }
        }
    }

    fn props_apply_bar(&mut self, ui: &mut Ui) {
        ui.small(crate::localize::tr(ui.ctx(),"来源文档/假设说明（输入依据，不代表软件认证）"));
        ui.add(egui::TextEdit::singleline(&mut self.props_state.source_reference).hint_text(crate::localize::tr(ui.ctx(),"例：试算假设/产品数据表编号")));

        if let Some(pid) = &self.props_state.loaded_profile_id {
            let count = self
                .doc
                .entities
                .iter()
                .filter(|e| e.property_id.as_ref() == Some(pid))
                .count();
            ui.label(crate::localize::tr_message(ui.ctx(),format!(
                "共享修改影响 {count} 个构件。仅改当前构件请使用克隆。"
            )));
        }
        if crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"预览材料修改",true,false).clicked(){
            self.props_state.preview=None;
            match self.material_preview(){Ok(p)=>self.props_state.preview=Some(p),Err(e)=>self.notify(e,true)}
        }
        if let Some(p)=&self.props_state.preview{
            ui.label(crate::localize::tr_message(ui.ctx(),format!("影响 {} 个构件 · R{}",p.targets.len(),p.revision)));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("计量质量 {} → {} kg",p.old_totals[0],p.new_totals[0])));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("已计直接费 {} → {} {}",p.old_totals[1],p.new_totals[1],self.cost.currency.code())));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("已计隐含碳 {} → {} tCO₂e",p.old_totals[2],p.new_totals[2])));
            if !p.issues.is_empty(){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("仍有 {} 项未计价/材料异常",p.issues.len())));}
        }
        ui.horizontal_wrapped(|ui| {
            if crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"丢弃材料修改",self.material_has_pending(),false).clicked(){self.props_cancel_material_edits();self.props_sync_selected_profile();}
            if crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消预览",self.props_state.preview.is_some(),false).clicked(){self.props_state.preview=None;}
            if crate::icons::action_button(ui,SwIcon::CheckOk,"✓ 应用六维属性修改",self.props_state.preview.is_some(),false)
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
    let category=other.category;
    for e in &mut a.doc.entities{if matches!(e.classification,TagClassification::Draft){e.category=category;}}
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

#[test]
fn rules_require_current_preview_and_preserve_locks() {
    let mut a = EngCraftDesktopApp::initial();
    let rev = a.doc.revision;
    let mut rule = BatchAssignmentRule {
        id: "r".into(),
        version:1,
        name: "R1".into(),
        enabled: true,
        match_category: None,
        match_cbs_prefix: None,
        match_uniclass_prefix: None,
        assign_property_id: "mat-steel-s355".into(),
    };
    a.props_state.batch_scope=Scope::All;
    a.props_state.batch_priority_conflicts=true;
    a.doc.property_library.rules = vec![rule.clone()];
    rule.assign_property_id = "unknown".into();
    rule.id="r2".into();
    a.doc.property_library.rules.push(rule);
    a.doc.entities[0].property_id = None;
    a.doc.entities[1].locked_by = Some("locked".into());
    let locked = a.doc.entities[1].clone();
    let p = a.rule_plan();
    assert!(p.conflicts > 0 && p.locked > 0);
    assert_eq!(a.doc.revision, rev);
    a.doc.property_library.rules.swap(0, 1);
    assert!(a.commit_batch(&p).is_err());
    assert!(a.commit_batch(&a.rule_plan()).is_err());
    a.doc.property_library.rules.swap(0, 1);
    a.commit_batch(&p).unwrap();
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
    pub(super) fn assign_material(&mut self,id:Uuid,pid:String){
        self.preview_current_material(id,pid);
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
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,900.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.props_dimension_editor(ui));});
        let _=run(a,vec![]);let out=run(a,vec![]);
        let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing control {label}"));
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
    fn r16_click(a:&mut EngCraftDesktopApp,label:&str){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(465.,1500.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.props_dimension_editor(ui));});
        for _ in 0..8{let _=run(a,vec![]);}
        let mut pos=crate::action_help::test_position(&ctx,label).unwrap_or_else(||panic!("missing actual source control {label}"));
        for _ in 0..4{let _=run(a,vec![egui::Event::PointerMoved(pos)]);pos=crate::action_help::test_position(&ctx,label).unwrap_or(pos);}
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    #[test]
    fn r16a_actual_pinned_syke_material_source_preview_and_reopen(){
        use eng_props::carbon_source as cs;
        let mut a=app();let pid=a.doc.entities[0].property_id.clone().unwrap();
        a.doc.entities[0].dims=ExactDimension3D::from_mm(1000,1000,1000);
        let m=a.doc.property_library.profiles.get_mut(&pid).unwrap();m.name="Finnish load-bearing steel example".into();m.physical.density_kg_m3=dec!(7850);m.carbon.embodied_carbon_kgco2e_per_unit=dec!(1.55);
        m.custom.insert("engos.source.reference".into(),cs::DATA_URL.into()); // URL alone must not qualify
        a.recompute_all();a.props_sync_selected_profile();a.props_state.load_from_profile(a.doc.property_library.get(&pid).unwrap());
        a.props_state.active_tab=PropDimTab::Carbon;let base=a.doc.property_library.get(&pid).unwrap().clone();
        assert_eq!(a.qto.total_mass_kg,dec!(7850));let old_cost=a.cost.direct_cost_total;
        assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(12.776));assert!(!a.cost.carbon_authority_complete());capture(&mut a,"R16A_zh_unverified");
        r16_click(&mut a,"选择SYKE碳因子");assert_eq!(a.props_state.embodied_carbon,"3");assert!(a.material_preview().is_err());assert_eq!(a.doc.property_library.get(&pid).unwrap(),&base);
        r16_click(&mut a,"丢弃材料修改");assert_eq!(a.props_state.embodied_carbon,"1.55");assert!(a.props_state.carbon_source_key.is_empty());
        r16_click(&mut a,"选择SYKE碳因子");a.props_state.carbon_scope_confirmation="Finnish project: generic load-bearing steel, installed material; not a product EPD".into();
        a.doc.entities[0].locked_by=Some("reviewer".into());assert!(a.material_preview().is_err());a.doc.entities[0].locked_by=None;
        r16_click(&mut a,"预览材料修改");let preview=a.props_state.preview.as_ref().unwrap();
        assert_eq!(preview.old_totals[2],dec!(12.776));assert_eq!(preview.new_totals[2],dec!(23.550));assert_eq!(preview.new_totals[1],old_cost);assert_eq!(a.doc.property_library.get(&pid).unwrap(),&base);
        capture(&mut a,"R16A_zh_preview_steel");a.ui_lang=UiLang::EnUs;capture(&mut a,"R16A_en_preview_steel");a.ui_lang=UiLang::ZhCn;
        r16_click(&mut a,"✓ 应用六维属性修改");assert!(a.cost.carbon_authority_complete());assert_eq!(a.cost.carbon_lines[0].original_quantity_with_allowance,dec!(7850));assert_eq!(a.cost.carbon_lines[0].authority.as_ref().unwrap().resource_id,7000000297);assert_eq!(a.cost.direct_cost_total,old_cost);
        assert!(a.doc.material_audit.last().unwrap()["after"]["custom"][cs::KEY].is_string());capture(&mut a,"R16A_zh_bound_steel");
        let payload=a.audit_payload();assert_eq!(payload["findings"].as_array().unwrap().iter().find(|f|f["code"]=="carbon").unwrap()["status"],"PASS");
        let bundle=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,d)=unpack_ecp_bundle(&bundle).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(d);assert!(b.cost.carbon_authority_complete());
        b.selected_id=Some(b.doc.entities[0].id);b.switch_module(ModuleId::Props);b.props_sync_selected_profile();b.props_state.active_tab=PropDimTab::Carbon;
        b.props_state.embodied_carbon="2.5".into();assert!(b.material_preview().is_err());assert!(b.cost.carbon_authority_complete());
        b.props_cancel_material_edits();r16_click(&mut b,"移除碳来源绑定");r16_click(&mut b,"预览材料修改");r16_click(&mut b,"✓ 应用六维属性修改");
        assert!(!b.cost.carbon_authority_complete());assert_eq!(b.cost.direct_cost_total,old_cost);assert_eq!(b.doc.property_library.get(&pid).unwrap().carbon.embodied_carbon_kgco2e_per_unit,dec!(3));
        b.doc.property_library.profiles.get_mut(&pid).unwrap().custom.insert("engos.source.reference".into(),cs::DATA_URL.into());b.recompute_all();assert!(!b.cost.carbon_authority_complete());capture(&mut b,"R16A_zh_removed");
    }
    #[test]
    fn r16a_actual_concrete_conversion_and_scope(){
        use eng_props::carbon_source as cs;
        let mut a=app();let pid=a.doc.entities[0].property_id.clone().unwrap();
        a.doc.entities[0].dims=ExactDimension3D::from_mm(1000,1000,1000);
        let mut p=a.doc.property_library.get("mat-concrete-c35").unwrap().clone();p.id=pid.clone();p.name="Finnish ready-mix C35/45 concrete only".into();p.cost.wastage_pct=dec!(3);p.custom.insert("engos.source.reference".into(),"Synthetic priced component; SYKE carbon source separately confirmed".into());
        a.doc.property_library.upsert(p);if let TagClassification::Classified{ref mut cbs,..}=a.doc.entities[0].classification{cbs.unit="m3".into();}
        a.recompute_all();a.props_state.load_from_profile(a.doc.property_library.get(&pid).unwrap());a.props_state.active_tab=PropDimTab::Carbon;
        let price=a.cost.direct_cost_total;assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.294));r16_click(&mut a,"选择SYKE碳因子");
        a.props_state.carbon_scope_confirmation="Finnish ready-mix C35/45, excludes reinforcement (separate material if present)".into();
        r16_click(&mut a,"预览材料修改");assert_eq!(a.props_state.preview.as_ref().unwrap().new_totals[2],dec!(0.336));capture(&mut a,"R16A_zh_preview_concrete");
        r16_click(&mut a,"✓ 应用六维属性修改");let e=a.cost.carbon_lines[0].authority.as_ref().unwrap();assert_eq!(e.resource_id,7000001107);assert_eq!(e.conservative_kg_per_kg,dec!(0.14));assert_eq!(e.kg_per_model_unit,dec!(2400));assert_eq!(e.applied_factor,dec!(336));assert_eq!(a.cost.carbon_lines[0].original_quantity_with_allowance,dec!(1));assert_eq!(a.cost.direct_cost_total,price);assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(0.336));assert!(a.cost.carbon_authority_complete());
        a.ui_lang=UiLang::EnUs;capture(&mut a,"R16A_en_bound_concrete");a.ui_lang=UiLang::ZhCn;
        let p=a.doc.property_library.get(&pid).unwrap();assert!(cs::evidence(p).is_some());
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
        a.assign_material(selected,pid.clone());assert_ne!(a.doc.entities[0].property_id.as_deref(),Some(pid.as_str()));let p=a.manager.rules.take().unwrap();a.commit_batch(&p).unwrap();assert_eq!(a.doc.entities[0].property_id.as_deref(),Some(pid.as_str()));assert_eq!(a.doc.material_audit.len(),2);
    }
    #[test]
    fn properties_i18n_actual_preview_confirmation_and_units(){
        let mut a=app();let rev=a.doc.revision;let old=serde_json::to_value(&a.doc).unwrap();
        a.props_state.density="2500".into();click(&mut a,"预览材料修改");
        capture(&mut a,"UI02B_04_zh_preview");
        a.toggle_ui_language(&egui::Context::default());assert_eq!(serde_json::to_value(&a.doc).unwrap(),old);
        assert!(a.props_state.preview.is_some());
        capture(&mut a,"UI02B_04_en_preview");
        click(&mut a,"✓ Apply property changes");
        assert_eq!(a.doc.revision,rev+1);assert_eq!(a.qto.total_mass_kg,dec!(6000));assert_eq!(a.cost.direct_cost_total,dec!(12600));assert_eq!(a.cost.total_embodied_carbon_tco2e,dec!(2.520));
        assert_eq!(a.doc.entities[0].name,"试算矩形构件");
        a.props_state.active_tab=PropDimTab::Overview;capture(&mut a,"UI02B_04_en_committed");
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
        crate::audit::install_fixture_project_rules(&mut a);a.refresh_document();
        assert!(a.constraints.checks.iter().any(|c|c.id=="fixture-budget"&&!c.passed));assert!(a.constraints.checks.iter().any(|c|c.id=="fixture-carbon"&&!c.passed));
        let rev=a.doc.revision;a.assign_material(a.doc.entities[0].id,"missing".into());assert_eq!(a.doc.revision,rev);
        a.doc.entities[0].property_id=None;a.recompute_all();assert_eq!(a.qto.total_mass_kg,Decimal::ZERO);assert!(a.qto.lines.is_empty());assert!(!a.qto.material_issues.is_empty());
        assert!(!a.cost.pricing_issues.is_empty());assert_eq!(a.doc.property_library.get(&pid).unwrap().cost.unit,"m3");
    }
}
