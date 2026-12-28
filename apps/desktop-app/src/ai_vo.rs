use super::*;
use rust_decimal_macros::dec;

impl EngCraftDesktopApp {
    pub(super) fn assistant_switch(&mut self, m: ModuleId) {
        if self.unconfirmed_feature() {
            self.notify("请先确认或取消当前特征", true);
            return;
        }
        if self.active_module != m {
            self.switch_module(m);
        }
        self.task_tab = TaskTab::Ai;
    }

    pub(super) fn ai_run_prompt(&mut self) {
        self.cancel_preview();
        let prompt = self.ai_prompt.trim();
        if let Some(raw) = prompt
            .strip_prefix("切换到")
            .or_else(|| prompt.strip_prefix("打开"))
        {
            let name = raw.trim();
            let index = name
                .parse::<usize>()
                .ok()
                .and_then(|i| i.checked_sub(1))
                .or_else(|| workflow::STEPS.iter().position(|(label, _)| *label == name))
                .or_else(|| match name {
                    "4D" | "碰撞" => Some(6),
                    "造价" | "BOQ" => Some(8),
                    _ => None,
                });
            if let Some(m) = index.and_then(|i| ModuleId::ALL.get(i)) {
                self.assistant_switch(*m);
            } else {
                self.notify("请输入模块名称或编号 01 到 12", true);
            }
            return;
        }
        if prompt == "项目概况" || prompt == "检查造价" || prompt == "检查碰撞" {
            self.refresh_document();
            self.notify(
                format!(
                    "工期 {} 天 · 清单 {} 行 · 含税 {} {} · 硬碰撞 {} 对 · 未赋码 {} 件",
                    self.qto.schedule_days,
                    self.qto.lines.len(),
                    self.cost.currency.code(),
                    self.cost.grand_total_incl_tax,
                    self.constraints
                        .clashes
                        .iter()
                        .filter(|c| c.severity == "HARD_CLASH")
                        .count(),
                    self.qto.unclassified_draft_ids.len()
                ),
                false,
            );
            return;
        }
        let text = self.ai_prompt.trim().to_lowercase();
        if ![
            "墙",
            "管",
            "柱",
            "基础",
            "楼板",
            "撬",
            "配电",
            "电磁",
            "pipe",
            "duct",
            "hvac",
            "switchgear",
            "emc",
            "wall",
            "column",
            "slab",
            "skid",
        ]
        .iter()
        .any(|key| text.contains(key))
        {
            self.notify("未识别建模类型，请指定墙、柱、楼板、管道、配电或撬块", true);
            return;
        }
        let seq = (self.doc.entities.len() + 1) as u32;
        let plan = interpret_natural_language(
            &self.ai_prompt,
            &self.doc.project_code,
            seq,
            seq as i128 * 1800,
        );
        self.stage(self.ai_prompt.clone(), plan.generated_entities);
    }

    pub(super) fn preview_dxf(&mut self, text: &str) {
        let seq = (self.doc.entities.len() + 1) as u32;
        let res = reconstruct_3d_from_dxf(text, &self.doc.project_code, dec!(3600), seq);
        self.stage(
            "DXF 图层重建".into(),
            res.reconstructed.into_iter().map(|r| r.entity).collect(),
        );
    }

    pub(super) fn vo_compute_now(&mut self) {
        let vo_num = format!("VO-R{}-to-R{}", self.baseline_rev, self.doc.revision);
        let rep = compute_vo_diff(
            &vo_num,
            self.baseline_rev,
            &self.baseline_entities,
            self.doc.revision,
            &self.doc.entities,
            &self.doc.property_library,
            &self.doc.costing_config,
            &self.fx,
        );
        self.vo_report = Some(rep);
        self.drawer_open = true;
        self.drawer_mode = DrawerMode::Vo;
        self.notify(format!("已完成工程变更核算单 {vo_num}"), false);
    }

    pub(super) fn ai_panel(&mut self, ui: &mut Ui) {
        self.proposal_controls(ui);
        ui.label("可输入「打开审计」「切换到 07」「项目概况」。");
        Frame::none()
            .fill(Color32::from_rgb(233, 240, 250))
            .inner_margin(Margin::symmetric(6.0, 4.0))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("解析指令").strong().color(SW_OK))
                        .clicked()
                    {
                        self.ai_run_prompt();
                    }
                    ui.label(RichText::new("AI 建模与 DXF 重建").strong().size(11.5));
                });
            });
        ui.add_space(4.0);

        Self::group_box(ui, "1. 自然语言参数化建模 (NL → 3D)", |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut self.ai_prompt)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("水泵撬块").clicked() {
                    self.ai_prompt = "建一个 5.5米 x 2.2米 x 2.4米 的钢结构模块化水泵撬块".into();
                }
                if ui.small_button("保温外墙").clicked() {
                    self.ai_prompt = "建一道 8米 x 0.3米 x 4.2米 的 PIR 保温外墙".into();
                }
                if ui.small_button("预览构件").clicked() {
                    self.ai_run_prompt();
                }
            });
        });

        Self::group_box(ui, "2. DXF 2D 图纸 → 3D 构件重建", |ui| {
            ui.label(
                RichText::new("解析二维 DXF 线段与标高文字，自动生成零浮点三维墙体与设备包络。")
                    .size(10.0)
                    .color(SW_MUTED),
            );
            if ui.button("预览示例 DXF").clicked() {
                self.preview_dxf(SAMPLE_DXF);
            }
        });

        Self::group_box(ui, "3. 工程 MCP 工具目录 (AI Agent Ready)", |ui| {
            let tools = eng_ai::list_mcp_tools();
            ui.label(
                RichText::new(format!("已注册 {} 个确定性工程 MCP 工具:", tools.len()))
                    .strong()
                    .size(10.0),
            );
            for t in tools.iter().take(8) {
                ui.label(
                    RichText::new(format!("• {}", t.name))
                        .monospace()
                        .size(9.5)
                        .color(SW_BLUE),
                );
            }
        });
    }

    pub(super) fn vo_panel(&mut self, ui: &mut Ui) {
        Frame::none()
            .fill(Color32::from_rgb(233, 240, 250))
            .inner_margin(Margin::symmetric(6.0, 4.0))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("⚡ 核算 VO").strong().color(SW_OK))
                        .clicked()
                    {
                        self.vo_compute_now();
                    }
                    ui.label(RichText::new("变更核算与帕累托优化").strong().size(11.5));
                });
            });
        ui.add_space(4.0);

        Self::group_box(ui, "1. 基准锁定与 VO 工程变更单", |ui| {
            ui.label(
                RichText::new(format!(
                    "基准版本: Rev {} ({} 构件)  →  当前: Rev {} ({} 构件)",
                    self.baseline_rev,
                    self.baseline_entities.len(),
                    self.doc.revision,
                    self.doc.entities.len()
                ))
                .monospace()
                .size(9.8),
            );
            ui.horizontal(|ui| {
                if ui.small_button("锁定当前为基准").clicked() {
                    self.baseline_rev = self.doc.revision;
                    self.baseline_entities = self.doc.entities.clone();
                    self.notify(
                        format!("已锁定 Rev {} 为 VO 变更基准", self.baseline_rev),
                        false,
                    );
                }
                if ui.small_button("升版 Rev+1").clicked() {
                    self.doc.revision += 1;
                    self.notify(format!("工程已升版至 Rev {}", self.doc.revision), false);
                }
            });
            if let Some(ref vo) = self.vo_report {
                ui.separator();
                ui.label(
                    RichText::new(format!(
                        "变更单号: {}\n净造价变化: {}{}\n净碳排变化: {} tCO2e\n新增 {} / 删除 {} / 修改 {}",
                        vo.vo_number,
                        self.cost.currency_symbol,
                        vo.net_vo_cost_delta,
                        vo.net_vo_carbon_delta_tco2e,
                        vo.added_count,
                        vo.removed_count,
                        vo.modified_count
                    ))
                    .monospace()
                    .size(10.0)
                    .color(SW_BLUE),
                );
            }
        });

        Self::group_box(ui, "2. 帕累托性能-造价-碳排多目标优化", |ui| {
            if ui.small_button("运行帕累托材料比选 (选中构件)").clicked() {
                if let Some(id) = self.selected_id {
                    self.run_pareto_for_entity(id);
                } else {
                    self.notify("请先选中一个构件", true);
                }
            }
            if let Some(ref p) = self.pareto_report {
                ui.label(
                    RichText::new(format!(
                        "评估方案数: {} · 推荐: {}",
                        p.candidates.len(),
                        p.recommended_option_id.as_deref().unwrap_or("--")
                    ))
                    .size(10.0)
                    .color(SW_OK),
                );
            }
        });

        Self::group_box(ui, "3. 大场景精确空间索引统计", |ui| {
            ui.label(
                RichText::new(format!(
                    "构件总数: {} · 占用网格: {}\n实例化批次: {} · DrawCall 降幅: {}%",
                    self.spatial_stats.total_entities,
                    self.spatial_stats.occupied_cells,
                    self.spatial_stats.unique_instancing_batches,
                    self.spatial_stats.draw_call_reduction_pct
                ))
                .monospace()
                .size(9.8)
                .color(SW_MUTED),
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assistant_navigation_and_queries_are_non_modeling() {
        let mut a = EngCraftDesktopApp::initial();
        let n = a.doc.entities.len();
        for (i, (name, _)) in workflow::STEPS.iter().enumerate() {
            a.ai_prompt = format!("打开{name}");
            a.ai_run_prompt();
            assert_eq!(a.active_module, ModuleId::ALL[i]);
        }
        for prompt in ["项目概况", "打开造价", "检查碰撞", "切换到 99", ""] {
            a.ai_prompt = prompt.into();
            a.ai_run_prompt();
        }
        assert_eq!(a.active_module, ModuleId::Costing);
        assert_eq!(a.doc.entities.len(), n);
    }

    #[test]
    fn ai_and_vo_engines_work_end_to_end() {
        let doc = seed::build_seed_project();
        let plan = interpret_natural_language(
            "建一个 5.5米 x 2.2米 x 2.4米 的钢结构模块化水泵撬块",
            &doc.project_code,
            99,
            0,
        );
        assert!(!plan.generated_entities.is_empty());

        let dxf_res = reconstruct_3d_from_dxf(SAMPLE_DXF, &doc.project_code, dec!(3600), 100);
        assert!(!dxf_res.reconstructed.is_empty());

        let mut revised = doc.entities.clone();
        revised.extend(plan.generated_entities);
        let vo = compute_vo_diff(
            "VO-TEST",
            1,
            &doc.entities,
            2,
            &revised,
            &doc.property_library,
            &doc.costing_config,
            &FxRates::default(),
        );
        assert!(!vo.items.is_empty());
    }
}
