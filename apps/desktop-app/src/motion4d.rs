use super::*;
mod activities;
mod imported_schedule;
mod external;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum ActuatorKind {
    #[default]
    LiftHoist,
    LinearSlide,
    RotarySpin,
    Oscillate,
}

impl ActuatorKind {
    pub(super) const ALL: [ActuatorKind; 4] = [
        ActuatorKind::LiftHoist,
        ActuatorKind::LinearSlide,
        ActuatorKind::RotarySpin,
        ActuatorKind::Oscillate,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            ActuatorKind::LiftHoist => "垂直吊装提升 (Lift/Hoist)",
            ActuatorKind::LinearSlide => "直线导轨往复 (Linear)",
            ActuatorKind::RotarySpin => "旋转马达驱动 (Rotary)",
            ActuatorKind::Oscillate => "摆动/开合机构 (Oscillate)",
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub(super) struct MotionActuator {
    pub(super) entity_name: String,
    pub(super) kind: ActuatorKind,
    pub(super) speed_spec: String,
    pub(super) stroke_spec: String,
    pub(super) enabled: bool,
}

#[derive(Debug, Clone)]
pub(super) struct Motion4DState {
    pub(super) activities:activities::ActivityUi,
    pub(super) external:external::ExternalUi,
    pub(super) actuators: Vec<MotionActuator>,
    pub(super) draft_kind: ActuatorKind,
    pub(super) draft_speed: String,
    pub(super) draft_stroke: String,
    pub(super) gravity_enabled: bool,
    pub(super) spring_k_kn_m: String,
    pub(super) loaded_entity_id: Option<Uuid>,
    draft_pred: Vec<Uuid>,
    draft_lag: i32,
    pub(super) draft_start_day: String,
    pub(super) draft_end_day: String,
    pub(super) draft_phase: String,
    pub(super) draft_is_temp: bool,
    pub(super) keyframes: Vec<(i32, String)>,
}

impl Default for Motion4DState {
    fn default() -> Self {
        Self {
            activities:Default::default(),external:Default::default(),
            actuators:Vec::new(),
            draft_kind: ActuatorKind::LiftHoist,
            draft_speed: "0.5 m/s".into(),
            draft_stroke: "3000 mm".into(),
            gravity_enabled: true,
            spring_k_kn_m: "120".into(),
            loaded_entity_id: None,
            draft_pred: Vec::new(),
            draft_lag: 0,
            draft_start_day: "1".into(),
            draft_end_day: "30".into(),
            draft_phase: "Phase 1".into(),
            draft_is_temp: false,
            keyframes:Vec::new(),
        }
    }
}

impl Motion4DState {
    pub(super) fn parse_schedule(start_raw: &str, end_raw: &str) -> Result<(i32, i32), String> {
        let s: i32 = start_raw
            .trim()
            .parse()
            .map_err(|_| format!("开工日必须为整数: '{start_raw}'"))?;
        let e: i32 = end_raw
            .trim()
            .parse()
            .map_err(|_| format!("完工日必须为整数: '{end_raw}'"))?;
        if s < 1 || e < s {
            return Err("工期必须满足 1 <= 开工日 <= 完工日".into());
        }
        Ok((s, e))
    }

    /// Explicit compatibility timing reference, never an imported construction plan.
    pub(super) fn export_schedule_csv(entities: &[EngineeringEntity]) -> String {
        let mut csv=String::from("ReferenceScope,PBS,Entity,Phase,StartDay,EndDay,DurationDays,Temporary\n");
        let esc=|v:&str|{let v=if v.trim_start().starts_with(['=','+','-','@']){format!("'{v}")}else{v.to_owned()};format!("\"{}\"",v.replace('"',"\"\""))};
        for e in entities{
            let pbs=e.classification.pbs().map(|p|p.full_code()).unwrap_or("DRAFT".into());
            let dur=(i64::from(e.time.end_day)-i64::from(e.time.start_day)+1).max(1);
            csv+=&format!("LEGACY_COMPONENT_TIMING_NOT_IMPORTED_PLAN,{},{},{},{},{},{},{}\n",esc(&pbs),esc(&e.name),esc(&e.time.phase_label),e.time.start_day,e.time.end_day,dur,e.time.is_temporary);
        }
        csv
    }
}

impl EngCraftDesktopApp {
    pub(super) fn motion4d_sync_selected(&mut self) {
        if self.selected_id != self.motion4d_state.loaded_entity_id {
            self.motion4d_state.loaded_entity_id = self.selected_id;
            if let Some(ent) = self
                .selected_id
                .and_then(|id| self.doc.entities.iter().find(|e| e.id == id))
            {
                self.motion4d_state.draft_pred = ent.time.predecessors.clone();
                self.motion4d_state.draft_lag = ent.time.lag_days;
                self.motion4d_state.draft_start_day = ent.time.start_day.to_string();
                self.motion4d_state.draft_end_day = ent.time.end_day.to_string();
                self.motion4d_state.draft_phase = ent.time.phase_label.clone();
                self.motion4d_state.draft_is_temp = ent.time.is_temporary;
            }
        }
    }

    pub(super) fn motion4d_ribbon(&mut self, ui: &mut Ui) {
        if self.external_mode(){self.external_ribbon(ui);return;}
        if self.activity_mode(){self.activity_ribbon(ui);return;}

        let play_lbl = if self.playing_4d {
            "暂停4D"
        } else {
            "播放4D"
        };
        if sw_ribbon_btn(ui, if self.playing_4d{SwIcon::Pause}else{SwIcon::Play}, play_lbl, self.playing_4d).clicked() {
            if self.active_day.is_none()
                || self.active_day.unwrap_or(0) >= self.constraints.total_schedule_days
            {
                self.active_day = Some(1);
            }
            self.playing_4d = !self.playing_4d;
            self.drawer_open = true;
            self.drawer_mode = DrawerMode::Motion4D;
        }
        if sw_ribbon_btn(ui, SwIcon::RuleBolt, "步进+10天", false).clicked() {
            let max_d = self.constraints.total_schedule_days.max(1);
            let next = (self.active_day.unwrap_or(0) + 10).min(max_d);
            self.active_day = Some(next);
            self.drawer_open = true;
            self.drawer_mode = DrawerMode::Motion4D;
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::RebuildTrafficLight,
            "全周期",
            self.active_day.is_none(),
        )
        .clicked()
        {
            self.playing_4d = false;
            self.active_day = None;
        }
        if sw_ribbon_btn(ui, SwIcon::KeyframeDiamond, "关键帧", false).clicked() {
            let d = self
                .active_day
                .unwrap_or(30)
                .clamp(1, self.constraints.total_schedule_days.max(1));
            self.active_day = Some(d);
            let note = format!("Day {d} 施工与动作节点");
            let frames = &mut self.motion4d_state.keyframes;
            if !frames.iter().any(|(day, _)| *day == d) {
                frames.push((d, note));
                frames.sort_by_key(|(day, _)| *day);
            }
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.notify(format!("旧构件时段会话书签: 已记录 Day {d} 节点快照"), false);
        }
        ui.separator();
        if sw_ribbon_btn(ui, SwIcon::MotorActuator, "马达驱动", false).clicked() {
            let target = self
                .selected_id
                .and_then(|id| self.doc.entities.iter().find(|e| e.id == id))
                .map(|e| e.name.clone())
                .unwrap_or_else(|| "Selected Equipment".into());
            self.motion4d_state.actuators.push(MotionActuator {
                entity_name: target.clone(),
                kind: self.motion4d_state.draft_kind,
                speed_spec: self.motion4d_state.draft_speed.clone(),
                stroke_spec: self.motion4d_state.draft_stroke.clone(),
                enabled: true,
            });
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.notify(
                format!(
                    "已为 [{target}] 添加设备动作驱动 ({})",
                    self.motion4d_state.draft_kind.label()
                ),
                false,
            );
        }
        if sw_ribbon_btn(ui, SwIcon::SpringDamper, "弹簧阻尼", false).clicked() {
            self.notify(
                format!(
                    "参数记录（未求解）： k={} kN/m 隔振器",
                    self.motion4d_state.spring_k_kn_m
                ),
                false,
            );
        }
        if sw_ribbon_btn(
            ui,
            SwIcon::SimLoad,
            "重力场",
            self.motion4d_state.gravity_enabled,
        )
        .clicked()
        {
            self.motion4d_state.gravity_enabled = !self.motion4d_state.gravity_enabled;
            self.notify(
                format!(
                    "未执行动力学模板的重力开关 (g=-9.81 m/s²): {}",
                    if self.motion4d_state.gravity_enabled {
                        "已启用"
                    } else {
                        "已关闭"
                    }
                ),
                false,
            );
        }
        if sw_ribbon_btn(ui, SwIcon::AssemblyMates, "3D接触", false).clicked() {
            self.drawer_open = true;
            self.drawer_mode = DrawerMode::Assembly;
        }
        ui.separator();
        if sw_ribbon_btn(
            ui,
            SwIcon::ParetoChart,
            "5D S曲线",
            self.drawer_open && self.drawer_mode == DrawerMode::Motion4D,
        )
        .clicked()
        {
            self.drawer_open = true;
            self.drawer_mode = DrawerMode::Motion4D;
        }
        if sw_ribbon_btn(ui, SwIcon::BenchmarkGauge, "关键路径", false).clicked() {
            self.drawer_open = true;
            self.drawer_mode = DrawerMode::Motion4D;
            self.schedule_action(false);
        }
        if sw_ribbon_btn(ui, SwIcon::ExplodedView, "吊装拆解", self.vp.exploded_view).clicked()
        {
            self.vp.exploded_view = !self.vp.exploded_view;
        }
        ui.separator();
        if sw_ribbon_btn(ui, SwIcon::ExportArrow, "施工计划来源 / 旧构件时段", false).clicked() {
            self.export_schedule_reference();
        }
        if sw_ribbon_btn(ui, SwIcon::ExportArrow, "MuJoCo 静态可视包络（无碰撞）", false).clicked() {
            self.export_format("mjcf-envelope");
        }
    }

    pub(super) fn motion4d_panel(&mut self, ui: &mut Ui) {
        if self.external_mode(){self.external_panel(ui);return;}
        if crate::icons::action_button(ui,crate::icons::SwIcon::Previous,"返回施工模拟 / 碰撞检测",true,false).clicked(){self.motion4d_state.external.mode=true;self.motion4d_state.activities.mode=false;self.playing_4d=false;return;}
        let was=self.motion4d_state.activities.mode;
        ui.horizontal(|ui|{ui.selectable_value(&mut self.motion4d_state.activities.mode,false,crate::localize::tr(ui.ctx(),"旧构件时段"));ui.selectable_value(&mut self.motion4d_state.activities.mode,true,crate::localize::tr(ui.ctx(),"独立活动排程"));});
        if was!=self.motion4d_state.activities.mode{self.active_day=None;self.playing_4d=false;self.vp.fit_next=true;}
        if self.activity_mode(){self.activity_panel(ui);return;}
        ui.small(crate::localize::tr(ui.ctx(),"旧构件时段保留原同日交接逻辑；独立活动计划另使用载明的日历日定义。设备动作仅参数记录，未执行动力学。"));

        ui.collapsing(crate::localize::tr(ui.ctx(),"施工时段实体干涉与候选"), |ui| {
            let mut count = 0;
            for c in self
                .constraints
                .clashes
                .iter()
                .filter(|c| c.severity == "HARD_CLASH")
            {
                count += 1;
                ui.label(crate::localize::tr_message(ui.ctx(),format!("{} · 重叠或上界 {} m³",crate::localize::tr(ui.ctx(),c.basis.label()),c.overlap_volume_m3)));
                for (id, name) in [
                    (c.entity_a_id, &c.entity_a_name),
                    (c.entity_b_id, &c.entity_b_name),
                ] {
                    if ui
                        .selectable_label(self.selected_id == Some(id), name)
                        .clicked()
                    {
                        self.selected_id = Some(id);
                        self.playing_4d = false;
                        self.active_day = None;
                        self.vp.fit_next = true;
                    }
                }
            }
            if count == 0 {
                ui.label(crate::localize::tr(ui.ctx(),"未检测到干涉/候选"));
            }
        });
        self.motion4d_sync_selected();
        let max_day = self.constraints.total_schedule_days.max(1);

        Frame::none()
            .fill(Color32::from_rgb(233, 240, 250))
            .inner_margin(Margin::symmetric(6.0, 4.0))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if crate::icons::action_button_target(ui,if self.playing_4d{SwIcon::Pause}else{SwIcon::Play},if self.playing_4d{"暂停4D"}else{"播放4D"},"",crate::localize::tr(ui.ctx(),if self.playing_4d{"‖ 暂停"}else{"▶ 播放"}),true,self.playing_4d)
                        .clicked()
                    {
                        if self.active_day.is_none() || self.active_day.unwrap_or(0) >= max_day {
                            self.active_day = Some(1);
                        }
                        self.playing_4d = !self.playing_4d;
                    }
                    if crate::icons::action_button(ui,crate::icons::SwIcon::RebuildTrafficLight,"全周期",true,false).clicked() {
                        self.playing_4d = false;
                        self.active_day = None;
                    }
                    ui.label(RichText::new(crate::localize::tr(ui.ctx(),"4D 动作与进度")).strong().size(11.5));
                });
            });
        ui.add_space(4.0);

        // 1. Timeline Scrubber & Mini Gantt Chart
        Self::group_box(ui, crate::localize::tr(ui.ctx(),"1. 时间轴与甘特图 (Gantt Playback)"), |ui| {
            let mut cur = self.active_day.unwrap_or(max_day);
            let resp = ui.add(
                egui::Slider::new(&mut cur, 1..=max_day)
                    .prefix("Day ")
                    .text(crate::localize::tr_message(ui.ctx(),format!("/ {max_day} 天"))),
            );
            if resp.changed() {
                self.active_day = Some(cur);
                self.playing_4d = false;
            }

            ui.horizontal_wrapped(|ui| {
                ui.label(crate::localize::tr(ui.ctx(),"关键帧"));
                for (day, note) in &self.motion4d_state.keyframes {
                    if *day <= max_day
                        && ui
                            .selectable_label(self.active_day == Some(*day), format!("D{day}"))
                            .on_hover_text(note)
                            .clicked()
                    {
                        self.active_day = Some(*day);
                        self.playing_4d = false;
                    }
                }
            });
            ui.horizontal(|ui| {
                for (label, step) in [("前一天", -1), ("后一天", 1)] {
                    let next = cur.saturating_add(step).clamp(1, max_day);
                    if crate::icons::action_button(ui,if step<0{SwIcon::Previous}else{SwIcon::StepForward},label,cur!=next,false)
                        .clicked()
                    {
                        self.active_day = Some(next);
                        self.playing_4d = false;
                    }
                }
            });

            // Compact visual Gantt bars for project entities
            let mut clicked_id: Option<Uuid> = None;
            let bar_w = (ui.available_width() - 95.0).max(80.0);
            let entities_snap: Vec<(Uuid, String, i32, i32, bool)> = self
                .doc
                .entities
                .iter()
                .take(8)
                .map(|e| {
                    (
                        e.id,
                        e.name.clone(),
                        e.time.start_day,
                        e.time.end_day,
                        e.time.is_temporary,
                    )
                })
                .collect();

            for (eid, name, s_day, e_day, is_temp) in &entities_snap {
                ui.horizontal(|ui| {
                    let short: String = name.chars().take(10).collect();
                    let selected = self.selected_id == Some(*eid);
                    if ui
                        .selectable_label(selected, RichText::new(short).size(9.5))
                        .clicked()
                    {
                        clicked_id = Some(*eid);
                    }
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 12.0), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(rect, 2.0, Color32::from_rgb(236, 240, 246));
                    let f0 = ((*s_day - 1).max(0) as f32 / max_day as f32).clamp(0.0, 1.0);
                    let f1 = (*e_day as f32 / max_day as f32).clamp((f0 + 0.03).min(1.0), 1.0);
                    let x0 = rect.left() + f0 * rect.width();
                    let x1 = rect.left() + f1 * rect.width();
                    let bar_col = if *is_temp {
                        Color32::from_rgb(234, 138, 36)
                    } else if cur >= *e_day {
                        SW_OK
                    } else if cur >= *s_day {
                        SW_BLUE
                    } else {
                        Color32::from_rgb(165, 176, 190)
                    };
                    p.rect_filled(
                        egui::Rect::from_min_max(
                            egui::pos2(x0, rect.top() + 1.5),
                            egui::pos2(x1, rect.bottom() - 1.5),
                        ),
                        2.0,
                        bar_col,
                    );
                    let play_x =
                        rect.left() + (cur as f32 / max_day as f32).clamp(0.0, 1.0) * rect.width();
                    p.line_segment(
                        [
                            egui::pos2(play_x, rect.top()),
                            egui::pos2(play_x, rect.bottom()),
                        ],
                        Stroke::new(1.2_f32, SW_ERR),
                    );
                });
            }
            if let Some(id) = clicked_id {
                self.selected_id = Some(id);
                self.motion4d_sync_selected();
            }
            ui.horizontal(|ui| {
                if crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"施工计划来源 / 旧构件时段",true,false).clicked() {
                    self.export_schedule_reference();
                }
                if crate::icons::action_button(ui,crate::icons::SwIcon::BenchmarkGauge,"预览关键路径",true,false).clicked() {
                    self.schedule_action(false);
                }
                if ui
                    .small_button("按依赖重排全部工期")
                    .on_hover_text(crate::localize::tr(ui.ctx(),"保留各任务时长，独立任务从第 1 天并行开始"))
                    .clicked()
                {
                    self.schedule_action(true);
                }
            });
        });

        // 2. Construction Sequence Editor for Selected Entity
        Self::group_box(ui, crate::localize::tr(ui.ctx(),"2. 施工时序编排 (选中构件)"), |ui| {
            let sel_name = self
                .selected_id
                .and_then(|id| self.doc.entities.iter().find(|e| e.id == id))
                .map(|e| e.name.clone())
                .unwrap_or_else(|| crate::localize::tr(ui.ctx(),"未选中构件").into());
            ui.label(
                RichText::new(crate::localize::tr_message(ui.ctx(),format!("构件: {sel_name}")))
                    .strong()
                    .size(10.5),
            );
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::localize::tr(ui.ctx(),"开工 Day:")).size(10.0));
                ui.add(
                    egui::TextEdit::singleline(&mut self.motion4d_state.draft_start_day)
                        .desired_width(45.0),
                );
                ui.label(RichText::new(crate::localize::tr(ui.ctx(),"完工 Day:")).size(10.0));
                ui.add(
                    egui::TextEdit::singleline(&mut self.motion4d_state.draft_end_day)
                        .desired_width(45.0),
                );
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::localize::tr(ui.ctx(),"阶段标签:")).size(10.0));
                ui.add(
                    egui::TextEdit::singleline(&mut self.motion4d_state.draft_phase)
                        .desired_width(135.0),
                );
            });
            ui.checkbox(
                &mut self.motion4d_state.draft_is_temp,
                crate::localize::tr(ui.ctx(),"临时设施（完工日自动拆除）"),
            );
            let draft = &mut self.motion4d_state;
            ui.menu_button(
                crate::localize::tr_message(ui.ctx(),format!("前置任务（{}）", draft.draft_pred.len())),
                |ui| {
                    if crate::icons::action_button(ui,crate::icons::SwIcon::Trash,"清空前置任务",true,false).clicked() {
                        draft.draft_pred.clear();
                    }
                    egui::ScrollArea::vertical()
                        .max_height(240.)
                        .show(ui, |ui| {
                            for e in &self.doc.entities {
                                if Some(e.id) == self.selected_id {
                                    continue;
                                }
                                let mut checked = draft.draft_pred.contains(&e.id);
                                if ui
                                    .checkbox(
                                        &mut checked,
                                        format!(
                                            "{} · {} · {}",
                                            e.storey,
                                            e.name,
                                            e.id.simple().to_string().get(..8).unwrap()
                                        ),
                                    )
                                    .changed()
                                {
                                    if checked {
                                        draft.draft_pred.push(e.id)
                                    } else {
                                        draft.draft_pred.retain(|id| *id != e.id)
                                    }
                                }
                            }
                        });
                },
            );
            ui.horizontal(|ui| {
                ui.label(crate::localize::tr(ui.ctx(),"交接滞后（天）"));
                ui.add(egui::DragValue::new(&mut draft.draft_lag))
                    .on_hover_text(crate::localize::tr(ui.ctx(),"0 为同日交接，1 为次日，负数允许搭接"));
            });
            if crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"✓ 应用工期并重算 5D",true,false).clicked() {
                match self.commit_task() {
                    Ok(text) => self.notify(text, false),
                    Err(err) => self.notify(err, true),
                }
            }
        });

        // 3. Manufacturing Equipment Motion Actuators
        Self::group_box(ui, crate::localize::tr(ui.ctx(),"3. 设备动作参数记录（未运行外部动力学）"), |ui| {
            egui::ComboBox::from_id_salt("m4d_act_kind_cb")
                .width(235.0)
                .selected_text(crate::localize::tr(ui.ctx(),self.motion4d_state.draft_kind.label()))
                .show_ui(ui, |ui| {
                    for k in ActuatorKind::ALL {
                        ui.selectable_value(&mut self.motion4d_state.draft_kind, k, crate::localize::tr(ui.ctx(),k.label()));
                    }
                });
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::localize::tr(ui.ctx(),"速度:")).size(10.0));
                ui.add(
                    egui::TextEdit::singleline(&mut self.motion4d_state.draft_speed)
                        .desired_width(68.0),
                );
                ui.label(RichText::new(crate::localize::tr(ui.ctx(),"行程:")).size(10.0));
                ui.add(
                    egui::TextEdit::singleline(&mut self.motion4d_state.draft_stroke)
                        .desired_width(68.0),
                );
            });
            if crate::icons::action_button(ui,crate::icons::SwIcon::MotorActuator,"+ 为选中设备添加动作驱动",true,false).clicked() {
                let target = self
                    .selected_id
                    .and_then(|id| self.doc.entities.iter().find(|e| e.id == id))
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| "Equipment".into());
                self.motion4d_state.actuators.push(MotionActuator {
                    entity_name: target.clone(),
                    kind: self.motion4d_state.draft_kind,
                    speed_spec: self.motion4d_state.draft_speed.clone(),
                    stroke_spec: self.motion4d_state.draft_stroke.clone(),
                    enabled: true,
                });
                self.notify(format!("已添加设备动作驱动: {target}"), false);
            }
            let mut rem: Option<usize> = None;
            for (idx, act) in self.motion4d_state.actuators.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut act.enabled, "");
                    ui.label(
                        RichText::new(format!(
                            "{} · {} ({})",
                            act.entity_name.chars().take(12).collect::<String>(),
                            act.speed_spec,
                            act.stroke_spec
                        ))
                        .size(9.5),
                    );
                    if crate::icons::action_button(ui,SwIcon::Trash,"移除动作驱动",true,false).clicked() {
                        rem = Some(idx);
                    }
                });
            }
            if let Some(i) = rem {
                self.motion4d_state.actuators.remove(i);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion4d_schedule_validation_and_csv_export() {
        assert_eq!(Motion4DState::parse_schedule("5", "20"), Ok((5, 20)));
        assert!(Motion4DState::parse_schedule("25", "10").is_err());
        assert!(Motion4DState::parse_schedule("0", "10").is_err());

        let doc = seed::build_seed_project();
        let csv = Motion4DState::export_schedule_csv(&doc.entities);
        assert!(csv.starts_with("ReferenceScope,PBS,Entity,Phase,StartDay,EndDay,DurationDays,Temporary\n"));assert!(csv.contains("LEGACY_COMPONENT_TIMING_NOT_IMPORTED_PLAN"));
        assert!(csv.lines().count() > 5);
    }
}

impl EngCraftDesktopApp {
    fn commit_task(&mut self) -> Result<String, String> {
        let id = self.selected_id.ok_or("请先选择构件")?;
        let i = self
            .doc
            .entities
            .iter()
            .position(|e| e.id == id)
            .ok_or("构件已不存在")?;
        let draft = &self.motion4d_state;
        if draft.loaded_entity_id != Some(id) {
            return Err("选择已变化，请重新加载工期".into());
        }
        if self.doc.entities[i].locked_by.is_some() {
            return Err("当前构件已锁定".into());
        }
        let (s, f) = Motion4DState::parse_schedule(&draft.draft_start_day, &draft.draft_end_day)?;
        let mut candidate = self.doc.entities[i].time.clone();
        candidate.start_day = s;
        candidate.end_day = f;
        candidate.phase_label = draft.draft_phase.clone();
        candidate.is_temporary = draft.draft_is_temp;
        candidate.lag_days = draft.draft_lag;
        candidate.predecessors = draft.draft_pred.clone();
        if candidate == self.doc.entities[i].time {
            return Ok("工期未变化".into());
        }
        let previous = std::mem::replace(&mut self.doc.entities[i].time, candidate);
        if let Err(e) = schedule::plan(&self.doc.entities) {
            self.doc.entities[i].time = previous;
            return Err(e);
        }
        let before = self.cost.grand_total_incl_tax;
        self.recompute_all();
        let conflicts = self
            .constraints
            .checks
            .iter()
            .any(|c| c.id == "chk-4d-sequence" && !c.passed);
        Ok(format!(
            "工期 D{s}–D{f} · 含税变动 {} {}{}",
            self.cost.currency.code(),
            self.cost.grand_total_incl_tax - before,
            if conflicts {
                " · 存在交接冲突，请预览关键路径"
            } else {
                ""
            }
        ))
    }
}

#[test]
fn task_edit_rolls_back_cycle_and_updates_schedule() {
    let mut a = EngCraftDesktopApp::initial();
    let id = a.doc.entities[0].id;
    a.selected_id = Some(id);
    a.motion4d_sync_selected();
    let old = a.doc.entities[0].time.clone();
    let rev = a.doc.revision;
    a.motion4d_state.draft_pred = vec![id];
    assert!(a.commit_task().is_err());
    assert_eq!(a.doc.entities[0].time, old);
    assert_eq!(a.doc.revision, rev);
    a.motion4d_state.draft_pred.clear();
    a.motion4d_state.draft_phase = "A,\"B\"".into();
    a.commit_task().unwrap();
    assert!(Motion4DState::export_schedule_csv(&a.doc.entities).contains("\"A,\"\"B\"\"\""));
    assert_eq!(a.doc.revision, rev + 1);
}
