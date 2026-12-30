use super::*;
type Note = (Option<Uuid>, String);
pub(super) struct Review {
    revision: u32,
    rows: [Vec<Note>; 12],
    module: usize,
}
impl Review {
    pub(super) fn csv(&self) -> String {
        let mut out = String::from("\u{feff}Revision,Module,Status,Entity,Detail\r\n");
        for (i, notes) in self.rows.iter().enumerate() {
            let prefix = format!("{},{:02} {}", self.revision, i + 1, workflow::STEPS[i].0);
            if notes.is_empty() {
                out += &format!("{prefix},未发现异常,,\r\n")
            }
            for (id, text) in notes {
                let guard = if text.trim_start().starts_with(['=', '+', '-', '@']) {
                    "'"
                } else {
                    ""
                };
                out += &format!(
                    "{prefix},待复核,{},\"{guard}{}\"\r\n",
                    id.map(|id| id.to_string()).unwrap_or_default(),
                    text.replace('"', "\"\"")
                );
            }
        }
        out
    }
}
impl EngCraftDesktopApp {
    pub(super) fn run_review(&mut self) {
        let mut r = Review {
            revision: self.doc.revision,
            rows: Default::default(),
            module: self.doc.workflow.current.min(11),
        };
        let rows = &mut r.rows;
        let items = &self.doc.entities;
        let mut ids = HashSet::new();
        let mut profiles = HashSet::new();
        if let Some(reason) = self.profile_problem() {
            rows[0].push((None, reason));
        }
        let snapshot = self.export_snapshot();
        if snapshot.sketches.is_empty() {
            rows[0].push((None, "无已保存草图，请确认是否直接使用导入模型".into()))
        }
        if self.pending_sketch_edit() || self.sketch_has_draft() {
            rows[0].push((None, "有未提交草图操作".into()))
        }
        for s in &snapshot.sketches {
            if !profiles.insert(&s.id)
                || s.points.len() < 2
                || s.closed && (s.points.len() < 3 || s.area_m2() == Decimal::ZERO)
            {
                rows[0].push((None, format!("{} · 检查重复编号、点数或零面积轮廓", s.name)));
            }
        }
        if self.unconfirmed_feature() {
            rows[1].push((None, "有未确认特征".into()))
        }
        // The current net quantity may still be measurable, but a stale
        // source or historical predecessor is not an accepted model.
        for f in &self.doc.model_features {
            if f.applied {
                if let Some(reason)=&f.review_reason {
                    rows[1].push((f.outputs.first().map(|o|o.entity_id),format!("{} · v{} · {}",f.title,f.version,reason)));
                }
            }
        }
        if items.is_empty() {
            for i in [1, 2, 3, 5] {
                rows[i].push((None, "没有可供检查的构件".into()))
            }
        }
        let mut codes = HashSet::new();
        let by_id: BTreeMap<_, _> = items.iter().map(|e| (e.id, e)).collect();
        for e in items {
            let note = |s: &str| (Some(e.id), format!("{} · {s}", e.name));
            if let Err(reason) = cad::check_body(e) {
                rows[1].push(note(reason))
            }
            if !ids.insert(e.id) {
                rows[1].push(note("构件 ID 重复"))
            }
            if [e.dims.length, e.dims.width, e.dims.height]
                .iter()
                .any(|v| v.as_nm() <= 0)
                || eng_core::ExactBBox3D::from_origin_and_dims(e.origin, e.dims).is_err()
            {
                rows[1].push(note("尺寸或坐标无效"))
            }
            match e.classification.pbs() {
                None => rows[3].push(note("未赋 PBS/CBS")),
                Some(p) => {
                    if !codes.insert(p.full_code()) {
                        rows[3].push(note("PBS 编码重复"))
                    }
                }
            }
            if e.property_id
                .as_ref()
                .and_then(|id| self.doc.property_library.get(id))
                .is_none()
            {
                rows[3].push(note("缺少有效材料档案"))
            }
            for id in &e.time.predecessors {
                if let Some(pred) = by_id.get(id) {
                    if i64::from(e.time.start_day)
                        < i64::from(pred.time.end_day) + i64::from(e.time.lag_days)
                    {
                        rows[6].push(note(&format!("开工早于 {} 的交接日", pred.name)))
                    }
                }
            }
        }
        for text in self.sheet_issues() {
            rows[2].push((None, text))
        }
        match &self.sim_result {
            None => rows[4].push((None, "未运行当前修订算例".into())),
            Some(s) => {
                if !ids.contains(&s.entity_id) || Some(s.entity_id) != self.selected_id {
                    rows[4].push((None, "算例结果与当前选择不匹配".into()))
                }
                if !s.passed {
                    rows[4].push((Some(s.entity_id), "算例超出限值".into()))
                }
            }
        }
        for m in self.doc.mates.iter().filter(|m| !m.suppressed) {
            if m.entity_a_id == m.entity_b_id
                || !ids.contains(&m.entity_a_id)
                || !ids.contains(&m.entity_b_id)
            {
                rows[5].push((None, "装配配合引用无效".into()))
            } else {
                let a = by_id[&m.entity_a_id];
                let b = by_id[&m.entity_b_id];
                let reason=match crate::assembly::mate_status(a,b,m){Ok(_)=>continue,Err(reason)=>reason};
                rows[5].push((Some(a.id), format!("{} ↔ {} · {reason}", a.name, b.name)))
            }
        }
        for c in &self.constraints.clashes {
            if c.severity == "HARD_CLASH" {
                rows[5].push((
                    Some(c.entity_a_id),
                    format!("{} · {} 与 {}",c.basis.label(),c.entity_a_name,c.entity_b_name),
                ))
            }
        }
        for issue in self.instance_review_issues(){rows[5].push((None,issue));}
        for issue in self.activity_review_issues(){rows[6].push((None,issue));}
        for issue in self.external_review_issues(){rows[6].push((None,issue));}
        if let Err(e) = schedule::plan(items) {
            rows[6].push((None, e))
        }
        if self.qto.lines.is_empty() {
            rows[7].push((None, "没有算量行".into()))
        }
        for id in &self.qto.unclassified_draft_ids {
            rows[7].push((Some(*id), "未赋码草稿未纳入计量".into()))
        }
        for issue in self.qto.geometry_issues.iter().chain(self.qto.material_issues.iter()){rows[7].push((None,issue.clone()));}
        for issue in &self.cost.pricing_issues{rows[8].push((None,issue.clone()));}
        let mut quantities = BTreeMap::new();
        for q in &self.qto.lines {
            if quantities.insert((q.entity_id, &q.line_id), q).is_some()
                || !ids.contains(&q.entity_id)
                || q.billable_quantity < Decimal::ZERO
                || q.unit.trim().is_empty()
            {
                rows[7].push((
                    Some(q.entity_id),
                    format!("{} · 检查计量行、单位或数量", q.line_id),
                ));
            }
        }
        if self.cost.boq_lines.is_empty() {
            rows[8].push((None, "没有计价行".into()))
        }
        let mut total = Decimal::ZERO;
        for b in &self.cost.boq_lines {
            let q = quantities.remove(&(b.entity_id, &b.line_id));
            if !q.is_some_and(|q| {
                q.unit == b.unit
                    && q.billable_quantity == b.billable_quantity
                    && q.cbs_code == b.cbs_code
            }) {
                rows[8].push((
                    Some(b.entity_id),
                    format!("{} · BOQ 与算量来源不符", b.line_id),
                ));
            }
            if b.composite_unit_rate <= Decimal::ZERO
                || b.billable_quantity
                    .checked_mul(b.composite_unit_rate)
                    .map(|v| {
                        v.round_dp_with_strategy(
                            2,
                            rust_decimal::RoundingStrategy::MidpointAwayFromZero,
                        )
                    })
                    != Some(b.line_total)
            {
                rows[8].push((Some(b.entity_id), format!("{} · 复核单价和合价", b.line_id)));
            }
            total += b.line_total;
        }
        for q in quantities.values() {
            rows[8].push((Some(q.entity_id), format!("{} · 缺少计价行", q.line_id)))
        }
        if total != self.cost.direct_cost_total {
            rows[9].push((
                None,
                format!(
                    "BOQ 合计 {total} 与直接费 {} 不符",
                    self.cost.direct_cost_total
                ),
            ))
        }
        for c in &self.constraints.checks {
            if !c.passed {
                rows[9].push((
                    None,
                    format!("{} · {} / {}", c.title, c.actual_value, c.threshold),
                ))
            }
        }
        if !self.vo_report.as_ref().is_some_and(|v| {
            v.baseline_revision == self.baseline.revision && v.revised_revision == self.doc.revision
        }) {
            rows[10].push((None, "请按当前基准与修订执行变更核算".into()))
        }
        if let Some(s) = self.sync.review_version(&self.doc.project_id) {
            rows[11].push((None, s))
        }
        self.manager.review = Some(r);
    }

    pub(super) fn review_window(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.manager.review.take() else {
            return;
        };
        let mut open = true;
        let mut refresh = false;
        let mut go = false;
        let mut locate = None;
        egui::Window::new(crate::localize::tr(ctx,"12 模块验收")).id(egui::Id::new("review-window"))
            .open(&mut open)
            .default_width(550.)
            .show(ctx, |ui| {
                ui.label(crate::localize::tr_message(ui.ctx(),format!(
                    "R{} 检查快照 · 共 {} 项待复核 · 切换选择或协同状态后请重新检查",
                    r.revision,
                    r.rows.iter().map(Vec::len).sum::<usize>()
                )));
                refresh = ui.button(crate::localize::tr(ui.ctx(),"重新检查")).clicked();
                if r.revision != self.doc.revision {
                    ui.colored_label(SW_ERR, crate::localize::tr(ui.ctx(),"工程已修改，请重新检查"));
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    for (i, notes) in r.rows.iter().enumerate() {
                        if ui
                            .selectable_label(
                                i == r.module,
                                format!("{} ({})",crate::localize::module_label(ModuleId::ALL[i],self.ui_lang),notes.len()),
                            )
                            .clicked()
                        {
                            r.module = i
                        }
                    }
                });
                ui.horizontal(|ui| {
                    go = ui.button(crate::localize::tr(ui.ctx(),"进入该模块")).clicked();
                    if ui.button(crate::localize::tr(ui.ctx(),"导出全部验收 CSV")).clicked() {
                        self.save_export_file(
                            &format!("review-r{}.csv", r.revision),
                            r.csv().as_bytes(),
                        );
                    }
                });
                if r.rows[r.module].is_empty() {
                    ui.label(crate::localize::tr(ui.ctx(),"本轮自动检查未发现异常，仍需人工复核。"));
                }
                egui::ScrollArea::vertical()
                    .max_height(340.)
                    .show(ui, |ui| {
                        for (id, text) in &r.rows[r.module] {
                            ui.horizontal_wrapped(|ui| {
                                if let Some(id) = id {
                                    if ui.small_button(crate::localize::tr(ui.ctx(),"定位")).clicked() {
                                        locate = Some(*id)
                                    }
                                }
                                let localized=id.and_then(|id|self.doc.entities.iter().find(|e|e.id==id)).and_then(|e|text.strip_prefix(&e.name).and_then(|s|s.strip_prefix(" · ")).map(|reason|format!("{} · {}",e.name,crate::localize::tr_engine(ui.ctx(),reason)))).unwrap_or_else(||crate::localize::tr_engine(ui.ctx(),text));
                                ui.label(localized);
                            });
                        }
                    });
            });
        if go {
            self.navigate(ModuleId::ALL[r.module]);
        }
        if let Some(id) = locate {
            if self.doc.entities.iter().any(|e| e.id == id) {
                self.selected_id = Some(id);
                self.focus_selection();
            } else {
                self.notify("构件已不存在，请重新检查", true);
            }
        }
        if refresh {
            self.run_review();
            self.manager.review.as_mut().unwrap().module = r.module;
        } else if open {
            self.manager.review = Some(r)
        }
    }
}

#[test]
fn review_reconciles_source_and_cost_without_editing() {
    let mut a = EngCraftDesktopApp::initial();
    let rev = a.doc.revision;
    a.run_review();
    let r = a.manager.review.take().unwrap();
    assert!(!r.rows[8]
        .iter()
        .any(|(_, s)| s.contains("不符") || s.contains("缺少计价行")));
    for i in 1..=12 {
        assert!(r.csv().contains(&format!(",{i:02} ")))
    }
    a.cost.boq_lines[0].billable_quantity += dec!(1);
    a.cost.direct_cost_total += dec!(10);
    a.doc.entities[0].property_id = None;
    a.run_review();
    let r = a.manager.review.take().unwrap();
    for i in [3, 4, 8, 9, 10, 11] {
        assert!(!r.rows[i].is_empty(), "{i}")
    }
    assert!(r.csv().contains("BOQ 与算量来源不符"));
    assert!(r.csv().contains("与直接费"));
    assert_eq!(a.doc.revision, rev);
}
