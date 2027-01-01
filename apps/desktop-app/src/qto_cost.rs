use super::*;
use rust_decimal::Decimal;
use std::str::FromStr;
mod opening_review;
mod nrm2_review;
mod nrm2_steel_review;
mod nrm2_steel_price;
mod nrm2_extra_review;
mod nrm2_price_review;
mod manual_review;
mod composite_review;
mod precision_review;
mod fee_review;
mod price_review;

/// Keep stored charging basis visible; fixed USD and USD/day are not percentages.
fn compact_fee_label(item:&CostFeeItem)->String{
 let category=match item.category.as_str(){"Indirects"=>"措施费","Overheads"=>"管理费","Testing"=>"检测调试","Risk"=>"风险费","Provisional"=>"暂列金","Profit"=>"利润","Tax"=>"税费",_=>item.name.as_str()};
 let v=item.value.normalize();let basis=match item.basis{FeeBasis::PercentOfDirect=>format!("{v}% 直接费"),FeeBasis::PercentOfSubtotal=>format!("{v}% {}非税小计",if item.category=="Tax"{"最终"}else{"当前"}),FeeBasis::FixedAmount=>format!("{v} USD"),FeeBasis::PerScheduleDay=>format!("{v} USD/天"),FeeBasis::PercentOfSelected{..}=>format!("{v}% 指定基数")};
 format!("{category} · {basis}")
}

fn localized_fee_label(ctx:&egui::Context,item:&CostFeeItem)->String{
 if !crate::localize::english(ctx){return compact_fee_label(item);}
 let cat=match item.category.as_str(){"Indirects"=>"Preliminaries","Overheads"=>"Overheads","Testing"=>"Testing/commissioning","Risk"=>"Risk allowance","Provisional"=>"Provisional sum","Profit"=>"Profit","Tax"=>"Tax",_=>item.name.as_str()};
 let v=item.value.normalize();let basis=match item.basis{FeeBasis::PercentOfDirect=>format!("{v}% direct cost"),FeeBasis::PercentOfSubtotal=>format!("{v}% {} non-tax subtotal",if item.category=="Tax"{"final"}else{"running"}),FeeBasis::FixedAmount=>format!("{v} USD"),FeeBasis::PerScheduleDay=>format!("{v} USD/day"),FeeBasis::PercentOfSelected{..}=>format!("{v}% selected basis")};
 format!("{cat} · {basis}")
}
#[derive(Debug, Clone)]
pub(super) struct QtoCostState {
    pub(super) qto_filter: String,
    opening:opening_review::OpeningUi,
    nrm2:nrm2_review::Nrm2Ui,
    steel:nrm2_steel_review::SteelUi,
    steel_price:nrm2_steel_price::SteelPriceUi,
    nrm2_extra:nrm2_extra_review::ExtraUi,
    nrm2_price:nrm2_price_review::PriceUi,
    manual:manual_review::ManualUi,
    composite:composite_review::CompositeUi,
    precision:precision_review::PrecisionUi,
    list_page:usize,
    fee_editor:fee_review::FeeEditor,
    price_editor:price_review::PriceEditor,
    pub(super) new_fee_code: String,
    pub(super) new_fee_name: String,
    pub(super) new_fee_pct: String,
}

impl Default for QtoCostState {
    fn default() -> Self {
        Self {
            qto_filter: String::new(),
            opening:Default::default(),nrm2:Default::default(),steel:Default::default(),steel_price:Default::default(),nrm2_extra:Default::default(),nrm2_price:Default::default(),
            manual:Default::default(),composite:Default::default(),precision:Default::default(),list_page:0,fee_editor:Default::default(),price_editor:Default::default(),
            new_fee_code: "FEE-CUSTOM".into(),
            new_fee_name: "专项措施费".into(),
            new_fee_pct: "3.5".into(),
        }
    }
}

impl QtoCostState {
    pub(super) fn export_qto_csv(qto: &QtoReport) -> String {
        let mut out=String::from("LineID,Entity,PBS,CBS,Section,Description,Unit,RawQty,WastagePct,BillableQty,MassKg,Formula,EntityUUID,RuleID,RuleVersion,PhysicalNetM3,ContractualNetM3,MassKnown,MeasurementStatus,ModelQuantity,ModelMaterialWastePct,ModelAllowanceQuantity,ManualState,ManualRevision,ManualEvidence,BasisSHA256");
        if qto.precision.is_some(){out.push_str(",ExactCommercialRaw,ExactAllowance,DisplayRaw,DisplayAllowance,DisplayDigits,BillingDigits,PrecisionPolicyID,PrecisionPolicyRevision");}
        out.push('\n');
        for l in &qto.lines {
            let trace=if l.is_composite_subitem{None}else{qto.measurement_traces.iter().find(|t|t.entity_id==l.entity_id)};
            out.push_str(&format!(
                "\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",{},{},{},{},\"{}\"",
                l.line_id,
                l.entity_name.replace('"', "'"),
                l.pbs_code,
                l.cbs_code,
                l.nrm_section,
                l.description.replace('"', "'"),
                l.unit,
                l.raw_quantity,
                l.wastage_pct,
                l.billable_quantity,
                l.mass_kg,
                l.formula_audit.replace('"', "'"),
            ));
            let opt=|v:Option<Decimal>|v.map(|d|d.to_string()).unwrap_or("UNKNOWN".into());
            let manual=l.manual_review.as_ref();let r=manual.and_then(|m|m.rule.as_ref());
            let mut evidence=r.map(|r|r.evidence.replace('"',"\"\"")).unwrap_or_default();
            if evidence.trim_start().starts_with(['=','+','-','@']){evidence.insert(0,'\'');}
            out+=&format!(",{},{},{},{},{},{},\"{}\",{},{},{},\"{}\",{},\"{}\",{}\n",l.entity_id,trace.map(|t|t.rule_id.as_str()).unwrap_or(if l.composite_trace.is_some(){"external-composite-v1"}else{"UNKNOWN"}),trace.map(|t|t.rule_version).unwrap_or(if l.composite_trace.is_some(){1}else{0}),opt(trace.and_then(|t|t.physical_net_volume_m3)),opt(trace.and_then(|t|t.contractual_net_volume_m3)),l.mass_known,l.quantity_status.replace('"',"'"),opt(l.model_quantity),opt(l.model_wastage_pct),opt(l.model_billable_quantity),manual.map(|m|m.status.as_str()).unwrap_or(""),r.map(|r|r.revision).unwrap_or(0),evidence,l.basis_sha256);
            if let Some(p)=&l.precision{
                out.pop();out+=&format!(",{},{},{},{},{},{},{},{}\n",p.exact_raw,p.exact_allowance,p.display_raw,p.display_allowance,p.display_digits,p.bill_digits.map(|v|v.to_string()).unwrap_or("EXACT".into()),p.policy_id,p.policy_revision);
            }
        }
        for issue in qto.material_issues.iter().chain(qto.geometry_issues.iter()).chain(qto.pricing_basis_issues.iter().filter(|_|qto.precision.is_some())){out.push_str(&format!("\"INCOMPLETE\",\"{}\"\n",issue.replace('"',"'")));}
        out
    }

    pub(super) fn parse_fee_pct(raw: &str) -> Result<Decimal, String> {
        let v = Decimal::from_str(raw.trim())
            .map_err(|_| format!("费率必须为精确十进制百分比: '{raw}'"))?;
        if v < Decimal::ZERO || v > Decimal::from(100) {
            return Err("费率必须在 0% – 100% 之间".into());
        }
        Ok(v)
    }
}

/// Display-only localization of engine-generated issue strings. Source names
/// and UUIDs are opaque data and retained verbatim.
fn qty_issue_ui(ctx:&egui::Context,s:&str)->String{
    if crate::localize::english(ctx){
        for (i,_) in s.rmatch_indices("]: "){
            if let Some(b)=s[..i].rfind(" ["){if Uuid::parse_str(&s[b+2..i]).is_ok(){return format!("{}{}", &s[..i+3],crate::localize::tr_message(ctx,&s[i+3..]));}}
        }
        return crate::localize::tr_message(ctx,s)
    }
    for (from,to) in [
        ("duplicate entity UUID, excluded from takeoff","构件UUID重复，排除算量"),
        ("missing or invalid material; mass unknown, pricing incomplete","材料缺失或无效；质量未知，计价不完整"),
        ("opening measurement rule is an unconfirmed project assumption; commercial quantity provisional","洞口计量规则为未确认的项目假设；商业量暂定"),
        ("physical material volume/mass unknown; envelope cannot be treated as solid","物理材料体积/质量未知；外包尺寸不得作为实心量"),
        ("unsupported native length rule","原生长度计量规则不支持"),
    ]{if let Some(prefix)=s.strip_suffix(from){return format!("{prefix}{to}");}}
    if let Some((head,tail))=s.rsplit_once(": unsupported CBS unit "){return format!("{head}：CBS单位不支持 {tail}")}
    if let Some((head,tail))=s.rsplit_once(": category has no supported verified "){if let Some(unit)=tail.strip_suffix(" measurement rule"){return format!("{head}：类别无已验证的 {unit} 计量规则")}}
    if let Some(head)=s.strip_suffix("; billable waste basis unknown"){if let Some((name,units))=head.rsplit_once(": CBS unit "){if let Some((cbs,mat))=units.split_once(" vs material unit "){return format!("{name}：CBS单位 {cbs} 与材料单位 {mat} 不一致；计费损耗依据未知")}}}
    s.into()
}
fn qty_status_ui(ctx:&egui::Context,s:&str)->String{
    if crate::localize::english(ctx){return s.into();}
    match s{"PROVISIONAL project opening rule"=>"暂定项目洞口规则".into(),"Validated geometry / project measurement basis"=>"已验证几何 / 项目计量依据".into(),"REVIEW: manual quantity not applied; measured basis only"=>"人工量待复核；仅原计量依据".into(),"REVIEWED manual commercial quantity / project evidence"=>"已复核人工商业量 / 项目证据".into(),"External evidenced composite commercial quantity; not model mass"=>"外部证据复合商业量；非模型质量".into(),_=>s.into()}
}
#[cfg(test)]
#[test]
fn qto_localized_issue_keeps_source_id_and_names(){
    let ctx=egui::Context::default();crate::localize::set_context(&ctx,UiLang::EnUs);
    let id=Uuid::from_u128(123);let message=format!("用户原名 A-17 [{id}]: 楼板洞口 OP-原样 缺少明确 XY 贯通 Z 方向；不能将旧窗台高度自动当作Y偏移");
    let out=qty_issue_ui(&ctx,&message);
    assert!(out.starts_with(&format!("用户原名 A-17 [{id}]: Slab opening OP-原样")));
    assert!(out.contains("XY through Z"));
    crate::localize::set_context(&ctx,UiLang::ZhCn);
    let en=format!("用户原名 A-17 [{id}]: missing or invalid material; mass unknown, pricing incomplete");
    assert_eq!(qty_issue_ui(&ctx,&en),format!("用户原名 A-17 [{id}]: 材料缺失或无效；质量未知，计价不完整"));
}
impl EngCraftDesktopApp {
    pub(super) fn qto_panel(&mut self, ui: &mut Ui) {
        Frame::none()
            .fill(Color32::from_rgb(233, 240, 250))
            .inner_margin(Margin::symmetric(6.0, 4.0))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if crate::icons::action_button(ui,SwIcon::RebuildTrafficLight,"✓ 重算工程量",true,false)
                        .clicked()
                    {
                        self.recompute_all();
                        self.notify("已完成工程量复算（CAD层体为数值复核；无效/未知项单列）", false);
                    }
                    ui.label(RichText::new(crate::localize::tr(ui.ctx(),"QTO 工程计量")).strong().size(11.5));
                });
            });
        let entries=[crate::compact_ui::TreeEntry::new(0,"汇总",SwIcon::QtoMeasure),crate::compact_ui::TreeEntry::new(1,"洞口规则",SwIcon::ExtrudeCut),crate::compact_ui::TreeEntry::new(2,"工程量清单",SwIcon::CostingBoq),crate::compact_ui::TreeEntry::new(3,"构件追溯",SwIcon::ProbeSensor),crate::compact_ui::TreeEntry::new(4,"人工复核",SwIcon::RuleBolt),crate::compact_ui::TreeEntry::new(5,"复合清单子项",SwIcon::TreeFolder),crate::compact_ui::TreeEntry::new(6,"数量精度",SwIcon::SmartDimension),crate::compact_ui::TreeEntry::new(7,"NRM2 工作项目复核",SwIcon::RuleBolt),crate::compact_ui::TreeEntry::new(8,"NRM2 钢筋模板",SwIcon::DualTags),crate::compact_ui::TreeEntry::new(9,"NRM2 钢结构加工",SwIcon::TreePart)];
        let mut page=self.sidebar.pages[7];crate::compact_ui::tree(ui,"算量",&entries,&mut page);self.sidebar.pages[7]=page;
        ui.separator();
        if page==6{self.precision_panel(ui);return;}
        if page==7{self.nrm2_panel(ui);return;}
        if page==8{self.nrm2_extra_panel(ui);return;}
        if page==9{self.nrm2_steel_panel(ui);return;}
        let stale = self.doc.entities.iter().filter(|e| ["cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|e.property_overrides.get(*k).is_some_and(|v|v=="true"))).count();
        if stale > 0 { ui.colored_label(SW_ERR, crate::localize::tr_message(ui.ctx(),format!("来源待核 {stale} 件"))); }

        if page==0{Self::group_box(ui, crate::localize::tr(ui.ctx(),"工程量汇总"), |ui| {
            ui.label(
                RichText::new(crate::localize::tr_message(ui.ctx(),format!(
                    "已计入构件: {}  ·  清单条数: {}",
                    self.qto.total_classified_entities,
                    self.qto.lines.len()
                )))
                .strong()
                .size(10.5),
            );
            ui.label(
                RichText::new(crate::localize::tr_message(ui.ctx(),format!(
                    "已知混凝土物理净体积: {} m³\n已知结构钢材重: {} kg\n已知模型质量: {} kg",
                    self.doc.costing_config.quantity_precision.as_ref().map_or(self.qto.total_concrete_m3,|p|p.display("m3",self.qto.total_concrete_m3)),
                    self.doc.costing_config.quantity_precision.as_ref().map_or(self.qto.total_steel_kg,|p|p.display("kg",self.qto.total_steel_kg)),
                    self.doc.costing_config.quantity_precision.as_ref().map_or(self.qto.total_mass_kg,|p|p.display("kg",self.qto.total_mass_kg))
                )))
                .monospace()
                .size(10.0)
                .color(SW_BLUE),
            );
            if self.qto.precision.is_some(){ui.small(crate::localize::tr(ui.ctx(),"按项目显示精度；精确汇总见数量精度。"));}
            if !self.qto.geometry_issues.is_empty(){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("计量待核 {} 项",self.qto.geometry_issues.len())));ui.collapsing(crate::localize::tr(ui.ctx(),crate::localize::tr(ui.ctx(),"待核明细")),|ui|for issue in &self.qto.geometry_issues{ui.small(qty_issue_ui(ui.ctx(),issue));});}
            if !self.qto.material_issues.is_empty(){
                ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("材料待核 {} 项",self.qto.material_issues.len())));
                ui.collapsing(crate::localize::tr(ui.ctx(),"材料明细"),|ui|for issue in &self.qto.material_issues{ui.small(qty_issue_ui(ui.ctx(),issue));});
            }
            if !self.qto.unclassified_draft_ids.is_empty() {
                ui.separator();
                ui.label(
                    RichText::new(crate::localize::tr_message(ui.ctx(),format!(
                        "! 拦截 {} 个未赋码草稿（未计入正式算量）",
                        self.qto.unclassified_draft_ids.len()
                    )))
                    .color(SW_ERR)
                    .strong()
                    .size(10.0),
                );
                if crate::icons::action_button(ui,crate::icons::SwIcon::DualTags,"前往第 04 步补齐 PBS+CBS 赋码",true,false).clicked() {
                    self.switch_module(ModuleId::Props);
                    self.props_select_next_draft();
                }
            }
        });

        }
        if page==3{if let Some(e)=self.selected_id.and_then(|id|self.doc.entities.iter().find(|e|e.id==id)).cloned(){
            Self::group_box(ui,crate::localize::tr(ui.ctx(),"所选构件计量溯源"),|ui|{
                match eng_qto::measurement_trace(&e){Ok(t)=>opening_review::draw_trace(ui,&t),Err(err)=>{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),err));}}
                if let Some(l)=self.qto.lines.iter().find(|l|l.entity_id==e.id&&!l.is_composite_subitem){if let Some(m)=&l.manual_review{ui.separator();ui.strong(crate::localize::tr(ui.ctx(),"人工计量记录"));ui.label(crate::localize::tr_message(ui.ctx(),format!("模型量 {} → 商业 {} {}",m.model_quantity,l.raw_quantity,l.unit)));ui.small(crate::localize::tr_message(ui.ctx(),format!("材料原损耗 {}% · 商业附加 {}%",m.model_wastage_pct,l.wastage_pct)));if let Some(r)=&m.rule{ui.small(crate::localize::tr_message(ui.ctx(),format!("规则v{} · 记录R{}",r.rule_version,r.revision)));ui.collapsing(crate::localize::tr(ui.ctx(),"项目依据"),|ui|{ui.label(&r.evidence);ui.small(&r.basis_sha256);});}if let Some(err)=&m.reason{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"人工量待核")).on_hover_text(crate::localize::tr_message(ui.ctx(),err));}}}
            });
        }else{ui.small(crate::localize::tr(ui.ctx(),"请选择构件"));}}
        if page==1{self.qto_opening_panel(ui);}
        if page==4{self.manual_panel(ui);}
        if page==5{self.composite_panel(ui);}
        if page==2{Self::group_box(ui, crate::localize::tr(ui.ctx(),"工程量清单"), |ui| {
            ui.small(crate::localize::tr(ui.ctx(),"内部逐构件计量；NRM2规范清单请在工作项目复核中编制"));
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::localize::tr(ui.ctx(),"筛选:")).size(10.0));
                ui.add(
                    egui::TextEdit::singleline(&mut self.qto_cost_state.qto_filter)
                        .desired_width(170.0)
                        .hint_text(crate::localize::tr(ui.ctx(),"名称/PBS/CBS/楼层/材料/单位")),
                );
            });
            let kw = self.qto_cost_state.qto_filter.trim().to_lowercase();
            let mut pick_id: Option<Uuid> = None;
            let filtered=self.qto.lines.iter().filter(|l|self.doc.entities.iter().find(|e|e.id==l.entity_id).is_some_and(|e|manual_review::matches_row(e,l,&self.doc.property_library,&kw))).collect::<Vec<_>>();
            let max_page=filtered.len().saturating_sub(1)/10;self.qto_cost_state.list_page=self.qto_cost_state.list_page.min(max_page);
            ui.horizontal(|ui|{
                if crate::icons::action_button(ui,crate::icons::SwIcon::Previous,"上页",self.qto_cost_state.list_page>0,false).clicked(){self.qto_cost_state.list_page-=1;}
                ui.small(crate::localize::tr_message(ui.ctx(),format!("{}条 · {}/{}",filtered.len(),self.qto_cost_state.list_page+1,max_page+1)));
                if crate::icons::action_button(ui,crate::icons::SwIcon::StepForward,"下页",self.qto_cost_state.list_page<max_page,false).clicked(){self.qto_cost_state.list_page+=1;}
            });
            let lines:Vec<(Uuid,String,String,Decimal,Decimal,String)>=filtered.iter().skip(self.qto_cost_state.list_page*10).take(10)
                .map(|l| {
                    (
                        l.entity_id,
                        l.entity_name.clone(),
                        l.cbs_code.clone(),
                        l.precision.as_ref().map_or(l.billable_quantity,|p|p.display_allowance),
                        l.billable_quantity,
                        l.unit.clone(),
                    )
                })
                .collect();
            if self.qto.precision.is_some(){ui.small(crate::localize::tr(ui.ctx(),"显示量与实际计费量分开"));}
            for (eid, name, cbs, qty, billed, unit) in &lines {
                let short: String = name.chars().take(12).collect();
                let selected = self.selected_id == Some(*eid);
                let txt = if qty!=billed{format!("{short} [{cbs}] = {qty} {unit} / {} {billed}",crate::localize::tr(ui.ctx(),"计费量"))}else{format!("{short} [{cbs}] = {qty} {unit}")};
                if ui
                    .selectable_label(selected, RichText::new(txt).size(9.8))
                    .clicked()
                {
                    pick_id = Some(*eid);
                }
            }
            if let Some(id) = pick_id {
                self.selected_id = Some(id);
            }
            ui.horizontal_wrapped(|ui|{
                if crate::icons::action_button(ui,crate::icons::SwIcon::EyeHidden,"隔离选中",self.selected_id.is_some(),false).clicked(){let selected=self.selected_id;self.hidden_ids=self.doc.entities.iter().filter_map(|e|(Some(e.id)!=selected).then_some(e.id)).collect();self.vp.fit_next=true;}
                if crate::icons::action_button(ui,crate::icons::SwIcon::EyeVisible,"全部显示",true,false).clicked(){self.hidden_ids.clear();self.vp.fit_next=true;}
            });
            ui.separator();
            if crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"导出精确算量表 (qto_exact_report.csv)",true,false).clicked() {
                let csv = QtoCostState::export_qto_csv(&self.qto);
                self.save_export_file("qto_exact_report.csv", csv.as_bytes());
            }
        });}
    }

    pub(super) fn cbs_cost_panel(&mut self,ui:&mut Ui) {
        if self.doc.costing_config.standard_pack_id=="rics-nrm-intl"{ui.small(crate::localize::tr(ui.ctx(),"09为内部逐构件估算；NRM2清单按工作项目独立导出"));}
        Self::group_box(ui, crate::localize::tr(ui.ctx(),"造价体系与币种（预览确认）"), |ui| {
            let packs = available_standard_packs();
            let cur_pack = self.doc.costing_config.standard_pack_id.clone();
            let mut next_pack = None;
            egui::ComboBox::from_id_salt("cost_pack_cb")
                .width(245.0)
                .selected_text(&self.cost.standard_pack_name)
                .show_ui(ui, |ui| {
                    for p in &packs {
                        if ui.selectable_label(p.id == cur_pack, &p.name).clicked() {
                            next_pack = Some(p.id.clone());
                        }
                    }
                });
            if let Some(pid) = next_pack {
                self.stage_cost_standard(&pid);
            }

            let cur = self.doc.costing_config.display_currency;
            let mut next_cur = None;
            egui::ComboBox::from_id_salt("currency_cb")
                .width(245.0)
                .selected_text(crate::localize::tr_message(ui.ctx(),format!("显示币种: {}", cur.code())))
                .show_ui(ui, |ui| {
                    for c in [Currency::USD, Currency::SAR, Currency::GBP, Currency::EUR, Currency::AED, Currency::CNY] {
                        if ui.selectable_label(c == cur, c.code()).clicked() {
                            next_cur = Some(c);
                        }
                    }
                });
            if let Some(c) = next_cur {
                self.stage_cost_currency(c);
            }
        });

        Self::group_box(ui, crate::localize::tr(ui.ctx(),"CBS 科目汇总"), |ui| {
            for (k, v) in &self.cost.cbs_rollup {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(k).strong().monospace().color(SW_BLUE));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{}{}", self.cost.currency_symbol, v)).monospace().strong());
                    });
                });
            }
        });

        Self::group_box(ui, crate::localize::tr(ui.ctx(),"添加自定义费用子目"), |ui| {
            ui.text_edit_singleline(&mut self.custom_fee_name);
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.custom_fee_pct).desired_width(60.0));
                ui.label(crate::localize::tr(ui.ctx(),"% Direct"));
                if crate::icons::action_button_target(ui,SwIcon::InsertComponent,"新增自定义费用","",crate::localize::tr(ui.ctx(),"添加"),true,false).clicked() {
                    match qto_cost::QtoCostState::parse_fee_pct(&self.custom_fee_pct){
                        Ok(pct)=>{let name=self.custom_fee_name.clone();let code=format!("CUSTOM-{}",self.doc.costing_config.fee_items.len()+1);self.add_quick_custom_fee(&code,&name,"Custom",pct);},
                        Err(e)=>self.notify(e,true),
                    }
                }
            });
        });
    }

    pub(super) fn cost_panel(&mut self, ui: &mut Ui) {
        let mut page=self.sidebar.pages[8];
        let nodes=[crate::compact_ui::TreeEntry::new(0,"造价汇总",SwIcon::CostingBoq),crate::compact_ui::TreeEntry::new(1,"标准与币种",SwIcon::TreeFolder),crate::compact_ui::TreeEntry::new(2,"费率与导出",SwIcon::ExportArrow),crate::compact_ui::TreeEntry::new(3,"计费天数与附注",SwIcon::RuleBolt),crate::compact_ui::TreeEntry::new(4,"费用规则",SwIcon::RuleBolt),crate::compact_ui::TreeEntry::new(5,"计价依据",SwIcon::TreeFolder),crate::compact_ui::TreeEntry::new(6,"NRM2 工作项计价",SwIcon::CostingBoq),crate::compact_ui::TreeEntry::new(7,"WS15 加工计价",SwIcon::CostingBoq)];
        crate::compact_ui::tree(ui,"算价",&nodes,&mut page);self.sidebar.pages[8]=page;ui.separator();
        if self.nrm2_active()&&page!=6&&page!=7{ui.small(crate::localize::tr(ui.ctx(),"旧逐构件估算，NRM2独立报价另列"));}

        if !self.cost.carbon_authority_complete(){ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"碳来源待核：仅试算，不得作为权威审计通过。"));}
        if !self.cost.carbon_issues.is_empty(){ui.small(crate::localize::tr_message(ui.ctx(),format!("碳估算待核 {} 项",self.cost.carbon_issues.len())));}
        if !self.cost.pricing_issues.is_empty(){
            ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("计价待核 {} 项 · 非完整预算",self.cost.pricing_issues.len())));
            ui.collapsing(crate::localize::tr(ui.ctx(),"异常明细"),|ui|for issue in &self.cost.pricing_issues{ui.small(crate::localize::tr_engine(ui.ctx(),issue));});
        }
        if page==4{self.fee_rule_panel(ui);return;}
        if page==5{self.price_basis_panel(ui);return;}
        if page==6{self.nrm2_price_panel(ui);return;}
        if page==7{self.steel_price_panel(ui);return;}
        if page==3{
          let cfg=&self.doc.costing_config;
          ui.small(crate::localize::tr(ui.ctx(),if cfg.follow_schedule{"按旧构件时段计费"}else{"采用固定计费天数"}));
          ui.label(crate::localize::tr_message(ui.ctx(),format!("排期 {} 天 · 计费 {} 天",self.qto.schedule_days,cfg.billing_days(&self.qto))));
          if crate::icons::action_button(ui,crate::icons::SwIcon::RuleBolt,"编辑计费依据",true,false).clicked(){self.begin_fee_edit(None,None);}
          self.boq_notes(ui);
        }
        Frame::none()
            .fill(Color32::from_rgb(233, 240, 250))
            .inner_margin(Margin::symmetric(6.0, 4.0))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if crate::icons::action_button(ui,SwIcon::RebuildTrafficLight,"✓ 刷新造价",true,false)
                        .clicked()
                    {
                        self.refresh_document();
                        self.notify("已刷新造价及简化维护估算", false);
                    }
                    ui.label(RichText::new(crate::localize::tr(ui.ctx(),"Costing 全费用算价")).strong().size(11.5));
                });
            });
        ui.add_space(4.0);

        if page==1{
        Self::group_box(ui, crate::localize::tr(ui.ctx(),"1. 标准与币种（预览确认）"), |ui| {
            let packs = available_standard_packs();
            let cur_pack = self.doc.costing_config.standard_pack_id.clone();
            let mut next_pack = None;
            egui::ComboBox::from_id_salt("cost_panel_pack_cb")
                .width(235.0)
                .selected_text(&self.cost.standard_pack_name)
                .show_ui(ui, |ui| {
                    for p in &packs {
                        if ui.selectable_label(p.id == cur_pack, &p.name).clicked() {
                            next_pack = Some(p.id.clone());
                        }
                    }
                });
            if let Some(pid) = next_pack {
                self.stage_cost_standard(&pid);
            }

            let mut next_cur = self.doc.costing_config.display_currency;
            egui::ComboBox::from_id_salt("cost_panel_cur_cb")
                .width(235.0)
                .selected_text(crate::localize::tr_message(ui.ctx(),format!(
                    "显示币种: {:?} ({})",
                    next_cur,
                    next_cur.symbol()
                )))
                .show_ui(ui, |ui| {
                    for c in [
                        Currency::USD,
                        Currency::GBP,
                        Currency::CNY,
                        Currency::SAR,
                        Currency::EUR,
                        Currency::AED,
                    ] {
                        ui.selectable_value(&mut next_cur, c, format!("{:?} ({})", c, c.symbol()));
                    }
                });
            if next_cur != self.doc.costing_config.display_currency {
                self.stage_cost_currency(next_cur);
            }
        });
        }

        if page==0{
        Self::group_box(ui, crate::localize::tr(ui.ctx(),"2. 造价汇总与简化30年维护估算"), |ui| {
            let sym = &self.cost.currency_symbol;
            for (name,amount) in [
             ("直接工程费 BOQ",self.cost.direct_cost_total),("措施/管理/利润",self.cost.indirect_and_fees_total),
             ("不含税总造价",self.cost.grand_total_excl_tax),("税金 VAT/Tax",self.cost.tax_total),
             ("含税总造价",self.cost.grand_total_incl_tax),("30年维护估算（未折现）",self.cost.total_nrm3_30yr_opex),
             ("含税造价+简化维护估算",self.cost.whole_life_cost_30yr)] {
               if name=="含税总造价"{ui.separator();}
               let mut txt=RichText::new(format!("{}: {sym}{amount}",crate::localize::tr(ui.ctx(),name))).size(10.0).monospace();
               if name=="含税总造价"{txt=txt.strong().color(SW_OK);}
               ui.label(txt);
             }
             ui.small(crate::localize::tr(ui.ctx(),"仅直接费×年维护率×30；未含折现、能源、更新或残值，非投资评价。"));
             ui.separator();
             ui.small(crate::localize::tr(ui.ctx(),"固定加成（非统计分位）"));
             ui.label(format!("+6.5%: {sym}{}",self.cost.risk_band.p80_estimate));
             ui.label(format!("+12.5%: {sym}{}",self.cost.risk_band.p90_estimate));
             ui.small(format!("{}: {} tCO2e",crate::localize::tr(ui.ctx(),"6D 隐含碳排"),self.cost.total_embodied_carbon_tco2e));
        });
        }

        if page==2{
        Self::group_box(ui, crate::localize::tr(ui.ctx(),"3. 费率管理与 BOQ 导出"), |ui| {
            let mut changed = None;
            for item in &self.doc.costing_config.fee_items {
                ui.horizontal(|ui| {
                    let mut enabled=item.enabled;
                    if ui.checkbox(&mut enabled, RichText::new(localized_fee_label(ui.ctx(),item)).size(10.5)).on_hover_text(format!("{} · {}",item.name,item.code)).changed() {
                        changed = Some((item.id.clone(),enabled));
                    }
                });
            }
            if let Some((id,enabled))=changed {self.stage_fee_enabled(&id,enabled);}
            ui.separator();
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.qto_cost_state.new_fee_name)
                        .desired_width(110.0)
                        .hint_text(crate::localize::tr(ui.ctx(),"费用名称")),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.qto_cost_state.new_fee_pct)
                        .desired_width(45.0)
                        .hint_text(crate::localize::tr(ui.ctx(),"%")),
                );
                if crate::icons::action_button_target(ui,SwIcon::InsertComponent,"新增自定义费用","",crate::localize::tr(ui.ctx(),"+ 添加"),true,false).clicked() {
                    match QtoCostState::parse_fee_pct(&self.qto_cost_state.new_fee_pct) {
                        Ok(pct) => {
                            let code = self.qto_cost_state.new_fee_code.clone();
                            let name = self.qto_cost_state.new_fee_name.clone();
                            self.add_quick_custom_fee(&code, &name, "Custom", pct);
                        }
                        Err(err) => self.notify(err, true),
                    }
                }
            });
            ui.separator();
            if crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"导出 BOQ CSV",true,false).clicked() {
                if self.doc.costing_config.standard_pack_id=="rics-nrm-intl"{self.export_nrm2_schedule();}else{let csv=self.project_csv();self.save_export_file("boq_priced_export.csv",csv.as_bytes());}
            }
        });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn compact_fee_units_preserve_charging_basis(){
        let c=eng_costing::CostingConfig::default();for f in c.fee_items{
            let t=compact_fee_label(&f);match f.basis{FeeBasis::FixedAmount=>{assert!(t.contains("USD"));assert!(!t.contains('%'));},FeeBasis::PerScheduleDay=>{assert!(t.contains("USD/天"));assert!(!t.contains('%'));},FeeBasis::PercentOfDirect=>assert!(t.contains("% 直接费")),FeeBasis::PercentOfSubtotal=>assert!(t.contains("非税小计")),FeeBasis::PercentOfSelected{..}=>assert!(t.contains("% 指定基数"))}
        }
    }
    #[test]
    fn qto_csv_export_and_fee_pct_validation() {
        let doc = seed::build_seed_project();
        let qto = eng_qto::run_qto_with_policy(&doc.entities,&doc.property_library,doc.costing_config.quantity_precision.as_ref());
        let csv = QtoCostState::export_qto_csv(&qto);
        assert!(csv.starts_with("LineID,Entity,PBS,CBS,Section,Description,Unit,RawQty"));
        assert!(csv.lines().count() > 3);

        assert_eq!(QtoCostState::parse_fee_pct("4.5"), Ok(dec!(4.5)));
        assert!(QtoCostState::parse_fee_pct("-1").is_err());
        assert!(QtoCostState::parse_fee_pct("150").is_err());
    }
}

#[test]
fn bilingual_cost_audit_exact_fee_and_incomplete_budget(){
 use crate::compact_ui_tests::{capture,click};
 let mut a=EngCraftDesktopApp::blank();
 let seed=seed::build_seed_project();
 let mut e=seed.entities.iter().find(|e|e.category==EntityCategory::BimWall).unwrap().clone();
 e.id=Uuid::new_v4();e.name="客户原名 A".into();e.origin=FixedPoint3D::ORIGIN;e.dims=ExactDimension3D::from_mm(1000,1000,1000);e.openings.clear();e.param_bindings=Default::default();e.property_overrides.clear();
 let mut mat=seed.property_library.get("mat-concrete-c35").unwrap().clone();mat.id="synthetic-cost".into();mat.name="验收合成费率".into();mat.physical.density_kg_m3=dec!(2000);mat.cost.unit="m3".into();mat.cost.currency=Currency::USD;mat.cost.labor_rate=Decimal::ZERO;mat.cost.material_rate=dec!(100);mat.cost.plant_rate=Decimal::ZERO;mat.cost.subcontract_rate=Decimal::ZERO;mat.cost.wastage_pct=Decimal::ZERO;
 e.property_id=Some(mat.id.clone());a.doc.property_library.profiles.insert(mat.id.clone(),mat);
 if let TagClassification::Classified{ref mut cbs,..}=e.classification{cbs.unit="m3".into();cbs.composite_recipe=None;}
 a.doc.entities=vec![e.clone()];
 let cfg=&mut a.doc.costing_config;cfg.follow_schedule=false;cfg.schedule_duration_days=10;
 cfg.fee_items=[("fixed", "Custom",FeeBasis::FixedAmount,dec!(20)),("days","Custom",FeeBasis::PerScheduleDay,dec!(10)),("pct","Custom",FeeBasis::PercentOfDirect,dec!(5)),("tax","Tax",FeeBasis::PercentOfSubtotal,dec!(10))].into_iter().map(|(id,category,basis,value)|CostFeeItem{id:id.into(),code:id.into(),name:id.into(),category:category.into(),basis,value,enabled:true}).collect();
 a.recompute_all();a.switch_module(ModuleId::Costing);
 assert_eq!(a.cost.direct_cost_total,dec!(100));assert_eq!(a.cost.grand_total_incl_tax,dec!(247.50));
 capture(&mut a,"UI02D_09_zh_cost");
 let before=serde_json::to_value(&a.doc).unwrap();a.ui_lang=UiLang::EnUs;capture(&mut a,"UI02D_09_en_cost");assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
 click(&mut a,"Rates & export");a.qto_cost_state.new_fee_name="客户原名费用".into();a.qto_cost_state.new_fee_pct="10".into();
 capture(&mut a,"UI02D_09_en_fees");
 click(&mut a,"+ Add");assert!(a.fee_pending());assert_eq!(a.cost.grand_total_incl_tax,dec!(247.50));a.fee_test_evidence("合成验收追加费用");click(&mut a,"Preview fee rules");click(&mut a,"Confirm fee rules");assert_eq!(a.doc.costing_config.fee_items.last().unwrap().name,"客户原名费用");// 09A resolves all non-tax fees before subtotal tax, even when appended later.
 assert_eq!(a.cost.grand_total_incl_tax,dec!(258.50));
 a.switch_module(ModuleId::Audit);click(&mut a,"Quantity / cost check");capture(&mut a,"UI02D_10_en_reconciliation");
 assert_eq!(a.cost.boq_lines.iter().map(|l|l.line_total).sum::<Decimal>(),a.cost.direct_cost_total);
 crate::audit::install_fixture_project_rules(&mut a);a.doc.entities[0].property_id=None;a.recompute_all();
 assert!(!a.cost.pricing_issues.is_empty());assert!(a.constraints.checks.iter().filter(|c|c.kind=="CUSTOM").any(|c|!c.passed));
 click(&mut a,"Rule checks");capture(&mut a,"UI02D_10_en_incomplete");
 a.ui_lang=UiLang::ZhCn;capture(&mut a,"UI02D_10_zh_incomplete");
 let ctx=egui::Context::default();assert_eq!(crate::localize::tr_engine(&ctx,"客户原名 A / 材料ID: CBS unit m3 vs material rate/carbon unit kg, not priced"),"客户原名 A / 材料ID：CBS单位 m3 与材料计价/碳因子单位 kg 不一致，未计价");
}
