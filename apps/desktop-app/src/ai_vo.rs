use super::*;
use rust_decimal_macros::dec;

impl EngCraftDesktopApp {
    pub(super) fn ai_run_prompt(&mut self) {
        if let Some(raw)=self.ai_prompt.trim().strip_prefix("切换到"){
            if let Some(m)=raw.trim().parse::<usize>().ok().and_then(|i|i.checked_sub(1)).and_then(|i|ModuleId::ALL.get(i)){
                self.switch_module(*m);self.task_tab=TaskTab::Ai;
            }else{self.notify("请输入模块编号 01 到 12",true);}
            return;
        }
        let seq = (self.doc.entities.len() + 1) as u32;
        let off = (seq as i128) * 1800;
        let plan = interpret_natural_language(&self.ai_prompt, &self.doc.project_code, seq, off);
        let count = plan.generated_entities.len();
        if let Some(first) = plan.generated_entities.first() {
            self.selected_id = Some(first.id);
        }
        self.doc.entities.extend(plan.generated_entities);
        self.rollback_limit = self.doc.entities.len();
        self.recompute_all();
        self.notify(
            format!(
                "AI 已解析指令并生成 {count} 个参数化 3D 构件 (Rev {})",
                self.doc.revision
            ),
            false,
        );
    }

    pub(super) fn ai_reconstruct_sample_dxf(&mut self) {
        let seq = (self.doc.entities.len() + 1) as u32;
        let res = reconstruct_3d_from_dxf(SAMPLE_DXF, &self.doc.project_code, dec!(3600), seq);
        let count = res.reconstructed.len();
        for item in res.reconstructed {
            self.selected_id = Some(item.entity.id);
            self.doc.entities.push(item.entity);
        }
        self.rollback_limit = self.doc.entities.len();
        self.recompute_all();
        self.notify(
            format!(
                "DXF 2D→3D 智能重建完成: 新增 {count} 个三维构件 (Rev {})",
                self.doc.revision
            ),
            false,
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
        ui.label("输入「切换到 07」等指令进入对应模块。");
        Frame::none()
            .fill(Color32::from_rgb(233, 240, 250))
            .inner_margin(Margin::symmetric(6.0, 4.0))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("▶ 执行 AI 指令").strong().color(SW_OK))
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
                if ui.small_button("C40剪力墙").clicked() {
                    self.ai_prompt = "建一道 8米 x 0.3米 x 4.2米 的 C40 钢筋混凝土剪力墙".into();
                }
                if ui.small_button("▶ 生成构件").clicked() {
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
            if ui.button("导入示例 DXF 并重建 3D").clicked() {
                self.ai_reconstruct_sample_dxf();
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
                    self.notify(format!("已锁定 Rev {} 为 VO 变更基准", self.baseline_rev), false);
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
