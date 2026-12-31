use super::*;

#[derive(Clone)]
struct Preview {
    revision: u32,
    base_sha:String,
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
    replacement:Option<Preview>,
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
        self.proposals.replacement=None;
    }
    fn proposal_items_valid(&self,items:&[EngineeringEntity])->bool{
        let mut ids=self.doc.entities.iter().map(|e|e.id).collect::<HashSet<_>>();
        !items.is_empty()&&items.iter().all(|e|!e.id.is_nil()&&ids.insert(e.id)&&e.locked_by.is_none()&&eng_constraints::valid_spatial_source(e)&&cad::check_body(e).is_ok()&&eng_bim::reference_geometry_status(e)!=eng_bim::ReferenceGeometryStatus::InvalidProvenance)
    }
    fn proposal_valid(&self,p:&Preview)->bool{
        p.revision==self.doc.revision&&p.base_sha==self.audit_source_digest()&&self.doc.revision!=u32::MAX&&!self.unconfirmed_feature()&&!self.drawing.has_pending_edit()&&self.proposal_items_valid(&p.items)
    }
    fn keep_original_proposal(&mut self){self.proposals.replacement=None;}
    fn confirm_proposal_replacement(&mut self){
        let Some(p)=self.proposals.replacement.as_ref()else{return};
        if !self.proposal_valid(p){self.notify("新候选来源已过期；旧候选保留，取消替换或重新预览",true);return;}
        self.proposals.pending=self.proposals.replacement.take();
        self.notify("已明确替换候选；工程仍未提交",false);
    }
    pub(super) fn stage(&mut self, title: String, items: Vec<EngineeringEntity>) {
        if self.proposals.replacement.is_some(){self.notify("请先选择保留旧候选或替换",true);return;}
        if self.drawing.has_pending_edit(){self.notify("请先完成或取消图纸候选；原候选保留",true);return;}
        if items.is_empty() {
            self.notify("未识别出可建模的对象，工程未修改", true);
            return;
        }
        if self.unconfirmed_feature() {
            self.notify("请先确认或取消当前特征", true);
            return;
        }
        if self.doc.revision==u32::MAX||!self.proposal_items_valid(&items){
            self.notify("新候选ID、锁定、几何或来源无效；原候选保留",true);return;
        }
        let before_q=eng_qto::run_qto_with_policy(&self.doc.entities,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());
        let before_cost=evaluate_costing(&before_q,&self.doc.property_library,&self.doc.costing_config,&self.fx);
        let before_checks=evaluate_constraints(&self.doc.entities,&before_cost,&self.doc.audit_rules);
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
            format!("清单行数  {} → {}", before_q.lines.len(), q.lines.len()),
            format!(
                "已知质量  {} → {} kg",
                before_q.total_mass_kg, q.total_mass_kg
            ),
            format!("工期  {} → {} 天", before_q.schedule_days, q.schedule_days),
            format!("干涉/候选  {} → {}", hard(&before_checks), hard(&checks)),
            format!(
                "已计价含税小计  {} {} → {}",
                cost.currency.code(),
                before_cost.grand_total_incl_tax,
                cost.grand_total_incl_tax
            ),
            format!(
                "已计价含税小计变化  {} {}",
                cost.currency.code(),
                cost.grand_total_incl_tax - before_cost.grand_total_incl_tax
            ),
        ];
        if !q.unclassified_draft_ids.is_empty() || !q.geometry_issues.is_empty() || !cost.pricing_issues.is_empty() {
            impact.push("存在草稿或未计价项，质量/造价小计不完整；不得作为完整预算。".into());
        }
        let p=Preview{revision:self.doc.revision,base_sha:self.audit_source_digest(),title,items,impact};
        if self.proposals.pending.is_some(){
            self.proposals.replacement=Some(p);
            self.notify("新候选已预览；请选择保留原候选或明确替换",false);
        }else{self.proposals.pending=Some(p);}
    }

    pub(super) fn accept_proposal(&mut self) {
        if self.proposals.replacement.is_some(){self.notify("请先选择保留旧候选或替换",true);return;}
        let Some(p)=self.proposals.pending.as_ref()else{return};
        if !self.proposal_valid(p){self.notify("候选过期或无效；原候选保留，取消后重新预览",true);return;}
        let p=self.proposals.pending.take().unwrap();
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
        if self.proposal_has_pending()||self.drawing.has_pending_edit(){self.notify("请先确认或取消候选，再撤销或重做",true);return;}
        if self.unconfirmed_feature() {
            return;
        }
        let Some(u) = self.proposals.undo.last() else {
            return;
        };
        if self.proposals.revision != self.doc.revision || !self.doc.entities.ends_with(&u.added) {
            self.notify("后续修改已使本次撤销失效", true);
            return;
        }
        let u=self.proposals.undo.pop().unwrap();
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
        self.recompute_all();
        self.vp.fit_next = true;
        self.proposals.redo.push(u);
        self.proposals.revision = self.doc.revision;
        self.notify("已撤销本批构件并重新核算", false);
    }

    pub(super) fn redo_proposal(&mut self) {
        if self.proposal_has_pending()||self.drawing.has_pending_edit(){self.notify("请先确认或取消候选，再撤销或重做",true);return;}
        if self.proposals.revision != self.doc.revision || self.unconfirmed_feature() {
            return;
        }
        let Some(batch) = self.proposals.redo.last() else {
            return;
        };
        if !self.proposal_items_valid(&batch.added){self.notify("重做候选已无效，历史保留",true);return;}
        let batch=self.proposals.redo.pop().unwrap();
        self.selected_id = Some(batch.added[0].id);
        self.doc.entities.extend_from_slice(&batch.added);
        self.proposals.undo.push(batch);
        self.recompute_all();
        self.proposals.revision = self.doc.revision;
        self.vp.fit_next = true;
        self.notify("已重做并重新核算", false);
    }
    pub(super) fn proposal_controls(&mut self, ui: &mut Ui) {
        let enabled = self.proposals.revision == self.doc.revision && !self.unconfirmed_feature()&&!self.proposal_has_pending()&&!self.drawing.has_pending_edit();
        if crate::icons::action_button(ui,crate::icons::SwIcon::Undo,"撤销批量建模",enabled && !self.proposals.undo.is_empty(),false)
            .clicked()
        {
            self.undo_proposal();
        }
        if crate::icons::action_button(ui,crate::icons::SwIcon::Redo,"重做批量建模",enabled && !self.proposals.redo.is_empty(),false)
            .clicked()
        {
            self.redo_proposal();
        }
    }

    pub(super) fn proposal_window(&mut self, ctx: &egui::Context) {
        let Some(p) = &self.proposals.pending else {
            return;
        };
        let (mut apply, mut open, mut cancel,mut keep,mut replace) = (false, true, false,false,false);
        egui::Window::new(crate::localize::tr(ctx,"建模预览")).id(egui::Id::new("engos-proposal-dialog"))
            .open(&mut open)
            .default_width(430.)
            .collapsible(false)
            .show(ctx, |ui| {
                if p.title=="OBJ 参照外包（非实体）"||p.title=="DXF 图层参照包络（单位/高度待核）" {ui.strong(crate::localize::tr(ui.ctx(),&p.title));}
                else{ui.strong(&p.title);}
                if p.items.iter().all(|e|e.is_reference_geometry()){
                    if p.title=="DXF 图层参照包络（单位/高度待核）"{ui.label(crate::localize::tr(ui.ctx(),"DXF仅图层外包；坐标假定mm，高度待核，非实体、无正式工程量"));}else{ui.label(crate::localize::tr_message(ui.ctx(),format!("新增 {} 个参照对象 · 外包尺寸与坐标单位 mm",p.items.len())));}
                }else{ui.label(crate::localize::tr_message(ui.ctx(),format!("新增 {} 个构件 · 尺寸与坐标单位 mm", p.items.len())));}
                egui::ScrollArea::vertical()
                    .max_height(155.)
                    .show(ui, |ui| {
                        for e in &p.items {
                            ui.label(&e.name);
                            if let Ok(t)=eng_bim::VerticalTankSpec::from_entity(e){if let Ok(m)=t.measures(){ui.strong(format!("{} {} m³ · {} {} m³",if crate::localize::english(ui.ctx()){"Material"}else{"材料量"},m.polygon_material_m3.round_dp(9),if crate::localize::english(ui.ctx()){"Capacity (not QTO)"}else{"容积（非工程量）"},m.polygon_capacity_m3.round_dp(9)));ui.small(format!("Z · t={} mm · b={} mm · {}",t.wall_mm,t.bottom_mm,if crate::localize::english(ui.ctx()){"256 facets; open top"}else{"256边，开顶"}));ui.label(&t.evidence);}}
                            if let Ok(g)=eng_bim::BoxGirderSpec::from_entity(e){ui.strong(format!("{} {} m² · {} m³",if crate::localize::english(ui.ctx()){"Net section / volume"}else{"净截面 / 净体积"},g.section_m2(),g.volume_m3()));ui.small(format!("X · t={} mm · {}",g.wall_mm,if crate::localize::english(ui.ctx()){"open ends; no plates"}else{"两端开口，无端板"}));ui.label(&g.evidence);}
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
                let valid = self.proposal_valid(p);
                if let Some(new)=&self.proposals.replacement{
                    ui.separator();ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"旧候选保留 · 新候选待选择"));
                    ui.strong(&new.title);ui.label(crate::localize::tr_message(ui.ctx(),format!("新增候选 {} 个对象",new.items.len())));
                    for e in new.items.iter().take(6){ui.small(format!("{} · UUID {}",e.name,e.id));}
                    for line in &new.impact{ui.label(crate::localize::tr_message(ui.ctx(),line));}
                    if !self.proposal_valid(new){ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"新候选已过期，不能替换"));}
                    ui.horizontal_wrapped(|ui|{
                        keep=crate::icons::action_button(ui,crate::icons::SwIcon::Lock,"保留原候选",true,false).clicked();
                        replace=crate::icons::action_button(ui,crate::icons::SwIcon::Reopen,"明确替换为新候选",self.proposal_valid(new),false).clicked();
                    });
                }
                if !valid {
                    ui.colored_label(Color32::DARK_RED, crate::localize::tr(ui.ctx(),"工程已变化，请取消后重新预览"));
                }
                ui.horizontal(|ui| {
                    apply = crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"确认添加",valid&&self.proposals.replacement.is_none(),false)
                        .clicked();
                    cancel = crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消",true,false).clicked();
                });
            });
        if !open || cancel {
            self.cancel_preview();
        }else if keep{self.keep_original_proposal();}
        else if replace{self.confirm_proposal_replacement();}
        else if apply {
            self.accept_proposal();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn click_ai(a:&mut EngCraftDesktopApp,label:&str){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,1000.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.ai_panel(ui));});
        let _=run(a,vec![]);let o=run(a,vec![]);
        let pos=o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing AI button {label}"));
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    #[test]
    fn r08_actual_ai_invalid_preserves_original_candidate(){
        let mut a=EngCraftDesktopApp::initial();a.ai_prompt="建一个 5.5米 x 2.2米 x 2.4米 的钢结构模块化水泵撬块".into();
        click_ai(&mut a,"预览构件");let old=a.proposals.pending.as_ref().unwrap().items.clone();let doc=serde_json::to_value(&a.doc).unwrap();
        a.ai_prompt="不支持的输入".into();click_ai(&mut a,"预览构件");
        assert_eq!(a.proposals.pending.as_ref().map(|p|p.items.clone()),Some(old.clone()),"invalid AI input must preserve previous candidate");
        assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
        use crate::compact_ui_tests::{stable_dialog_click as full_click,capture};
        capture(&mut a,"R08_zh_ai_original_preserved");
        let mut locked=old[0].clone();locked.id=Uuid::new_v4();locked.locked_by=Some("locked synthetic source".into());
        a.stage("Locked new candidate".into(),vec![locked]);assert!(a.proposals.replacement.is_none());assert_eq!(a.proposals.pending.as_ref().unwrap().items,old);
        // Actual AI navigation input keeps the proposal instead of clearing it.
        a.ai_prompt="打开审计".into();click_ai(&mut a,"预览构件");assert_eq!(a.active_module,ModuleId::Audit);assert_eq!(a.proposals.pending.as_ref().unwrap().items,old);
        a.ai_prompt="建一道 8米 x 0.3米 x 4.2米 的 PIR 保温外墙".into();click_ai(&mut a,"预览构件");
        assert_eq!(a.proposals.pending.as_ref().unwrap().items,old);assert!(a.proposals.replacement.is_some());
        capture(&mut a,"R08_zh_choose_replacement");let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        full_click(&mut a,&ctx,"保留原候选");assert_eq!(a.proposals.pending.as_ref().unwrap().items,old);assert!(a.proposals.replacement.is_none());
        click_ai(&mut a,"预览构件");let replacement=a.proposals.replacement.as_ref().unwrap().items.clone();
        a.ui_lang=UiLang::EnUs;capture(&mut a,"R08_en_choose_replacement");
        // Source lock changed without revision: fingerprint rejects the displayed replacement.
        let prior=a.doc.entities[0].locked_by.clone();a.doc.entities[0].locked_by=Some("new lock".into());
        full_click(&mut a,&ctx,"Explicitly replace with new proposal");assert_eq!(a.proposals.pending.as_ref().unwrap().items,old);assert_eq!(a.proposals.replacement.as_ref().unwrap().items,replacement);
        capture(&mut a,"R08_en_stale_replacement");
        full_click(&mut a,&ctx,"Keep original proposal");assert!(a.proposals.replacement.is_none());a.accept_proposal();assert_eq!(a.proposals.pending.as_ref().unwrap().items,old);
        a.doc.entities[0].locked_by=prior; // Restore synthetic setup before explicit new preview.
        a.ui_lang=UiLang::ZhCn;click_ai(&mut a,"预览构件");let replacement=a.proposals.replacement.as_ref().unwrap().items.clone();
        full_click(&mut a,&ctx,"明确替换为新候选");assert_eq!(a.proposals.pending.as_ref().unwrap().items,replacement);assert!(a.proposals.replacement.is_none());
        let committed=a.doc.entities.clone();
        // R07 and recovery gates preserve preview: delivery doesn't write before resolution.
        a.deliver();assert!(!a.export_dir.exists());full_click(&mut a,&ctx,"取消交付预览");assert_eq!(a.proposals.pending.as_ref().unwrap().items,replacement);
        full_click(&mut a,&ctx,"确认添加");assert!(!a.proposal_has_pending());assert_eq!(a.doc.entities.len(),committed.len()+replacement.len());assert!(a.doc.entities.ends_with(&replacement));
        let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,d)=unpack_ecp_bundle(&bytes).unwrap();assert_eq!(d.entities,a.doc.entities);let mut b=EngCraftDesktopApp::blank();b.replace_document(d);assert!(!b.proposal_has_pending());
    }
    #[test]
    fn r08_actual_batch_undo_refuses_while_candidate_pending(){
        let mut a=EngCraftDesktopApp::initial();a.ai_prompt="建一个 5.5米 x 2.2米 x 2.4米 的钢结构模块化水泵撬块".into();
        click_ai(&mut a,"预览构件");a.accept_proposal();a.ai_prompt="建一道 8米 x 0.3米 x 4.2米 的 PIR 保温外墙".into();click_ai(&mut a,"预览构件");
        let old=a.proposals.pending.as_ref().unwrap().items.clone();let doc=a.doc.entities.clone();
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::compact_ui_tests::full_click(&mut a,&ctx,"编辑");crate::compact_ui_tests::full_click(&mut a,&ctx,"撤销批量建模");
        assert_eq!(a.proposals.pending.as_ref().map(|p|p.items.clone()),Some(old.clone()),"undo must not silently cancel a candidate");assert_eq!(a.doc.entities,doc);
        let history=a.proposals.undo.len();a.redo_proposal();assert_eq!(a.proposals.undo.len(),history);assert_eq!(a.proposals.pending.as_ref().unwrap().items,old);
        a.cancel_preview();a.undo_proposal();assert!(a.doc.entities.len()<doc.len());a.redo_proposal();assert_eq!(a.doc.entities,doc);
    }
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
        assert!(a.proposal_has_pending());
        a.preview_dxf(SAMPLE_DXF);
        assert!(a.proposals.replacement.is_some());a.confirm_proposal_replacement();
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
