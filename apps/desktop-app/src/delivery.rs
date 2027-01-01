//! Separate work/reference output from bounded internal reviewed delivery.
//! All entry points share a candidate fingerprint and re-check actual evidence
//! immediately before export. Neither output is a professional certification.
use super::*;
mod nrm2_delivery;
mod ws15_delivery;
pub(super) use ws15_delivery::SteelDeliveryUi;
#[cfg(test)]
pub(crate) use ws15_delivery::verify_package_on;
pub(super) use nrm2_delivery::NrmDeliveryUi;
use std::path::Path;
#[derive(Clone,Debug,serde::Serialize)]
struct Assessment{
    project_id:String,revision:u32,source_status:String,source:serde_json::Value,
    snapshot_sha256:String,audit_sha256:String,pending:Vec<String>,
    release_blockers:Vec<String>,model_count:usize,qto_rows:usize,boq_rows:usize,
    draft_count:usize,workflow:serde_json::Value,audit_counts:BTreeMap<String,usize>,
}
#[derive(Clone,Debug)]
pub(super) struct DeliveryPreview{assessment:Assessment,fingerprint:String}
fn digest<T:serde::Serialize>(x:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(x).expect("serializable delivery source"))}
impl EngCraftDesktopApp{
    fn delivery_assessment(&self)->Assessment{
        let d=self.export_snapshot();let audit=self.audit_payload();let evidence=self.external_audit_evidence();
        let q=eng_qto::run_qto_with_policy(&d.entities,&d.property_library,d.costing_config.quantity_precision.as_ref());
        let c=evaluate_costing(&q,&d.property_library,&d.costing_config,&self.fx);
        let pending=self.collaboration_pending().into_iter().map(str::to_owned).collect::<Vec<_>>();
        let mut blockers=vec![];
        let source_status=if d.imported_motion.is_empty(){"MISSING"}else if evidence["state"]!="imported_scenario"{"STALE"}else{"CURRENT"};
        if source_status=="MISSING"{blockers.push("未确认外部施工计划".into());}
        else if source_status=="STALE"{blockers.push("外部施工场景过期/异常".into());}
        else if let Err(e)=self.external_completion_check(){blockers.push(e);}
        if d.workflow.steps[6]!=eng_bundle::StepStatus::Done{blockers.push("07施工模拟尚未完成".into());}
        if d.workflow.steps[9]!=eng_bundle::StepStatus::Done{blockers.push("10审计尚未完成".into());}
        if let Err(e)=self.audit_completion_check(){blockers.push(e);}
        // Analysis is optional for an untested bounded scope, never silently
        // omitted once a case was attempted or a completion claim exists.
        if self.analysis_evidence().0=="REVIEW"{blockers.push(if d.fem_records.is_empty()&&!self.fem_pending(){"05当前解析算例失效/未通过；算例册逐项复核，内部审阅交付受阻"}else{"05当前解析/FEM算例失效或未通过；逐项复核，内部审阅交付受阻"}.into());}
        if !q.unclassified_draft_ids.is_empty(){blockers.push("存在待分类构件；正式清单不完整".into());}
        if !q.geometry_issues.is_empty()||!q.material_issues.is_empty()||!c.pricing_issues.is_empty()||!c.carbon_issues.is_empty(){blockers.push("工程量、价格或碳依据不完整".into());}
        let source=if source_status=="CURRENT"{
            let r=d.imported_motion.current.as_ref().unwrap();
            serde_json::json!({"format":r.scenario.import.format,"filename":r.scenario.import.source_name,"source_sha256":r.scenario.import.source_sha256,"scene_sha256":r.sha256,"scene_revision":d.imported_motion.revision,"tasks":r.scenario.import.tasks.len(),"actions":r.scenario.actions.len(),"unlinked_tasks":r.scenario.import.tasks.iter().filter(|t|!r.scenario.actions.iter().any(|a|a.task_key==t.key)).count(),"dynamic_evidence_status":evidence["dynamic_evidence_status"],"interval_seconds":evidence["dynamic_sample_scan"]["interval_seconds"],"translation_sweep":evidence["dynamic_sample_scan"]["sweep"],"dates_basis":r.scenario.import.date_basis})
        }else{serde_json::json!({"state":source_status,"archived_scenario_in_ecp":!d.imported_motion.is_empty()})};
        let mut audit_counts=BTreeMap::new();
        for status in ["PASS","REVIEW","BLOCKED","NOT_CHECKED"]{
            audit_counts.insert(status.to_owned(),audit["findings"].as_array().into_iter().flatten().filter(|f|f["status"]==status).count());
        }
        Assessment{project_id:d.project_id.clone(),revision:d.revision,source_status:source_status.into(),source,snapshot_sha256:digest(&d),audit_sha256:digest(&audit),pending,release_blockers:blockers,model_count:d.entities.len(),qto_rows:q.lines.len(),boq_rows:c.boq_lines.len(),draft_count:q.unclassified_draft_ids.len(),workflow:serde_json::to_value(&d.workflow).unwrap(),audit_counts}
    }
    pub(super) fn begin_delivery_preview(&mut self){
        let assessment=self.delivery_assessment();let fingerprint=digest(&assessment);
        self.delivery_preview=Some(DeliveryPreview{assessment,fingerprint});
    }
    fn issue_delivery(&mut self,reviewed:bool)->Result<PathBuf,String>{
        let a=self.delivery_assessment();let p=self.delivery_preview.as_ref().ok_or("先预览交付范围")?;
        if digest(&a)!=p.fingerprint{return Err("交付来源/审核状态已变化；刷新预览".into());}
        if !a.pending.is_empty(){return Err("先确认或取消所有工作候选".into());}
        if reviewed&&!a.release_blockers.is_empty(){return Err("内部审阅交付仍有阻断项".into());}
        let d=self.export_snapshot();let ecp=pack_ecp_bundle(&d).map_err(|e|e.to_string())?;
        let (_,roundtrip)=unpack_ecp_bundle(&ecp).map_err(|e|e.to_string())?;
        if digest(&d)!=digest(&roundtrip){return Err("交付ECP回读与已提交工程不一致".into());}
        let q=eng_qto::run_qto_with_policy(&d.entities,&d.property_library,d.costing_config.quantity_precision.as_ref());
        let c=evaluate_costing(&q,&d.property_library,&d.costing_config,&self.fx);
        let boq=eng_costing::export_boq_csv_with_notes(&c,|id|{
            let e=d.entities.iter().find(|e|e.id==id);project::NOTES.map(|k|e.and_then(|e|e.property_overrides.get(k)).cloned().unwrap_or_default())
        });
        let mut files=BTreeMap::<String,Vec<u8>>::new();
        files.insert("project.ecp".into(),ecp);
        files.insert("qto.csv".into(),qto_cost::QtoCostState::export_qto_csv(&q).into_bytes());
        if self.nrm2_active(){files.insert("boq-legacy-internal-estimate.csv".into(),boq.into_bytes());for(name,bytes) in self.nrm2_output_files(){files.insert(name,bytes);}}else{files.insert("boq.csv".into(),boq.into_bytes());}
        if self.doc.entities.iter().any(eng_qto::nrm2_steel::active){for(name,bytes)in self.steel_output_files().into_iter().chain(self.steel_price_output_files()){files.insert(name,bytes);}}
        let audit=self.audit_payload();files.insert("current-audit-evaluation.json".into(),serde_json::to_vec_pretty(&audit).map_err(|e|e.to_string())?);
        if !d.audit_snapshots.is_empty(){files.insert("frozen-audit-evidence.json".into(),serde_json::to_vec_pretty(&d.audit_snapshots).map_err(|e|e.to_string())?);}
        if a.source_status=="CURRENT"{for (name,bytes) in self.imported_source_files()?{files.insert(name,bytes);}}
        if digest(&self.delivery_assessment())!=p.fingerprint{return Err("交付来源/审核状态已变化；刷新预览".into());}
        let list=files.iter().map(|(name,data)|serde_json::json!({"name":name,"size_bytes":data.len(),"sha256":eng_bundle::sha256_bytes(data)})).collect::<Vec<_>>();
        let kind=if reviewed{"INTERNAL_REVIEWED"}else{"WORK_REFERENCE"};
        let manifest=serde_json::json!({"schema":"engos-delivery-v1","issue_class":kind,"certification":false,"scope":"Committed project output; internal reviewed scope only, not statutory/RIBA/professional sign-off or continuous path safety; untested items remain untested. No external schedule substituted with legacy component days.","assessment":a,"frozen_audit_sha256":if reviewed{d.audit_snapshots.last().and_then(|v|v["sha256"].as_str())}else{None},"files":list});
        files.insert("manifest.json".into(),serde_json::to_vec_pretty(&manifest).map_err(|e|e.to_string())?);
        let stem=if reviewed{"internal-reviewed"}else{"work-reference"};
        let final_dir=self.export_dir.join(format!("{stem}-r{}-{}",d.revision,Uuid::new_v4().simple()));
        publish_directory(&final_dir,&files)?;
        self.delivery_preview=None;Ok(final_dir)
    }
    pub(super) fn export_schedule_reference(&mut self){
        if !self.collaboration_pending().is_empty(){self.notify("先确认或取消工作候选，再导出施工来源",true);return;}
        // Imported source wins regardless of active module/legacy mode.
        if !self.doc.imported_motion.is_empty(){self.external_export_plan();return;}
        // Internal activity calendar has its own explicit compatibility export;
        // the generic source export does not manufacture a planned schedule.
        let csv=motion4d::Motion4DState::export_schedule_csv(&self.doc.entities);
        self.save_export_file("legacy-component-timing-reference.csv",csv.as_bytes());
    }
    pub(super) fn delivery_window(&mut self,ctx:&egui::Context){
        let Some(p)=self.delivery_preview.clone()else{return};
        let current=digest(&self.delivery_assessment())==p.fingerprint;let a=&p.assessment;
        let mut open=true;let mut refresh=false;let mut cancel=false;let mut issue=None;
        egui::Window::new(crate::localize::tr(ctx,"工程交付范围预览")).id(egui::Id::new("delivery-scope")).collapsible(false).resizable(true).default_width(510.).anchor(egui::Align2::CENTER_CENTER,egui::vec2(0.,0.)).open(&mut open).show(ctx,|ui|{
            ui.strong(crate::localize::tr(ctx,"内部审阅交付不是专业签发"));
            ui.small(crate::localize::tr(ctx,"工作参考包仅含已提交数据；不可作为正式完成或当前施工安全证明。"));
            ui.label(format!("R{} · {}",a.revision,a.project_id));
            ui.label(crate::localize::tr_message(ctx,format!("构件 {} · QTO {} 行 · BOQ {} 行 · 待分类 {}",a.model_count,a.qto_rows,a.boq_rows,a.draft_count)));
            ui.label(crate::localize::tr_message(ctx,format!("审计：通过 {} · 复核 {} · 阻断 {} · 未检查 {}",a.audit_counts["PASS"],a.audit_counts["REVIEW"],a.audit_counts["BLOCKED"],a.audit_counts["NOT_CHECKED"])));
            ui.small(crate::localize::tr(ctx,"未检查项仍为未检查，不等于通过。"));
            if a.source_status=="CURRENT"{
                ui.colored_label(SW_BLUE,crate::localize::tr(ctx,"已确认外部计划来源"));
                ui.label(format!("{} · {}",a.source["format"].as_str().unwrap_or(""),a.source["filename"].as_str().unwrap_or("")));
                ui.small(format!("SHA {}",a.source["source_sha256"].as_str().unwrap_or("")));
                ui.label(crate::localize::tr_message(ctx,format!("源活动 {} · 已配置动作 {} · 未链接活动 {}",a.source["tasks"],a.source["actions"],a.source["unlinked_tasks"])));
                ui.small("imported-motion-source-dates.csv + imported-motion-source-reference.json");
            }else{
                ui.colored_label(SW_ERR,crate::localize::tr(ctx,if a.source_status=="MISSING"{"无外部计划；不输出施工计划CSV"}else{"外部计划过期；仅保留ECP历史，不输出施工计划CSV"}));
            }
            if !current{ui.colored_label(SW_ERR,crate::localize::tr(ctx,"交付来源/审核状态已变化；刷新预览"));}
            egui::ScrollArea::vertical().max_height(280.).show(ui,|ui|{
                if !a.pending.is_empty(){ui.colored_label(SW_ERR,crate::localize::tr(ctx,"未确认候选：两类包均阻止"));for r in &a.pending{ui.label(format!("• {}",crate::localize::tr(ctx,r)));}}
                if a.release_blockers.is_empty(){ui.colored_label(SW_OK,crate::localize::tr(ctx,"内部审阅范围通过；不代表专业认证"));}
                else{ui.colored_label(SW_ERR,crate::localize::tr(ctx,"内部审阅交付阻断项"));for e in &a.release_blockers{ui.label(format!("• {}",crate::localize::tr_message(ctx,e)));}}
            });
            ui.separator();ui.horizontal_wrapped(|ui|{
                if crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"导出工作参考包",current&&a.pending.is_empty(),false).clicked(){issue=Some(false);}
                if crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"导出内部审阅交付包",current&&a.pending.is_empty()&&a.release_blockers.is_empty(),false).clicked(){issue=Some(true);}
                refresh=crate::icons::action_button(ui,crate::icons::SwIcon::RebuildTrafficLight,"刷新交付预览",true,false).clicked();
                cancel=crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消交付预览",true,false).clicked();
            });
        });
        if !open||cancel{self.delivery_preview=None;return;}
        if refresh{self.begin_delivery_preview();return;}
        if let Some(reviewed)=issue{match self.issue_delivery(reviewed){Ok(p)=>self.notify(format!("交付包已导出 {}",p.display()),false),Err(e)=>self.notify(format!("交付包导出失败 {e}"),true)}}
    }
}
/// Stage within a unique sibling directory; verify every byte before publishing.
/// On error remove only the temporary directory created by this invocation.
pub(crate) fn publish_directory(path:&Path,files:&BTreeMap<String,Vec<u8>>)->Result<(),String>{
    let parent=path.parent().ok_or("invalid delivery path")?;
    std::fs::create_dir_all(parent).map_err(|e|e.to_string())?;
    if path.exists(){return Err("交付目标已存在；未覆盖".into())}
    let tmp=path.with_extension("pending");std::fs::create_dir(&tmp).map_err(|e|e.to_string())?;
    let result=(||->Result<(),String>{
        for (name,data) in files{recovery::write_complete(&tmp.join(name),data).map_err(|e|e.to_string())?;}
        for (name,data) in files{let bytes=std::fs::read(tmp.join(name)).map_err(|e|e.to_string())?;if bytes!=*data{return Err("交付文件回读不一致".into())}}
        if path.exists(){return Err("交付目标已存在；未覆盖".into())}
        std::fs::rename(&tmp,path).map_err(|e|e.to_string())?;Ok(())
    })();
    if result.is_err(){let _=std::fs::remove_dir_all(&tmp);}
    result
}

#[cfg(test)]
#[test]
fn r09_actual_delivery_preview_includes_unrun_configured_analysis_blocker(){
    let mut a=EngCraftDesktopApp::blank();a.ui_lang=UiLang::EnUs;let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    assert_eq!(a.analysis_evidence().0,"NOT_CHECKED");
    a.switch_module(ModuleId::Simulation);a.sim_state.load_input="10".into();
    a.switch_module(ModuleId::Features);crate::compact_ui_tests::full_click(&mut a,&ctx,"File");crate::compact_ui_tests::full_click(&mut a,&ctx,"Export");crate::compact_ui_tests::full_click(&mut a,&ctx,"Complete delivery package");
    let p=a.delivery_preview.as_ref().unwrap();
    assert!(p.assessment.release_blockers.iter().any(|e|e.contains("05当前解析算例")));
    assert_eq!(a.analysis_evidence().0,"REVIEW");
    let packed=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,d)=unpack_ecp_bundle(&packed).unwrap();assert!(d.workflow.needs_review[4]);
    crate::compact_ui_tests::capture_context(&mut a,&ctx,"R09_en_delivery_block");
    crate::compact_ui_tests::full_click(&mut a,&ctx,"Export internal reviewed delivery");
    assert!(a.delivery_preview.is_some());
    crate::compact_ui_tests::full_click(&mut a,&ctx,"Cancel delivery preview");assert!(a.delivery_preview.is_none());
}
