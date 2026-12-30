use super::*;
use rust_decimal::Decimal;
use std::str::FromStr;
mod opening_review;

#[derive(Debug, Clone)]
pub(super) struct QtoCostState {
    pub(super) qto_filter: String,
    opening:opening_review::OpeningUi,
    pub(super) new_fee_code: String,
    pub(super) new_fee_name: String,
    pub(super) new_fee_pct: String,
}

impl Default for QtoCostState {
    fn default() -> Self {
        Self {
            qto_filter: String::new(),
            opening:Default::default(),
            new_fee_code: "FEE-CUSTOM".into(),
            new_fee_name: "专项措施费".into(),
            new_fee_pct: "3.5".into(),
        }
    }
}

impl QtoCostState {
    pub(super) fn export_qto_csv(qto: &QtoReport) -> String {
        let mut out = String::from(
            "LineID,Entity,PBS,CBS,Section,Description,Unit,RawQty,WastagePct,BillableQty,MassKg,Formula,EntityUUID,RuleID,RuleVersion,PhysicalNetM3,ContractualNetM3,MassKnown,MeasurementStatus\n",
        );
        for l in &qto.lines {
            let trace=qto.measurement_traces.iter().find(|t|t.entity_id==l.entity_id);
            out.push_str(&format!(
                "\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",{},{},{},{},\"{}\"",
                l.line_id,
                l.entity_name.replace('"', "'"),
                l.pbs_code,
                l.cbs_code,
                l.nrm_section,
                l.description.replace('"', "'"),
                l.unit,
                l.raw_quantity,
                l.wastage_pct,
                l.billable_quantity,
                l.mass_kg,
                l.formula_audit.replace('"', "'"),
            ));
            let opt=|v:Option<Decimal>|v.map(|d|d.to_string()).unwrap_or("UNKNOWN".into());
            out+=&format!(",{},{},{},{},{},{},\"{}\"\n",l.entity_id,trace.map(|t|t.rule_id.as_str()).unwrap_or("UNKNOWN"),trace.map(|t|t.rule_version).unwrap_or(0),opt(trace.and_then(|t|t.physical_net_volume_m3)),opt(trace.and_then(|t|t.contractual_net_volume_m3)),l.mass_known,l.quantity_status.replace('"',"'"));
        }
        for issue in qto.material_issues.iter().chain(qto.geometry_issues.iter()){out.push_str(&format!("\"INCOMPLETE\",\"{}\"\n",issue.replace('"',"'")));}
        out
    }

    pub(super) fn parse_fee_pct(raw: &str) -> Result<Decimal, String> {
        let v = Decimal::from_str(raw.trim())
            .map_err(|_| format!("费率必须为精确十进制百分比: '{raw}'"))?;
        if v < Decimal::ZERO || v > Decimal::from(100) {
            return Err("费率必须在 0% – 100% 之间".into());
        }
        Ok(v)
    }
}

impl EngCraftDesktopApp {
    pub(super) fn qto_panel(&mut self, ui: &mut Ui) {
        Frame::none()
            .fill(Color32::from_rgb(233, 240, 250))
            .inner_margin(Margin::symmetric(6.0, 4.0))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("✓ 重算工程量").strong().color(SW_OK))
                        .clicked()
                    {
                        self.recompute_all();
                        self.notify("已完成工程量复算（CAD层体为数值复核；无效/未知项单列）", false);
                    }
                    ui.label(RichText::new("QTO 工程计量").strong().size(11.5));
                });
            });
        ui.add_space(4.0);
        let stale = self.doc.entities.iter().filter(|e| ["cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|e.property_overrides.get(*k).is_some_and(|v|v=="true"))).count();
        if stale > 0 { ui.colored_label(SW_ERR, format!("{stale} 件实体的草图来源或特征依赖待复核：当前工程量仅对应已提交实体，不是重新生成量。")); }

        Self::group_box(ui, "1. 工程量汇总（已知/待核区分）", |ui| {
            ui.label(
                RichText::new(format!(
                    "已计入构件: {}  ·  清单条数: {}",
                    self.qto.total_classified_entities,
                    self.qto.lines.len()
                ))
                .strong()
                .size(10.5),
            );
            ui.label(
                RichText::new(format!(
                    "已知混凝土物理净体积: {} m³\n已知结构钢材重: {} kg\n已知模型质量: {} kg",
                    self.qto.total_concrete_m3,
                    self.qto.total_steel_kg,
                    self.qto.total_mass_kg
                ))
                .monospace()
                .size(10.0)
                .color(SW_BLUE),
            );
            if !self.qto.geometry_issues.is_empty(){ui.colored_label(SW_ERR,format!("几何/计量规则待核 {} 项（不可作为完整工程量）",self.qto.geometry_issues.len()));for issue in self.qto.geometry_issues.iter().take(6){ui.small(issue);}}
            if !self.qto.material_issues.is_empty(){
                ui.colored_label(SW_ERR,"质量/算量不完整：缺失或无效材料，零值不是已核定质量。");
                for issue in self.qto.material_issues.iter().take(6){ui.small(issue);}
            }
            if !self.qto.unclassified_draft_ids.is_empty() {
                ui.separator();
                ui.label(
                    RichText::new(format!(
                        "! 拦截 {} 个未赋码草稿（未计入正式算量）",
                        self.qto.unclassified_draft_ids.len()
                    ))
                    .color(SW_ERR)
                    .strong()
                    .size(10.0),
                );
                if ui.small_button("前往第 04 步补齐 PBS+CBS 赋码").clicked() {
                    self.switch_module(ModuleId::Props);
                    self.props_select_next_draft();
                }
            }
        });

        if let Some(e)=self.selected_id.and_then(|id|self.doc.entities.iter().find(|e|e.id==id)).filter(|e|e.openings.is_empty()).cloned(){
            Self::group_box(ui,"所选构件计量溯源",|ui|{
                match eng_qto::measurement_trace(&e){Ok(t)=>opening_review::draw_trace(ui,&t),Err(err)=>{ui.colored_label(SW_ERR,err);}}
            });
        }
        self.qto_opening_panel(ui);
        Self::group_box(ui, "3. 清单检索与 3D 联动定位", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("筛选:").size(10.0));
                ui.add(
                    egui::TextEdit::singleline(&mut self.qto_cost_state.qto_filter)
                        .desired_width(170.0)
                        .hint_text("构件名 / CBS / 单位"),
                );
            });
            let kw = self.qto_cost_state.qto_filter.trim().to_lowercase();
            let mut pick_id: Option<Uuid> = None;
            let lines: Vec<(Uuid, String, String, Decimal, String)> = self
                .qto
                .lines
                .iter()
                .filter(|l| {
                    kw.is_empty()
                        || l.entity_name.to_lowercase().contains(&kw)
                        || l.cbs_code.to_lowercase().contains(&kw)
                        || l.unit.to_lowercase().contains(&kw)
                })
                .take(10)
                .map(|l| {
                    (
                        l.entity_id,
                        l.entity_name.clone(),
                        l.cbs_code.clone(),
                        l.billable_quantity,
                        l.unit.clone(),
                    )
                })
                .collect();
            for (eid, name, cbs, qty, unit) in &lines {
                let short: String = name.chars().take(12).collect();
                let selected = self.selected_id == Some(*eid);
                let txt = format!("{short} [{cbs}] = {qty} {unit}");
                if ui
                    .selectable_label(selected, RichText::new(txt).size(9.8))
                    .clicked()
                {
                    pick_id = Some(*eid);
                }
            }
            if let Some(id) = pick_id {
                self.selected_id = Some(id);
            }
            ui.separator();
            if ui.small_button("导出精确算量表 (qto_exact_report.csv)").clicked() {
                let csv = QtoCostState::export_qto_csv(&self.qto);
                self.save_export_file("qto_exact_report.csv", csv.as_bytes());
            }
        });
    }

    pub(super) fn cost_panel(&mut self, ui: &mut Ui) {
        if !self.cost.pricing_issues.is_empty(){
            ui.colored_label(SW_ERR,"未计价项存在：所有总价/碳排为已计部分，不可作为完整预算。");
            for issue in self.cost.pricing_issues.iter().take(8){ui.small(issue);}
        }
        let cfg=&mut self.doc.costing_config;
        let mut changed=ui.checkbox(&mut cfg.follow_schedule,"按 4D 工期计算每日费用").changed();
        if !cfg.follow_schedule {
            changed |= ui.add(egui::DragValue::new(&mut cfg.schedule_duration_days).range(1..=36500).prefix("固定计费天数 ")).changed();
        }
        ui.label(format!("排期 {} 天 · 计费 {} 天",self.qto.schedule_days,cfg.billing_days(&self.qto)));
        if changed {self.recompute_all();}
        self.boq_notes(ui);
        Frame::none()
            .fill(Color32::from_rgb(233, 240, 250))
            .inner_margin(Margin::symmetric(6.0, 4.0))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("✓ 刷新造价").strong().color(SW_OK))
                        .clicked()
                    {
                        self.recompute_all();
                        self.notify("已刷新全费用算价与 6D 全生命周期成本", false);
                    }
                    ui.label(RichText::new("Costing 全费用算价").strong().size(11.5));
                });
            });
        ui.add_space(4.0);

        Self::group_box(ui, "1. 计价标准与币种 (热插拔)", |ui| {
            let packs = available_standard_packs();
            let cur_pack = self.doc.costing_config.standard_pack_id.clone();
            let mut next_pack = None;
            egui::ComboBox::from_id_salt("cost_panel_pack_cb")
                .width(235.0)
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
                self.notify(format!("已切换造价标准体系: {pid}"), false);
            }

            let mut next_cur = self.doc.costing_config.display_currency;
            egui::ComboBox::from_id_salt("cost_panel_cur_cb")
                .width(235.0)
                .selected_text(format!(
                    "显示币种: {:?} ({})",
                    next_cur,
                    next_cur.symbol()
                ))
                .show_ui(ui, |ui| {
                    for c in [
                        Currency::USD,
                        Currency::GBP,
                        Currency::CNY,
                        Currency::SAR,
                        Currency::EUR,
                    ] {
                        ui.selectable_value(&mut next_cur, c, format!("{:?} ({})", c, c.symbol()));
                    }
                });
            if next_cur != self.doc.costing_config.display_currency {
                self.doc.costing_config.display_currency = next_cur;
                self.recompute_all();
                self.notify(format!("已切换显示币种为 {:?}", next_cur), false);
            }
        });

        Self::group_box(ui, "2. 造价汇总与 30 年全生命周期 (LCC)", |ui| {
            let sym = &self.cost.currency_symbol;
            ui.label(
                RichText::new(format!(
                    "直接工程费 BOQ:  {sym}{}\n措施/管理/利润:  {sym}{}\n不含税总造价:    {sym}{}\n税金 VAT/Tax:    {sym}{}",
                    self.cost.direct_cost_total,
                    self.cost.indirect_and_fees_total,
                    self.cost.grand_total_excl_tax,
                    self.cost.tax_total,
                ))
                .monospace()
                .size(10.0),
            );
            ui.separator();
            ui.label(
                RichText::new(format!(
                    "含税总造价: {sym}{}",
                    self.cost.grand_total_incl_tax
                ))
                .strong()
                .color(SW_OK)
                .monospace()
                .size(11.0),
            );
            ui.label(
                RichText::new(format!(
                    "6D 隐含碳排: {} tCO2e\n30年运维 OPEX: {sym}{}\n30年全寿命 LCC: {sym}{}",
                    self.cost.total_embodied_carbon_tco2e,
                    self.cost.total_nrm3_30yr_opex,
                    self.cost.whole_life_cost_30yr
                ))
                .monospace()
                .size(9.8)
                .color(SW_MUTED),
            );
        });

        Self::group_box(ui, "3. 费率管理与 BOQ 导出", |ui| {
            let mut changed = false;
            for item in &mut self.doc.costing_config.fee_items {
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut item.enabled, "").changed() {
                        changed = true;
                    }
                    ui.label(
                        RichText::new(format!("{} ({}%)", item.name, item.value))
                            .size(9.8),
                    );
                });
            }
            if changed {
                self.recompute_all();
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.qto_cost_state.new_fee_name)
                        .desired_width(110.0)
                        .hint_text("费用名称"),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.qto_cost_state.new_fee_pct)
                        .desired_width(45.0)
                        .hint_text("%"),
                );
                if ui.small_button("+ 添加").clicked() {
                    match QtoCostState::parse_fee_pct(&self.qto_cost_state.new_fee_pct) {
                        Ok(pct) => {
                            let code = self.qto_cost_state.new_fee_code.clone();
                            let name = self.qto_cost_state.new_fee_name.clone();
                            self.add_quick_custom_fee(&code, &name, "Custom", pct);
                        }
                        Err(err) => self.notify(err, true),
                    }
                }
            });
            ui.separator();
            if ui.small_button("导出全费用 BOQ 清单 (boq_priced_export.csv)").clicked() {
                let csv = self.project_csv();
                self.save_export_file("boq_priced_export.csv", csv.as_bytes());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn qto_csv_export_and_fee_pct_validation() {
        let doc = seed::build_seed_project();
        let qto = run_qto(&doc.entities, &doc.property_library);
        let csv = QtoCostState::export_qto_csv(&qto);
        assert!(csv.starts_with("LineID,Entity,PBS,CBS,Section,Description,Unit,RawQty"));
        assert!(csv.lines().count() > 3);

        assert_eq!(QtoCostState::parse_fee_pct("4.5"), Ok(dec!(4.5)));
        assert!(QtoCostState::parse_fee_pct("-1").is_err());
        assert!(QtoCostState::parse_fee_pct("150").is_err());
    }
}
