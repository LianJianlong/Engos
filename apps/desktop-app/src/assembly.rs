use super::*;
use rust_decimal::Decimal;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum MateKind {
    #[default]
    Coincident,
    Parallel,
    Concentric,
    Distance,
}

impl MateKind {
    pub(super) const ALL: [MateKind; 4] = [
        MateKind::Coincident,
        MateKind::Parallel,
        MateKind::Concentric,
        MateKind::Distance,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            MateKind::Coincident => "重合 / 贴合 (Coincident)",
            MateKind::Parallel => "平行 / 正交 (Parallel)",
            MateKind::Concentric => "同心 (Concentric)",
            MateKind::Distance => "最小净距 (Distance)",
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub(super) struct AssemblyMate {
    pub(super) entity_a_id: Uuid,
    pub(super) entity_a_name: String,
    pub(super) entity_b_id: Uuid,
    pub(super) entity_b_name: String,
    pub(super) kind: MateKind,
    pub(super) distance_mm: Option<Decimal>,
    pub(super) suppressed: bool,
}

#[derive(Debug, Clone)]
pub(super) struct AssemblyState {
    pub(super) mates: Vec<AssemblyMate>,
    pub(super) draft_kind: MateKind,
    pub(super) draft_partner_idx: usize,
    pub(super) draft_distance_mm: String,
}

impl Default for AssemblyState {
    fn default() -> Self {
        Self {
            mates: Vec::new(),
            draft_kind: MateKind::Coincident,
            draft_partner_idx: 0,
            draft_distance_mm: "800".into(),
        }
    }
}

impl AssemblyState {
    pub(super) fn add_mate(
        &mut self,
        a: &EngineeringEntity,
        b: &EngineeringEntity,
        kind: MateKind,
        dist_raw: &str,
    ) -> Result<String, String> {
        if a.id == b.id {
            return Err("不能将构件与自身建立配合".into());
        }
        let distance_mm = if kind == MateKind::Distance {
            let d = Decimal::from_str(dist_raw.trim())
                .map_err(|_| format!("净距必须为精确十进制毫米值: '{dist_raw}'"))?;
            if d < Decimal::ZERO {
                return Err("净距不能为负数".into());
            }
            Some(d)
        } else {
            None
        };
        let msg = format!(
            "已添加配合 [{}]: {} ↔ {}",
            kind.label(),
            a.name,
            b.name
        );
        self.mates.push(AssemblyMate {
            entity_a_id: a.id,
            entity_a_name: a.name.clone(),
            entity_b_id: b.id,
            entity_b_name: b.name.clone(),
            kind,
            distance_mm,
            suppressed: false,
        });
        Ok(msg)
    }
}

impl EngCraftDesktopApp {
    pub(super) fn assembly_ribbon(&mut self, ui: &mut Ui) {
        let demo_fly = self.demo_flyout_id.clone();
        let is_demo = |id: &str| demo_fly.as_deref() == Some(id);

        sw_ribbon_flyout_btn(
            ui,
            "fly_asm_ins",
            SwIcon::InsertComponent,
            "插入部件",
            false,
            is_demo("asm_ins"),
            |ui| {
                if ui.button("插入模块化水泵撬块 (MEP Skid)").clicked() {
                    self.spawn_industry_preset("mfg_pump_skid");
                }
                if ui.button("插入 DN200 管道组件 (SS316L)").clicked() {
                    self.create_swept_pipe_feature();
                }
                if ui.button("插入 Ø1400 缓冲罐 (Revolved)").clicked() {
                    self.create_revolved_tank_feature();
                }
                if ui.button("新建草图拉伸零件...").clicked() {
                    self.switch_module(ModuleId::Sketch);
                }
            },
        );
        sw_ribbon_flyout_btn(
            ui,
            "fly_asm_mate",
            SwIcon::AssemblyMates,
            "配合",
            false,
            is_demo("asm_mate"),
            |ui| {
                ui.label(
                    RichText::new("SOLIDWORKS 装配配合 (Mates)")
                        .strong()
                        .size(11.0)
                        .color(SW_BLUE),
                );
                ui.separator();
                for k in MateKind::ALL {
                    if ui
                        .selectable_label(self.assembly_state.draft_kind == k, k.label())
                        .clicked()
                    {
                        self.assembly_state.draft_kind = k;
                        self.left_pane_visible = true;
                        self.left_tab = LeftTab::PropertyMgr;
                        self.notify(format!("配合模式: {}", k.label()), false);
                    }
                }
            },
        );
        if sw_ribbon_btn(ui, SwIcon::LinearPattern, "线性阵列", false).clicked() {
            self.linear_pattern_selected();
        }
        if sw_ribbon_btn(ui, SwIcon::MirrorFeature, "镜像零件", false).clicked() {
            self.mirror_selected();
        }
        ui.separator();
        if sw_ribbon_btn(
            ui,
            SwIcon::FeaStress,
            "干涉检查",
            self.drawer_open && self.drawer_mode == DrawerMode::Assembly,
        )
        .clicked()
        {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.drawer_open = true;
            self.drawer_mode = DrawerMode::Assembly;
            self.recompute_all();
            let hard = self
                .constraints
                .clashes
                .iter()
                .filter(|c| c.severity == "HARD_CLASH")
                .count();
            self.notify(
                format!("干涉检查完成: 检出 {hard} 处硬碰撞 (i128 纳米精确包围盒)"),
                hard > 0,
            );
        }
        if sw_ribbon_btn(ui, SwIcon::ClearanceCheck, "间隙验证", false).clicked() {
            self.assembly_state.draft_kind = MateKind::Distance;
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.drawer_open = true;
            self.drawer_mode = DrawerMode::Assembly;
            self.notify("间隙验证 (Clearance): 管廊检修最小净距校验已就绪", false);
        }
        sw_ribbon_flyout_btn(
            ui,
            "fly_asm_exp",
            SwIcon::ExplodedView,
            "爆炸视图",
            self.vp.exploded_view,
            is_demo("asm_exp"),
            |ui| {
                if ui.button("展开爆炸视图 (含蓝色爆炸路径线)").clicked() {
                    self.vp.exploded_view = true;
                }
                if ui.button("解除爆炸 (恢复原位装配)").clicked() {
                    self.vp.exploded_view = false;
                }
            },
        );
        if sw_ribbon_btn(ui, SwIcon::SectionCut, "剖面检查", self.vp.section_view_enabled).clicked()
        {
            self.vp.section_view_enabled = !self.vp.section_view_enabled;
        }
        if sw_ribbon_btn(ui, SwIcon::RefPlane, "基准面", self.vp.show_ref_planes).clicked() {
            self.vp.show_ref_planes = !self.vp.show_ref_planes;
        }
        ui.separator();
        if sw_ribbon_btn(ui, SwIcon::QtoMeasure, "DfMA 40ft", false).clicked() {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.drawer_open = true;
            self.drawer_mode = DrawerMode::Assembly;
            self.notify("DfMA 模块化运输校验: 40ft 高柜包络尺寸校核已展开", false);
        }
        if sw_ribbon_btn(ui, SwIcon::BenchmarkGauge, "装配评估", false).clicked() {
            self.drawer_open = true;
            self.drawer_mode = DrawerMode::Assembly;
            self.notify(
                format!(
                    "装配可视化评估: 共 {} 个构件，{} 条配合，{} 处碰撞",
                    self.doc.entities.len(),
                    self.assembly_state.mates.len(),
                    self.constraints.clashes.len()
                ),
                false,
            );
        }
        if sw_ribbon_btn(ui, SwIcon::RebuildTrafficLight, "刷新装配", false).clicked() {
            self.recompute_all();
            self.notify("已完成精确 i128 碰撞与 DfMA 包络校验", false);
        }
    }

    pub(super) fn assembly_panel(&mut self, ui: &mut Ui) {
        Frame::none()
            .fill(Color32::from_rgb(233, 240, 250))
            .inner_margin(Margin::symmetric(6.0, 4.0))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("✓ 刷新校验").strong().color(SW_OK))
                        .clicked()
                    {
                        self.recompute_all();
                        self.notify("已完成精确 i128 装配碰撞与 DfMA 校验", false);
                    }
                    ui.label(RichText::new("Assembly 装配管理").strong().size(11.5));
                });
            });
        ui.add_space(4.0);

        let sel_ent = self
            .selected_id
            .and_then(|id| self.doc.entities.iter().find(|e| e.id == id).cloned());

        Self::group_box(ui, "1. 装配配合 (SOLIDWORKS Mates)", |ui| {
            let a_name = sel_ent
                .as_ref()
                .map(|e| e.name.clone())
                .unwrap_or_else(|| "请先选中构件 A".into());
            ui.label(RichText::new(format!("构件 A: {a_name}")).strong().size(10.5));

            let partner_count = self.doc.entities.len();
            if partner_count > 0 {
                self.assembly_state.draft_partner_idx =
                    self.assembly_state.draft_partner_idx.min(partner_count - 1);
                let b_name = self.doc.entities[self.assembly_state.draft_partner_idx]
                    .name
                    .clone();
                egui::ComboBox::from_id_salt("asm_partner_cb")
                    .width(235.0)
                    .selected_text(format!("构件 B: {b_name}"))
                    .show_ui(ui, |ui| {
                        for (idx, ent) in self.doc.entities.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.assembly_state.draft_partner_idx,
                                idx,
                                &ent.name,
                            );
                        }
                    });
            }

            egui::ComboBox::from_id_salt("asm_mate_kind_cb")
                .width(235.0)
                .selected_text(self.assembly_state.draft_kind.label())
                .show_ui(ui, |ui| {
                    for k in MateKind::ALL {
                        ui.selectable_value(&mut self.assembly_state.draft_kind, k, k.label());
                    }
                });

            if self.assembly_state.draft_kind == MateKind::Distance {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("净距 (mm):").size(10.5));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.assembly_state.draft_distance_mm)
                            .desired_width(90.0),
                    );
                });
            }

            if ui.button("+ 添加配合关系").clicked() {
                if let (Some(a), Some(b)) = (
                    sel_ent.as_ref(),
                    self.doc.entities.get(self.assembly_state.draft_partner_idx),
                ) {
                    let kind = self.assembly_state.draft_kind;
                    let dist = self.assembly_state.draft_distance_mm.clone();
                    match self.assembly_state.add_mate(a, b, kind, &dist) {
                        Ok(msg) => self.notify(msg, false),
                        Err(err) => self.notify(err, true),
                    }
                } else {
                    self.notify("请先选中构件 A", true);
                }
            }

            if !self.assembly_state.mates.is_empty() {
                ui.separator();
                let mut remove_idx: Option<usize> = None;
                for (idx, m) in self.assembly_state.mates.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut m.suppressed, "").on_hover_text("压缩/解除压缩配合");
                        let txt = if let Some(d) = m.distance_mm {
                            format!(
                                "{} ({d}mm): {} ↔ {}",
                                m.kind.label().split(' ').next().unwrap_or("配合"),
                                m.entity_a_name.chars().take(8).collect::<String>(),
                                m.entity_b_name.chars().take(8).collect::<String>()
                            )
                        } else {
                            format!(
                                "{}: {} ↔ {}",
                                m.kind.label().split(' ').next().unwrap_or("配合"),
                                m.entity_a_name.chars().take(8).collect::<String>(),
                                m.entity_b_name.chars().take(8).collect::<String>()
                            )
                        };
                        ui.label(
                            RichText::new(txt)
                                .size(10.0)
                                .color(if m.suppressed { SW_MUTED } else { SW_TEXT }),
                        );
                        if ui.small_button("×").clicked() {
                            remove_idx = Some(idx);
                        }
                    });
                }
                if let Some(i) = remove_idx {
                    self.assembly_state.mates.remove(i);
                }
            }
        });

        Self::group_box(ui, "2. 精确 i128 干涉碰撞检测", |ui| {
            let clashes = self.constraints.clashes.clone();
            if clashes.is_empty() {
                ui.label(RichText::new("✓ 零碰撞：所有构件精确 i128 包围盒无干涉").color(SW_OK).size(10.5));
            } else {
                let hard = clashes.iter().filter(|c| c.severity == "HARD_CLASH").count();
                ui.label(
                    RichText::new(format!("检出 {} 对相交（硬碰撞 {hard}）", clashes.len()))
                        .strong()
                        .color(if hard > 0 { SW_ERR } else { SW_BLUE })
                        .size(10.5),
                );
                let mut focus_id: Option<Uuid> = None;
                for c in clashes.iter().take(6) {
                    let lbl = format!(
                        "[{}] {} × {} ({} m³)",
                        if c.severity == "HARD_CLASH" { "硬碰" } else { "时序安全" },
                        c.entity_a_name.chars().take(10).collect::<String>(),
                        c.entity_b_name.chars().take(10).collect::<String>(),
                        c.overlap_volume_m3
                    );
                    if ui.selectable_label(false, RichText::new(lbl).size(10.0)).clicked() {
                        focus_id = Some(c.entity_a_id);
                    }
                }
                if let Some(id) = focus_id {
                    self.selected_id = Some(id);
                    self.notify("已定位碰撞构件", false);
                }
            }
        });

        Self::group_box(ui, "3. 爆炸视图与 DfMA 40ft 包络", |ui| {
            ui.checkbox(&mut self.vp.exploded_view, "展开爆炸视图 (Exploded View)");
            ui.checkbox(&mut self.vp.section_view_enabled, "剖面视图 (Section Cut)");
            ui.checkbox(&mut self.vp.show_ref_planes, "显示装配基准面");
            ui.separator();
            let dfma = &self.constraints.dfma_reports;
            if dfma.is_empty() {
                ui.label(RichText::new("当前无待校核的 DfMA 模块化构件").size(10.0).color(SW_MUTED));
            } else {
                for r in dfma.iter().take(4) {
                    let col = if r.fits_40ft_hc_container { SW_OK } else { SW_ERR };
                    let badge = if r.fits_40ft_hc_container { "✓ 40ft 合规" } else { "× 超限" };
                    ui.label(
                        RichText::new(format!("{badge} · {} ({}×{}×{} mm)", r.assembly_group, r.envelope_length_mm, r.envelope_width_mm, r.envelope_height_mm))
                            .size(10.0)
                            .color(col),
                    );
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
    fn assembly_state_adds_valid_mates_and_rejects_self_mate() {
        let mut st = AssemblyState::default();
        let doc = seed::build_seed_project();
        let a = &doc.entities[0];
        let b = &doc.entities[1];

        assert!(st.add_mate(a, a, MateKind::Coincident, "0").is_err());
        assert!(st.add_mate(a, b, MateKind::Distance, "-10").is_err());
        assert!(st.add_mate(a, b, MateKind::Distance, "850").is_ok());
        assert_eq!(st.mates.len(), 1);
        assert_eq!(st.mates[0].distance_mm, Some(dec!(850)));
    }
}
