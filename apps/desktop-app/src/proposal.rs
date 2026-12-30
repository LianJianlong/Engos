use super::*;

struct Preview {
    revision: u32,
    title: String,
    items: Vec<EngineeringEntity>,
    impact: Vec<String>,
}

struct Undo {
    selection: Option<Uuid>,
    added: Vec<EngineeringEntity>,
}

#[derive(Default)]
pub(super) struct Proposals {
    pending: Option<Preview>,
    revision: u32,
    undo: Vec<Undo>,
    redo: Vec<Undo>,
}

fn hard(r: &ConstraintEvaluationReport) -> usize {
    r.clashes
        .iter()
        .filter(|c| c.severity == "HARD_CLASH")
        .count()
}

impl EngCraftDesktopApp {
    pub(crate) fn proposal_has_pending(&self)->bool{self.proposals.pending.is_some()}
    pub(super) fn cancel_preview(&mut self) {
        self.proposals.pending = None;
    }
    pub(super) fn stage(&mut self, title: String, items: Vec<EngineeringEntity>) {
        if self.proposal_has_pending(){self.notify("请先确认或取消现有候选 / Confirm or cancel the existing proposal first",true);return;}
        if items.is_empty() {
            self.notify("未识别出可建模的对象，工程未修改", true);
            return;
        }
        if self.unconfirmed_feature() {
            self.notify("请先确认或取消当前特征", true);
            return;
        }
        let mut model = self.doc.entities.clone();
        model.extend_from_slice(&items);
        let q = eng_qto::run_qto_with_policy(&model,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());
        let cost = evaluate_costing(
            &q,
            &self.doc.property_library,
            &self.doc.costing_config,
            &self.fx,
        );
        let checks = evaluate_constraints(&model, &cost, &self.doc.audit_rules);
        let mut impact = vec![
            format!("清单行数  {} → {}", self.qto.lines.len(), q.lines.len()),
            format!(
                "已知质量  {} → {} kg",
                self.qto.total_mass_kg, q.total_mass_kg
            ),
            format!("工期  {} → {} 天", self.qto.schedule_days, q.schedule_days),
            format!("干涉/候选  {} → {}", hard(&self.constraints), hard(&checks)),
            format!(
                "已计价含税小计  {} {} → {}",
                cost.currency.code(),
                self.cost.grand_total_incl_tax,
                cost.grand_total_incl_tax
            ),
            format!(
                "已计价含税小计变化  {} {}",
                cost.currency.code(),
                cost.grand_total_incl_tax - self.cost.grand_total_incl_tax
            ),
        ];
        if !q.unclassified_draft_ids.is_empty() || !q.geometry_issues.is_empty() || !cost.pricing_issues.is_empty() {
            impact.push("存在草稿或未计价项，质量/造价小计不完整；不得作为完整预算。".into());
        }
        self.proposals.pending = Some(Preview {
            revision: self.doc.revision,
            title,
            items,
            impact,
        });
    }

    pub(super) fn accept_proposal(&mut self) {
        let Some(p) = self.proposals.pending.take() else {
            return;
        };
        if p.revision != self.doc.revision || self.unconfirmed_feature() {
            self.notify("工程已变化，请重新预览", true);
            return;
        }
        if self.proposals.revision != self.doc.revision {
            self.proposals.undo.clear();
        }
        self.proposals.redo.clear();
        let selection = self.selected_id;
        self.selected_id = Some(p.items[0].id);
        self.doc.entities.extend_from_slice(&p.items);
        self.recompute_all();
        self.vp.fit_next = true;
        self.notify(
            format!("已添加 {} 个构件，可在编辑菜单撤销", p.items.len()),
            false,
        );
        self.proposals.revision = self.doc.revision;
        if self.proposals.undo.len() >= 20 {
            self.proposals.undo.remove(0);
        }
        self.proposals.undo.push(Undo {
            selection,
            added: p.items,
        });
    }

    pub(super) fn undo_proposal(&mut self) {
        if self.unconfirmed_feature() {
            return;
        }
        let Some(u) = self.proposals.undo.pop() else {
            return;
        };
        if self.proposals.revision != self.doc.revision || !self.doc.entities.ends_with(&u.added) {
            self.notify("后续修改已使本次撤销失效", true);
            return;
        }
        self.doc
            .entities
            .truncate(self.doc.entities.len() - u.added.len());
        self.selected_id = u.selection;
        self.hidden_ids
            .retain(|id| !u.added.iter().any(|e| e.id == *id));
        self.transparent_ids
            .retain(|id| !u.added.iter().any(|e| e.id == *id));
        self.sim_result = None;
        self.pareto_report = None;
        self.vo_report = None;
        self.proposals.pending = None;
        self.recompute_all();
        self.vp.fit_next = true;
        self.proposals.redo.push(u);
        self.proposals.revision = self.doc.revision;
        self.notify("已撤销本批构件并重新核算", false);
    }

    pub(super) fn redo_proposal(&mut self) {
        if self.proposals.revision != self.doc.revision || self.unconfirmed_feature() {
            return;
        }
        let Some(batch) = self.proposals.redo.pop() else {
            return;
        };
        self.proposals.pending = None;
        self.selected_id = Some(batch.added[0].id);
        self.doc.entities.extend_from_slice(&batch.added);
        self.proposals.undo.push(batch);
        self.recompute_all();
        self.proposals.revision = self.doc.revision;
        self.vp.fit_next = true;
        self.notify("已重做并重新核算", false);
    }
    pub(super) fn proposal_controls(&mut self, ui: &mut Ui) {
        let enabled = self.proposals.revision == self.doc.revision && !self.unconfirmed_feature();
        if ui
            .add_enabled(
                enabled && !self.proposals.undo.is_empty(),
                egui::Button::new(crate::localize::tr(ui.ctx(),"撤销批量建模")),
            )
            .clicked()
        {
            self.undo_proposal();
        }
        if ui
            .add_enabled(
                enabled && !self.proposals.redo.is_empty(),
                egui::Button::new(crate::localize::tr(ui.ctx(),"重做批量建模")),
            )
            .clicked()
        {
            self.redo_proposal();
        }
    }

    pub(super) fn proposal_window(&mut self, ctx: &egui::Context) {
        let Some(p) = &self.proposals.pending else {
            return;
        };
        let (mut apply, mut open, mut cancel) = (false, true, false);
        egui::Window::new(crate::localize::tr(ctx,"建模预览")).id(egui::Id::new("engos-proposal-dialog"))
            .open(&mut open)
            .default_width(430.)
            .collapsible(false)
            .show(ctx, |ui| {
                if p.title=="OBJ 参照外包（非实体）" {ui.strong(crate::localize::tr(ui.ctx(),&p.title));}
                else{ui.strong(&p.title);}
                if p.items.iter().all(|e|e.is_reference_geometry()){
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("新增 {} 个参照对象 · 外包尺寸与坐标单位 mm",p.items.len())));
                }else{ui.label(crate::localize::tr_message(ui.ctx(),format!("新增 {} 个构件 · 尺寸与坐标单位 mm", p.items.len())));}
                egui::ScrollArea::vertical()
                    .max_height(155.)
                    .show(ui, |ui| {
                        for e in &p.items {
                            ui.label(&e.name);
                            let [l, w, h, x, y, z] = [
                                e.dims.length,
                                e.dims.width,
                                e.dims.height,
                                e.origin.x,
                                e.origin.y,
                                e.origin.z,
                            ]
                            .map(FixedLength::to_decimal_mm);
                            ui.label(crate::localize::tr_message(ui.ctx(),format!("{l} × {w} × {h}   原点 ({x}, {y}, {z})")));
                            if e.is_reference_geometry(){ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"参照外包（非实体）"));}else{ui.small(e.property_id.as_deref().unwrap_or(crate::localize::tr(ui.ctx(),"未指定材料")));}
                        }
                    });
                ui.separator();
                for line in &p.impact {
                    ui.label(crate::localize::tr_message(ui.ctx(),line));
                }
                let valid = p.revision == self.doc.revision && !self.unconfirmed_feature();
                if !valid {
                    ui.colored_label(Color32::DARK_RED, crate::localize::tr(ui.ctx(),"工程已变化，请取消后重新预览"));
                }
                ui.horizontal(|ui| {
                    apply = ui
                        .add_enabled(valid, egui::Button::new(crate::localize::tr(ui.ctx(),"确认添加")))
                        .clicked();
                    cancel = ui.button(crate::localize::tr(ui.ctx(),"取消")).clicked();
                });
            });
        if !open || cancel {
            self.proposals.pending = None;
        } else if apply {
            self.accept_proposal();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_commit_undo() {
        let mut a = EngCraftDesktopApp::initial();
        a.ai_prompt = "建一个 5.5米 x 2.2米 x 2.4米 的钢结构模块化水泵撬块".into();
        let initial = (
            a.doc.entities.clone(),
            a.selected_id,
            a.cost.grand_total_incl_tax,
        );
        let rev = a.doc.revision;
        a.ai_run_prompt();
        assert_eq!(a.doc.revision, rev);
        assert_eq!(a.doc.entities, initial.0);
        let proposed = a.proposals.pending.as_ref().unwrap().items.clone();
        a.accept_proposal();
        assert!(a.doc.entities.ends_with(&proposed));
        // The new skid envelope is not a measured steel mass; no inferred price.
        assert_eq!(a.cost.grand_total_incl_tax, initial.2);
        assert!(a.qto.geometry_issues.iter().any(|i|i.contains("physical material volume/mass unknown")));
        a.undo_proposal();
        assert_eq!(
            (a.doc.entities, a.selected_id, a.cost.grand_total_incl_tax),
            initial
        );
    }
    #[test]
    fn stale_and_replaced_documents() {
        let mut a = EngCraftDesktopApp::initial();
        a.ai_prompt = "建一个 5.5米 x 2.2米 x 2.4米 的钢结构模块化水泵撬块".into();
        let n = a.doc.entities.len();
        a.preview_dxf(SAMPLE_DXF);
        a.recompute_all();
        a.accept_proposal();
        assert_eq!(a.doc.entities.len(), n);
        a.preview_dxf(SAMPLE_DXF);
        a.accept_proposal();
        let count = a.doc.entities.len();
        assert!(count > n);
        a.recompute_all();
        a.undo_proposal();
        assert_eq!(a.doc.entities.len(), count);
        a.ai_run_prompt();
        a.start_project();assert!(a.proposals.pending.is_some());a.cancel_preview();
        a.start_project();
        assert!(a.proposals.pending.is_none() && a.proposals.undo.is_empty());
    }
    #[test]
    fn undo_redo_and_branch() {
        let mut a = EngCraftDesktopApp::initial();
        a.ai_prompt = "建一个 5.5米 x 2.2米 x 2.4米 的钢结构模块化水泵撬块".into();
        let initial = a.doc.entities.clone();
        a.ai_run_prompt();
        a.accept_proposal();
        a.preview_dxf(SAMPLE_DXF);
        a.accept_proposal();
        let end = a.doc.entities.clone();
        a.undo_proposal();
        a.undo_proposal();
        assert_eq!(a.doc.entities, initial);
        a.redo_proposal();
        a.redo_proposal();
        assert_eq!(a.doc.entities, end);
        a.undo_proposal();
        a.ai_run_prompt();
        a.accept_proposal();
        assert!(a.proposals.redo.is_empty());
    }
    #[test]
    fn schedule_and_cash_flow() {
        let mut a = EngCraftDesktopApp::initial();
        let fixed = a.cost.grand_total_incl_tax;
        for e in &mut a.doc.entities {
            e.time.start_day = 1;
            e.time.end_day = 7;
        }
        a.recompute_all();
        assert_eq!(a.cost.grand_total_incl_tax, fixed);
        a.doc.costing_config.follow_schedule = true;
        a.recompute_all();
        assert_eq!(a.constraints.total_schedule_days, 7);
        let short = a.cost.grand_total_incl_tax;
        assert!(short < fixed);
        a.doc.entities[0].time.end_day = 73;
        a.recompute_all();
        assert!(a.cost.grand_total_incl_tax > short);
        let curve = &a.constraints.cash_flow_s_curve;
        assert_eq!(curve.len(), 3);
        assert_eq!(
            curve.last().unwrap().cumulative_cost,
            a.cost.grand_total_incl_tax
        );
        let bytes = pack_ecp_bundle(&a.export_snapshot()).unwrap();
        let mut cfg = unpack_ecp_bundle(&bytes).unwrap().1.costing_config;
        cfg.switch_standard("us-csi-masterformat");
        assert!(cfg.follow_schedule);
    }
}
impl EngCraftDesktopApp{
    pub(super) fn batch_available(&self,redo:bool)->bool{
        self.proposals.revision==self.doc.revision && !self.unconfirmed_feature() && !(if redo{&self.proposals.redo}else{&self.proposals.undo}).is_empty()
    }
}
