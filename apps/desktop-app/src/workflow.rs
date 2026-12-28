use super::*;
use eng_bundle::StepStatus::{self, Done, Pending, Skipped};

const STEPS: [(&str, &str); 12] = [
    ("草图", "绘制轮廓、标注尺寸并添加几何约束"),
    ("特征", "选择闭合区域，预览并确认拉伸或切除"),
    ("工程图", "核对三视图、标注和明细表"),
    ("属性", "为构件绑定 PBS / CBS 和材料"),
    ("仿真", "选中构件，设置算例并查看结果"),
    ("装配", "检查配合、碰撞及制造包络"),
    ("4D", "安排施工时序并回放"),
    ("算量", "复核分类、净体积和工程量清单"),
    ("算价", "选定标准、币种并核对费用"),
    ("AI", "按需解析指令或导入 DXF"),
    ("变更", "比较基准与当前修订，检查变更量"),
    ("协同", "拉取、签出、签入或留言"),
];

fn status_name(status: StepStatus) -> &'static str {
    match status {
        Pending => "待处理",
        Done => "已完成",
        Skipped => "已跳过",
    }
}
impl EngCraftDesktopApp {
    fn step_index(&self) -> usize {
        ModuleId::ALL
            .iter()
            .position(|m| *m == self.active_module)
            .unwrap()
    }
    fn step_context(&self) -> String {
        match self.active_module {
            ModuleId::Sketch => format!("工程内已有 {} 条草图记录", self.doc.sketches.len()),
            ModuleId::Features => format!("{} 个构件", self.doc.entities.len()),
            ModuleId::Drawing2D => format!("图纸 A3 · {}", self.doc.project_code),
            ModuleId::Props => format!("{} 个待赋码", self.qto.unclassified_draft_ids.len()),
            ModuleId::Simulation => if self.sim_result.is_some() {
                "已有算例结果"
            } else {
                "尚未运行算例"
            }
            .into(),
            ModuleId::Assembly => format!("{} 对包围盒相交", self.constraints.clashes.len()),
            ModuleId::Motion4D => format!("工期 {} 天", self.constraints.total_schedule_days),
            ModuleId::Qto => format!("{} 条清单", self.qto.lines.len()),
            ModuleId::Costing => format!(
                "{}{} 含税",
                self.cost.currency_symbol, self.cost.grand_total_incl_tax
            ),
            ModuleId::Ai2d3d => format!("{} 个构件可参与处理", self.doc.entities.len()),
            ModuleId::Phase4Vo => format!("Rev {} → {}", self.baseline_rev, self.doc.revision),
            ModuleId::SyncOperation => format!("工程 {}", self.doc.project_code),
        }
    }
    fn mark_and_advance(&mut self, mark: StepStatus) {
        let i = self.step_index();
        if mark == Done && self.unconfirmed_feature() {
            self.left_tab = LeftTab::PropertyMgr;
            self.left_pane_visible = true;
            self.notify("请先确认或取消当前特征预览，再完成本步", true);
            return;
        }
        self.doc.workflow.steps[i] = mark;
        self.doc.updated_at = Utc::now();
        if i < 11 {
            self.switch_module(ModuleId::ALL[i + 1]);
        } else if let Some(idx) = self.doc.workflow.steps.iter().position(|s| *s == Pending) {
            self.switch_module(ModuleId::ALL[idx]);
            self.notify("已转到第一项待处理步骤", false);
        } else {
            self.notify("工作流程已结束。可返回任一步复核，或保存工程包", false);
        }
    }
    pub(super) fn restore_step(&mut self) {
        let idx = self.doc.workflow.current.min(11);
        let industry = self.doc.workflow.industry;
        self.industry_drafts.clear();
        if let Some(sector) = industry
            .and_then(|ind| IndustrySector::ALL.get(ind))
            .copied()
        {
            if sector != self.active_industry {
                self.switch_industry(sector);
            }
        }
        self.switch_module(ModuleId::ALL[idx]);
    }
    pub(super) fn flow_bar(&mut self, ui: &mut Ui) {
        let i = self.step_index();
        let states = self.doc.workflow.steps;
        let done = states.iter().filter(|s| **s == Done).count();
        let skipped = states.iter().filter(|s| **s == Skipped).count();
        let finished = done + skipped == 12;
        let mut go = None;
        let mut mark = None;
        Frame::none()
            .fill(Color32::from_rgb(233, 239, 246))
            .inner_margin(Margin::symmetric(8., 4.))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(3., 3.);
                let w = ((ui.available_width() - 36.) / 12.).floor();
                ui.horizontal(|ui| {
                    for (j, &(title, tip)) in STEPS.iter().enumerate() {
                        let status = states[j];
                        let (bg, ink) = if i == j {
                            (SW_BLUE, Color32::WHITE)
                        } else {
                            match status {
                                Done => (
                                    Color32::from_rgb(212, 237, 226),
                                    Color32::from_rgb(16, 106, 82),
                                ),
                                Skipped => (Color32::from_rgb(219, 226, 234), SW_MUTED),
                                Pending => (Color32::from_rgb(249, 251, 253), SW_TEXT),
                            }
                        };
                        let name = match status {
                            Done => format!("✓ {title}"),
                            Skipped => format!("跳 {title}"),
                            Pending => format!("{:02} {title}", j + 1),
                        };
                        let b =
                            egui::Button::new(RichText::new(name).color(ink).size(11.5).strong())
                                .fill(bg)
                                .stroke(Stroke::NONE)
                                .rounding(3.);
                        if ui
                            .add_sized([w, 23.], b)
                            .on_hover_text(format!(
                                "{:02}  {} · {}\n{}",
                                j + 1,
                                title,
                                status_name(status),
                                tip
                            ))
                            .clicked()
                        {
                            go = Some(j);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if finished {
                            "流程已结束".into()
                        } else {
                            format!("第 {} / 12 步", i + 1)
                        })
                        .strong()
                        .color(SW_BLUE)
                        .size(11.5),
                    );
                    ui.label(RichText::new(format!("完成 {done} · 跳过 {skipped}")).size(11.));
                    ui.separator();
                    ui.label(RichText::new(STEPS[i].1).size(11.));
                    if ui.available_width() > 560. {
                        ui.label(RichText::new(self.step_context()).size(11.).color(SW_MUTED));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(if i == 11 {
                                        "完成本步"
                                    } else {
                                        "完成并继续  ›"
                                    })
                                    .color(Color32::WHITE)
                                    .size(11.5),
                                )
                                .fill(SW_BLUE),
                            )
                            .on_hover_text("手动标记当前步骤完成，不会自动运行计算")
                            .clicked()
                        {
                            mark = Some(Done);
                        }
                        if ui
                            .button("跳过")
                            .on_hover_text("保留已提交的工程数据，丢弃未确认的特征预览。可稍后返回")
                            .clicked()
                        {
                            mark = Some(Skipped);
                        }
                        if ui.add_enabled(i > 0, egui::Button::new("上一步")).clicked() {
                            go = Some(i - 1);
                        }
                        if states[i] != Pending && ui.button("重开本步").clicked() {
                            self.doc.workflow.steps[i] = Pending;
                        }
                        if finished && ui.button("保存工程").clicked() {
                            self.export_format("ecp");
                        }
                    });
                });
            });
        if let Some(j) = go {
            if j != i {
                self.switch_module(ModuleId::ALL[j]);
            }
        }
        if let Some(state) = mark {
            self.mark_and_advance(state);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sequential_skip_back_jump_reopen_and_resume() {
        let mut app = EngCraftDesktopApp::initial();
        app.switch_module(ModuleId::Sketch);
        let revision = app.doc.revision;
        app.mark_and_advance(Skipped);
        assert_eq!(app.active_module, ModuleId::Features);
        app.switch_module(ModuleId::Sketch);
        app.mark_and_advance(Done);
        assert_eq!(app.doc.workflow.steps[0], Done);
        app.switch_module(ModuleId::Costing);
        assert_eq!(app.doc.workflow.steps[1], Pending);
        app.mark_and_advance(Skipped);
        assert_eq!(app.active_module, ModuleId::Ai2d3d);
        let (_, saved) = unpack_ecp_bundle(&pack_ecp_bundle(&app.doc).unwrap()).unwrap();
        let mut other = EngCraftDesktopApp::initial();
        other.replace_document(saved);
        assert_eq!(other.active_module, ModuleId::Ai2d3d);
        assert_eq!(other.doc.workflow.steps[8], Skipped);
        other.switch_module(ModuleId::SyncOperation);
        other.mark_and_advance(Done);
        assert_eq!(other.active_module, ModuleId::Features);
        for j in 1..12 {
            assert_eq!(other.step_index(), j);
            other.mark_and_advance(if j == 8 { Skipped } else { Done });
        }
        assert!(other.doc.workflow.steps.iter().all(|m| *m != Pending));
        assert_eq!(other.step_index(), 11);
        assert_eq!(other.doc.revision, revision);
    }
    #[test]
    fn unconfirmed_feature_cannot_be_marked_complete() {
        let mut app = EngCraftDesktopApp::initial();
        app.cad_shortcut("E");
        let n = app.doc.entities.len();
        app.mark_and_advance(Done);
        assert_eq!(app.active_module, ModuleId::Features);
        app.mark_and_advance(Skipped);
        assert_eq!(app.active_module, ModuleId::Drawing2D);
        assert_eq!(n, app.doc.entities.len());
    }
}
