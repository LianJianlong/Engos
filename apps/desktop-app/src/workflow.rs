use super::*;
use eng_bundle::StepStatus::{self, Done, Pending, Skipped};

pub(super) const STEPS: [(&str, &str); 12] = [
    ("草图", "绘制轮廓、标注尺寸并添加几何约束"),
    ("模型", "选择闭合区域，预览并确认拉伸或切除"),
    ("工程图", "核对三视图、标注和明细表"),
    ("属性", "为构件绑定 PBS / CBS 和材料"),
    ("仿真", "选中构件，设置算例并查看结果"),
    ("装配", "检查配合、碰撞及制造包络"),
    ("4D 与碰撞", "施工模拟、静态及动态碰撞检测"),
    ("算量", "复核分类、净体积和工程量清单"),
    ("算价", "选定标准、币种并核对费用"),
    ("审计", "复核碰撞、合规规则与清单差额"),
    ("变更", "比较基准与当前修订，检查变更量"),
    ("协同", "拉取、签出、签入或留言"),
];

impl EngCraftDesktopApp {
    fn step_index(&self) -> usize {
        ModuleId::ALL
            .iter()
            .position(|m| *m == self.active_module)
            .unwrap()
    }
    pub(super) fn step_context(&self) -> String {
        if self.active_module==ModuleId::Phase4Vo&&matches!(self.sidebar.pages[10],5|6){return self.steel_vo_header();}
        if self.active_module==ModuleId::Phase4Vo&&(self.nrm2_active()||self.nrm_vo_started()){return self.nrm_vo_header();}
        if self.active_module==ModuleId::Costing&&self.sidebar.pages[8]==7{let r=self.steel_price_report();let c=self.doc.costing_config.display_currency.code();return if self.ui_lang==UiLang::EnUs{format!("WS15 scoped known subtotal {} {} | {} unpriced | {} measure pending",r.known_subtotal,c,r.unpriced,r.pending_measurement)}else{format!("WS15局部加工已报价小计 {} {}，{}项未报价，{}件计量待核",r.known_subtotal,c,r.unpriced,r.pending_measurement)};}
        if self.active_module==ModuleId::Costing&&self.nrm2_active(){let r=self.nrm2_schedule();return if self.ui_lang==UiLang::EnUs{format!("WS11 scoped known subtotal {} {} | {} unpriced | legacy estimate separate",r.priced_subtotal,self.doc.costing_config.display_currency.code(),r.unpriced)}else{format!("WS11局部已报价小计 {} {}，{}项未报价；旧估算另列",r.priced_subtotal,self.doc.costing_config.display_currency.code(),r.unpriced)};}
        if self.ui_lang==UiLang::EnUs{return match self.active_module{
            ModuleId::Sketch=>format!("{} sketch records",self.doc.sketches.len()),ModuleId::Features=>format!("{} components",self.doc.entities.len()),ModuleId::Drawing2D=>format!("{} sheet · {}",self.drawing.paper_label(),self.doc.project_code),ModuleId::Props=>format!("{} uncoded",self.qto.unclassified_draft_ids.len()),ModuleId::Simulation=>match self.analysis_evidence().0{"PASS"=>"Current screening passed (not certification)".into(),"REVIEW"=>"Analysis requires review".into(),_=>"No case run".into()},ModuleId::Assembly=>if self.instance_mode(){format!("Instance layout R{} · {} instances",self.doc.assembly_instances.revision,self.doc.assembly_instances.layout.instances.len())}else{format!("{} interferences / candidates",self.constraints.clashes.len())},ModuleId::Motion4D=>if self.external_mode(){format!("Imported scenario R{} · source dates unchanged",self.doc.imported_motion.revision)}else if self.activity_mode(){format!("Activity calendar through D{} (review required)",self.activity_horizon())}else{format!("Legacy timing {} days",self.constraints.total_schedule_days)},ModuleId::Qto=>format!("{} quantity rows",self.qto.lines.len()),ModuleId::Costing=>format!("{}{} incl. tax{}",self.cost.currency_symbol,self.cost.grand_total_incl_tax,if self.cost.pricing_issues.is_empty(){""}else{" (incomplete)"}),ModuleId::Audit=>format!("{} rules to review",self.constraints.checks.iter().filter(|c|!c.passed).count()),ModuleId::Phase4Vo=>format!("Rev {} → {}",self.baseline.revision,self.doc.revision),ModuleId::SyncOperation=>format!("Project {}",self.doc.project_code),};}
        match self.active_module {
            ModuleId::Sketch => format!("工程内已有 {} 条草图记录", self.doc.sketches.len()),
            ModuleId::Features => format!("{} 个构件", self.doc.entities.len()),
            ModuleId::Drawing2D => format!("图纸 {} · {}", self.drawing.paper_label(), self.doc.project_code),
            ModuleId::Props => format!("{} 个待赋码", self.qto.unclassified_draft_ids.len()),
            ModuleId::Simulation => match self.analysis_evidence().0{"PASS"=>"当前工程分析筛查通过（非认证）","REVIEW"=>"当前算例待复核",_=>"尚未运行算例"}.into(),
            ModuleId::Assembly => if self.instance_mode(){format!("独立实例布局R{} · {}实例",self.doc.assembly_instances.revision,self.doc.assembly_instances.layout.instances.len())}else{format!("{} 对实体干涉/包围盒候选",self.constraints.clashes.len())},
            ModuleId::Motion4D => if self.external_mode(){format!("导入计划场景R{} · 原日期不修改",self.doc.imported_motion.revision)}else if self.activity_mode(){format!("独立活动日历至D{}（需确认有效计划）",self.activity_horizon())}else{format!("旧构件时段 {} 天",self.constraints.total_schedule_days)},
            ModuleId::Qto => format!("{} 条清单", self.qto.lines.len()),
            ModuleId::Costing => format!("{}{} 含税{}",self.cost.currency_symbol,self.cost.grand_total_incl_tax,if self.cost.pricing_issues.is_empty(){""}else{"（不完整）"}),
            ModuleId::Audit => format!(
                "{} 项规则待复核",
                self.constraints.checks.iter().filter(|c| !c.passed).count()
            ),
            ModuleId::Phase4Vo => format!("Rev {} → {}", self.baseline.revision, self.doc.revision),
            ModuleId::SyncOperation => format!("工程 {}", self.doc.project_code),
        }
    }
    pub(super) fn mark_and_advance(&mut self, mark: StepStatus) {
        let i = self.step_index();
        if !self.can_leave_cad() { return; }
        if i==1 && mark==Done && self.doc.model_features.iter().any(|f|f.applied&&f.review_reason.is_some()) {
            self.notify("模型存在待复核特征，请先检查来源或前置几何，不能标记完成",true);
            return;
        }
        if i==2 && mark==Done && !self.drawing_book_ready(){self.notify("图纸册存在空白、重复图号或待复核图纸；不能标记完成",true);return;}
        if i==2 && mark==Done && !self.has_visible_drawing_geometry(){self.notify("空白图框尚无可见模型视图，不能标记工程图完成",true);return;}
        if i==2&&mark==Done&&!self.drawing_geometry_ready(){self.notify("图纸几何或剖切来源未核验，不能标记完成",true);return;}
        if i==2 && mark==Done && self.has_stale_drawing_dimensions(){self.notify("工程图存在待复核关联尺寸，不能标记完成",true);return;}
        if i==4&&mark==Done{self.invalidate_case();if let Err(e)=self.analysis_completion_check(){self.notify(e,true);return;}}
        if i==5&&mark==Done{self.refresh_document();if let Err(e)=self.assembly_ready(){self.notify(e,true);return;}}
        if i==6&&mark==Done{let r=if self.external_mode()||!self.doc.imported_motion.is_empty(){self.external_completion_check()}else{self.activity_completion_check()};if let Err(e)=r{self.notify(e,true);return;}}
        if i==7&&mark==Done&&(self.qto_rule_pending()||(self.nrm2_active()&&(!self.nrm2_schedule().measurement.pending.is_empty()||!self.nrm2_extra_report().pending.is_empty()))||!self.qto.material_issues.is_empty()||!self.qto.geometry_issues.is_empty()){self.notify("材料与几何/算量不完整，先修复再完成",true);return;}
        if i==10&&mark==Done{if let Err(e)=self.vo_completion_check(){self.notify(e,true);return;}}
        if i==9&&mark==Done{if let Err(e)=self.audit_completion_check(){self.notify(e,true);return;}}
        if i==8&&mark==Done&&((self.nrm2_active()&&(self.nrm2_schedule().unpriced>0||!self.nrm2_schedule().measurement.pending.is_empty()||!self.nrm2_extra_report().pending.is_empty()))||self.nrm2_price_pending()||self.fee_pending()||self.price_basis_pending()||!self.cost.pricing_issues.is_empty()||!self.qto.unclassified_draft_ids.is_empty()){self.notify("存在未计价项，不能标记完整算价",true);return;}
        self.doc.workflow.steps[i] = mark;
        self.doc.workflow.needs_review[i] = false;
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
            .inner_margin(Margin::symmetric(8., 3.))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4., 2.);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if finished {
                            self.ui_lang.text("流程已结束","Workflow complete").into()
                        } else {
                            if self.ui_lang==UiLang::EnUs{format!("Step {} / 12",i+1)}else{format!("第 {} / 12 步",i+1)}
                        })
                        .strong()
                        .color(SW_BLUE)
                        .size(11.5),
                    );
                    ui.label(RichText::new(if self.ui_lang==UiLang::EnUs{format!("Done {done} · Skipped {skipped}")}else{format!("完成 {done} · 跳过 {skipped}")}).size(11.));
                    ui.separator();
                    ui.label(RichText::new(crate::localize::tr(ui.ctx(),STEPS[i].1)).size(11.));
                    if ui.available_width() > 560. {
                        ui.label(RichText::new(self.step_context()).size(11.).color(SW_MUTED));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::icons::action_button(ui,SwIcon::Complete,if i==11{"完成本步"}else{"完成并继续  ›"},true,false).clicked(){mark=Some(Done);}
                        if crate::icons::action_button(ui,SwIcon::Skip,"跳过",true,false).clicked(){mark=Some(Skipped);}
                        if crate::icons::action_button(ui,SwIcon::Previous,"上一步",i>0,false).clicked(){go=Some(i-1);}
                        if states[i]!=Pending&&crate::icons::action_button(ui,SwIcon::Reopen,"重开本步",true,false).clicked(){self.doc.workflow.steps[i]=Pending;}
                        if finished&&crate::icons::action_button(ui,SwIcon::SaveDisk,"保存工程",true,false).clicked(){self.export_format("ecp");}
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
        assert_eq!(app.active_module, ModuleId::Audit);
        let (_, saved) = unpack_ecp_bundle(&pack_ecp_bundle(&app.doc).unwrap()).unwrap();
        let mut other = EngCraftDesktopApp::initial();
        other.replace_document(saved);
        assert_eq!(other.active_module, ModuleId::Audit);
        assert_eq!(other.doc.workflow.steps[8], Skipped);
        other.switch_module(ModuleId::SyncOperation);
        other.mark_and_advance(Done);
        assert_eq!(other.active_module, ModuleId::Features);
        for j in 1..12 {
            assert_eq!(other.step_index(), j);
            if j==2{assert!(other.insert_standard_views());}
            let skip_drawing=j==2&&!other.drawing_geometry_ready();
            if skip_drawing{other.mark_and_advance(Done);assert_eq!(other.step_index(),2);}
            let skip_analysis=j==4&&other.analysis_completion_check().is_err();
            if skip_analysis{other.mark_and_advance(Done);assert_eq!(other.step_index(),4);}
            let skip_assembly=j==5&&other.assembly_ready().is_err();
            if skip_assembly{other.mark_and_advance(Done);assert_eq!(other.step_index(),5);}
            let skip_motion=j==6&&other.external_mode()&&other.external_completion_check().is_err();
            if skip_motion{other.mark_and_advance(Done);assert_eq!(other.step_index(),6);}
            let skip_qto=j==7&&(!other.qto.geometry_issues.is_empty()||!other.qto.material_issues.is_empty());
            if skip_qto{other.mark_and_advance(Done);assert_eq!(other.step_index(),7);}
            let skip_vo=j==10&&other.vo_completion_check().is_err();if skip_vo{other.mark_and_advance(Done);assert_eq!(other.step_index(),10);}
            let skip_audit=j==9&&other.audit_completion_check().is_err();
            if skip_audit{other.mark_and_advance(Done);assert_eq!(other.step_index(),9);}
            other.mark_and_advance(if j == 8||skip_drawing||skip_analysis||skip_assembly||skip_motion||skip_qto||skip_audit||skip_vo { Skipped } else { Done });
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
        assert_eq!(app.active_module, ModuleId::Features);
        app.discard_feature();
        app.mark_and_advance(Skipped);
        assert_eq!(app.active_module, ModuleId::Drawing2D);
        assert_eq!(n, app.doc.entities.len());
    }
}

pub(super) type Geometry = BTreeMap<
    Uuid,
    (
        eng_core::FixedPoint3D,
        eng_core::ExactDimension3D,
        Option<eng_core::ExactCylinder>,
        Vec<eng_core::ExactOpening>,
        Option<String>,
    ),
>;

pub(super) fn geometry(doc: &ProjectDocument) -> Geometry {
    doc.entities
        .iter()
        .map(|e| {
            (
                e.id,
                (
                    e.origin,
                    e.dims,
                    e.cylinder.clone(),
                    e.openings.clone(),
                    e.property_overrides.get(cad::KEY).cloned(),
                ),
            )
        })
        .collect()
}

impl EngCraftDesktopApp {
    pub(super) fn review_geometry_changes(&mut self) {
        let now = geometry(&self.doc);
        let stale=self.doc.model_features.iter().any(|f|f.applied&&f.review_reason.is_some());
        // A changed source sketch can invalidate feature history and
        // downstream engineering checks without changing the solid bbox.
        if stale {
            for i in [1,2,4,5,6,7,8,9,10] {
                if self.doc.workflow.steps[i]==Done {
                    self.doc.workflow.steps[i]=Pending;
                    self.doc.workflow.needs_review[i]=true;
                }
            }
            self.vo_report=None;
            self.sim_result=None;
            self.pareto_report=None;
        }
        if self.geometry == now { return; }
        self.geometry = now;
        self.vo_report = None;
        self.sim_result = None;
        self.pareto_report = None;
        for i in [2, 4, 5, 6, 7, 8, 9, 10] {
            if self.doc.workflow.steps[i] == Done {
                self.doc.workflow.steps[i] = Pending;
                self.doc.workflow.needs_review[i] = true;
            }
        }
    }
}

#[test]
fn geometry_reopens_completed_checks_only() {
    let mut a = EngCraftDesktopApp::initial();
    a.doc.workflow.steps = [Done; 12];
    a.doc.workflow.steps[6] = Skipped;
    a.refresh_document();
    // A legacy Done without a session-current passing case is not evidence.
    assert!(a.doc.workflow.needs_review[4]&&a.doc.workflow.needs_review[9]);
    assert_eq!(a.doc.workflow.steps[4],Pending);assert_eq!(a.doc.workflow.steps[9],Pending);
    assert!(a.doc.workflow.needs_review.iter().enumerate().all(|(i,r)| !*r||i==4||i==9));
    a.doc.entities[0].origin.x = FixedLength::from_mm(999999);
    a.recompute_all();
    for i in [2, 4, 5, 7, 8, 9, 10] {
        assert!(a.doc.workflow.needs_review[i]);
        assert_eq!(a.doc.workflow.steps[i], Pending);
    }
    assert_eq!(a.doc.workflow.steps[6], Skipped);
    assert_eq!(a.doc.workflow.steps[3], Done);
    let bytes = pack_ecp_bundle(&a.export_snapshot()).unwrap();
    a.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);
    assert!(a.doc.workflow.needs_review[7]);
    a.switch_module(ModuleId::Qto);
    a.mark_and_advance(Done);
    assert!(a.doc.workflow.needs_review[7]); // seed contains unresolved geometry/allowances; do not falsely close
    assert_eq!(a.doc.workflow.steps[7],Pending);
    a.mark_and_advance(Skipped);assert!(!a.doc.workflow.needs_review[7]);
}

#[test]
fn internal_profile_change_requires_review_even_with_same_bounds() {
    let mut a = EngCraftDesktopApp::initial();
    a.doc.workflow.steps[2] = Done;
    a.doc.entities[0]
        .property_overrides
        .insert(cad::KEY.into(), "[]".into());
    a.review_geometry_changes();
    assert!(a.doc.workflow.needs_review[2]);
}
