use super::*;
use std::collections::{BTreeMap, HashSet};

#[derive(Default)]
pub(super) struct Manager {
    pub rules:Option<props::Plan>,
    pub hide_status: bool,
    pub review: Option<review::Review>,
    pub report: Option<(String, String)>,
    edit: Option<Edit>,
    expand: Option<bool>,
    clipboard: Vec<EngineeringEntity>,
}
impl Manager {
    pub(crate) fn has_pending_edit(&self)->bool{self.rules.is_some()||self.edit.is_some()}
    pub(crate) fn component_edit_pending(&self)->bool{self.edit.is_some()}
    pub(super) fn clear_project(&mut self) {
        let hide = self.hide_status;
        *self = Default::default();
        self.hide_status = hide;
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Edit,
    Delete,
    Copy,
}
struct Edit {
    revision: u32,
    ids: HashSet<Uuid>,
    mode: Mode,
    name: String,
    group: String,
    level: String,
    offset: [String; 3],
    material: Option<String>,
    color: String,
    field: String,
    value: String,
    template: Option<usize>,
    error: String,
}

impl EngCraftDesktopApp {
    pub(super) fn project_settings(&mut self, ui: &mut Ui) {
        let key = ui.id().with((&self.doc.project_id, "project"));
        let mut state = ui
            .data_mut(|d| d.get_temp::<(String, String)>(key))
            .unwrap_or_else(|| {
                (
                    self.doc.project_name.clone(),
                    self.doc.world_origin.crs_code.clone(),
                )
            });
        ui.label(crate::localize::tr(ui.ctx(),"工程名称"));
        ui.text_edit_singleline(&mut state.0);
        ui.label(crate::localize::tr(ui.ctx(),"坐标系标识（不变换坐标）"));
        ui.text_edit_singleline(&mut state.1);
        ui.data_mut(|d| d.insert_temp(key, state.clone()));
        if crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"应用工程设置",!state.0.trim().is_empty() && !state.1.trim().is_empty(),false)
            .clicked()
        {
            self.doc.project_name = state.0.trim().into();
            self.doc.world_origin.crs_code = state.1.trim().into();
            self.recompute_all();
            self.notify("工程设置已保存到当前修订", false);
        }
    }

    fn begin_edit(&mut self, ids: &[Uuid], mode: Mode)->bool {
        if self.manager.has_pending_edit(){self.notify("请先确认或取消其他工作候选",true);return false;}
        if ids.is_empty() {
            return false;
        }
        self.manager.edit = Some(Edit {
            revision: self.doc.revision,
            ids: ids.iter().copied().collect(),
            mode,
            name: String::new(),
            group: String::new(),
            level: String::new(),
            offset: Default::default(),
            material: None,
            color: String::new(),
            field: String::new(),
            value: String::new(),
            template: None,
            error: String::new(),
        });
        true
    }

    fn commit_edit(&mut self, d: &Edit) -> Result<(), String> {
        if self.doc.revision != d.revision {
            return Err("修订已变化，请关闭后重新选择".into());
        }
        if self.cad_active() {
            return Err("请先结束草图或特征编辑".into());
        }
        let mut selected = self
            .doc
            .entities
            .iter()
            .filter(|e| d.ids.contains(&e.id))
            .cloned()
            .collect::<Vec<_>>();
        if selected.is_empty() || selected.len() != d.ids.len() {
            return Err("目标已变化".into());
        }
        if d.mode != Mode::Copy && selected.iter().any(|e| e.locked_by.is_some()) {
            return Err("范围包含锁定构件，未进行任何修改".into());
        }
        if d.mode!=Mode::Delete && selected.iter().any(eng_bim::legacy_vertical_tank){return Err("旧立罐轴向和底顶待核，禁止改名改组直至来源复核 / Legacy vertical tank requires source review before editing".into());}
        if d.mode!=Mode::Delete && selected.iter().any(eng_bim::legacy_box_girder){return Err("旧箱梁截面待核，禁止改名改组直至来源复核 / Legacy box girder requires section review before editing".into());}
        if d.mode!=Mode::Delete && selected.iter().any(|e|eng_bim::reference_geometry_status(e)==eng_bim::ReferenceGeometryStatus::LegacySuspect){
            return Err("旧OBJ/DXF疑似参照，禁止改名改组直至来源复核 / Legacy OBJ/DXF reference requires review before editing".into());
        }
        if selected.iter().any(|e|e.is_reference_geometry())&&(d.material.is_some()||d.template.is_some()){
            return Err("参照几何不得赋实体材料或商业标签 / Reference geometry cannot receive solid material or commercial tags".into());
        }
        if (d.material.is_some()||d.template.is_some())&&(self.manager.rules.is_some()||self.material_has_pending()||self.doc.material_audit.len()>=4096||self.doc.revision==u32::MAX){return Err("请先确认或取消其他工作候选".into());}
        let mut property_audit=None;
        if d.mode == Mode::Delete {
            if d.ids.iter().any(|id|self.doc.activity_schedule.references_source(*id)){return Err("构件被当前独立活动计划引用；先解除活动链接".into());}
            if d.ids.iter().any(|id|self.doc.assembly_instances.layout.references_source(*id)){return Err("源构件仍被独立装配实例引用；先处理实例，禁止删除源几何".into());}
            self.doc.entities.retain(|e| !d.ids.contains(&e.id));
            self.hidden_ids.retain(|id| !d.ids.contains(id));
            self.transparent_ids.retain(|id| !d.ids.contains(id));
            self.doc
                .mates
                .retain(|m| !d.ids.contains(&m.entity_a_id) && !d.ids.contains(&m.entity_b_id));
            for e in &mut self.doc.entities {
                e.time.predecessors.retain(|id| !d.ids.contains(id));
            }
            self.selected_id = self.selected_id.filter(|id| !d.ids.contains(id));
        } else {
            let mut delta = [FixedLength::from_mm(0); 3];
            for (p, s) in delta.iter_mut().zip(&d.offset) {
                if !s.trim().is_empty() {
                    let n = s
                        .trim()
                        .parse::<Decimal>()
                        .map_err(|_| "位移必须是毫米数值")?;
                    if n.abs() > dec!(1000000000) {
                        return Err("位移超出范围".into());
                    }
                    *p = FixedLength::from_decimal_mm(n).map_err(|e| e.to_string())?;
                }
            }
            if !d.color.is_empty()
                && !(d.color.len() == 7
                    && d.color.starts_with('#')
                    && d.color[1..].bytes().all(|c| c.is_ascii_hexdigit()))
            {
                return Err("颜色格式应为 #RRGGBB".into());
            }
            if let Some(pid) = &d.material {
                if self.doc.property_library.get(pid).is_none_or(|p|p.validate().is_err()) {
                    return Err("材料不存在或无效".into());
                }
            }
            let templates = default_paired_templates();
            if d.template.is_some()&&selected.iter().map(|e|e.category).collect::<HashSet<_>>().len()>1{return Err("多种构件类别不能套用同一成对赋码模板".into());}
            let mut seq = self
                .doc
                .entities
                .iter()
                .filter_map(|e| e.classification.pbs().map(|p| p.sequence))
                .max()
                .unwrap_or(0);
            for e in &mut selected {
                if d.mode == Mode::Copy {
                    e.id = Uuid::new_v4();
                    e.locked_by = None;
                    e.name.push_str(" 副本");
                }
                if d.ids.len() == 1 && !d.name.trim().is_empty() {
                    e.name = d.name.trim().into();
                }
                if !d.group.trim().is_empty() {
                    e.assembly_group = d.group.trim().into();
                }
                if !d.level.trim().is_empty() {
                    e.storey = d.level.trim().into();
                }
                if !d.color.is_empty() {
                    e.color_hex = d.color.clone();
                }
                if let Some(pid) = &d.material {
                    e.property_id = Some(pid.clone());
                }
                if !d.field.trim().is_empty() {
                    e.property_overrides
                        .insert(format!("custom.{}", d.field.trim()), d.value.clone());
                }
                if delta.iter().any(|n| n.as_nm() != 0) {
                    if e.property_overrides.contains_key("custom.固定坐标") {
                        return Err(format!("{} 已固定坐标", e.name));
                    }
                    if e.param_bindings.x_expr.is_some()
                        || e.param_bindings.y_expr.is_some()
                        || e.param_bindings.z_expr.is_some()
                    {
                        return Err(format!("{} 位置由方程控制", e.name));
                    }
                    e.origin = e
                        .origin
                        .translate(delta[0], delta[1], delta[2])
                        .map_err(|e| e.to_string())?;
                    eng_core::ExactBBox3D::from_origin_and_dims(e.origin, e.dims)
                        .map_err(|e| e.to_string())?;
                }
                if let Some(i) = d.template {
                    let t = templates.get(i).ok_or("无效赋码模板")?;
                    if (t.id=="tpl-nrm2-ws11-slab"&&e.category!=EntityCategory::BimSlab)||(t.id=="tpl-nrm2-ws11-wall"&&e.category!=EntityCategory::BimWall)||(t.id=="tpl-nrm2-ws11-beam"&&e.category!=EntityCategory::BimBeam)||(t.id=="tpl-nrm2-ws11-column"&&e.category!=EntityCategory::BimColumn)||(t.id=="tpl-nrm2-ws15-beam"&&e.category!=EntityCategory::BimBeam)||(t.id=="tpl-nrm2-ws15-column"&&e.category!=EntityCategory::BimColumn){return Err("NRM2首批设计模板与构件类别不符".into());}
                    let n=if d.mode!=Mode::Copy{e.classification.pbs().map(|p|p.sequence)}else{None};
                    let n=if let Some(n)=n{n}else{seq=seq.checked_add(1).ok_or("编号已用尽")?;seq};
                    let pbs = PbsTag::new(
                        &self.doc.project_code,
                        RibaStage::S4TechnicalDesign,
                        &e.storey,
                        &t.uniclass_code,
                        &t.role,
                        n,
                        &e.name,
                    )
                    .map_err(|e| e.to_string())?;
                    let cbs = CbsTag::new(
                        &self.doc.costing_config.standard_pack_id,
                        &t.cbs_code,
                        &t.nrm_work_section,
                        &t.boq_description,
                        &t.unit,
                        t.composite_recipe.as_deref(),
                    )
                    .map_err(|e| e.to_string())?;
                    e.classification = TagClassification::Classified { pbs, cbs };
                } else if let TagClassification::Classified { pbs, .. } = &mut e.classification {
                    if d.mode == Mode::Copy {
                        seq = seq.checked_add(1).ok_or("编号已用尽")?;
                        pbs.sequence = seq;
                    }
                    if d.mode == Mode::Copy || !d.name.trim().is_empty() {
                        pbs.title = e.name.clone();
                    }
                    if !d.level.trim().is_empty() {
                        pbs.zone_level = e.storey.clone();
                    }
                }
            }
            if d.mode == Mode::Copy {
                self.stage("创建独立副本".into(), selected);
                return Ok(());
            }
            let mut edits: BTreeMap<_, _> = selected.into_iter().map(|e| (e.id, e)).collect();
            if !self
                .doc
                .entities
                .iter()
                .any(|e| edits.get(&e.id).is_some_and(|new| e != new))
            {
                return Err("没有需要提交的更改".into());
            }
            let changes=self.doc.entities.iter().filter_map(|e|edits.get(&e.id).filter(|n|n.property_id!=e.property_id||n.classification!=e.classification).map(|n|(e,n))).collect::<Vec<_>>();
            if !changes.is_empty(){
                let before=serde_json::json!(changes.iter().map(|(e,_)|serde_json::json!({"entity_id":e.id,"property_id":e.property_id,"classification":e.classification})).collect::<Vec<_>>());
                let after=serde_json::json!(changes.iter().map(|(_,e)|serde_json::json!({"entity_id":e.id,"property_id":e.property_id,"classification":e.classification})).collect::<Vec<_>>());
                property_audit=Some((before,after,changes.iter().map(|(e,_)|e.id).collect::<Vec<_>>()));
            }
            for mate in &mut self.doc.mates {
                if let Some(e) = edits.get(&mate.entity_a_id) {
                    mate.entity_a_name = e.name.clone();
                }
                if let Some(e) = edits.get(&mate.entity_b_id) {
                    mate.entity_b_name = e.name.clone();
                }
            }
            for e in &mut self.doc.entities {
                if let Some(new) = edits.remove(&e.id) {
                    *e = new;
                }
            }
        }
        if let Some((before,after,targets))=property_audit{self.material_changed("tree_scoped_property_update",before,after,targets);}
        else{self.recompute_all();}
        self.motion4d_state.loaded_entity_id = None;
        self.vp.fit_next = true;
        self.notify(
            format!(
                "已更新 {} 件 · Rev {} · 已重算清单和造价",
                d.ids.len(),
                self.doc.revision
            ),
            false,
        );
        Ok(())
    }

    pub(super) fn manager_windows(&mut self, ctx: &egui::Context) {
        self.rule_window(ctx);
        if let Some((title, text)) = &self.manager.report {
            let mut open = true;
            egui::Window::new(crate::localize::tr_message(ctx,title))
                .id(egui::Id::new("manager-report"))
                .open(&mut open)
                .default_width(490.)
                .vscroll(true)
                .show(ctx, |ui| {
                    let app_report=matches!(title.as_str(),"草图轮廓诊断"|"工程图导出前检查"|"工程图出图检查"|"IFC 4.3 实体导出"|"IFC 4.3 导出阻断"|"STEP AP242 导出阻断"|"CAD交换未完成"|"CAD实体交换完成"|"模型水平截面DXF导出"|"模型水平截面DXF阻断");let shown=if matches!(title.as_str(),"模型水平截面DXF导出"|"模型水平截面DXF阻断"|"SolidCraft实体导出阻断"|"MuJoCo动力学导出阻断"|"MuJoCo静态可视包络导出"|"模型包络预览JSON导出"|"模型包络预览阻断"){text.lines().map(|line|crate::localize::tr_message(ui.ctx(),line)).collect::<Vec<_>>().join("\n")}else if app_report{crate::localize::tr_report(ui.ctx(),text)}else{text.clone()};ui.label(&shown);
                    if crate::icons::action_button(ui,crate::icons::SwIcon::Copy,"复制内容",true,false).clicked() {
                        ctx.copy_text(shown);
                    }
                });
            if !open {
                self.manager.report = None;
            }
        }
        let Some(mut d) = self.manager.edit.take() else {
            return;
        };
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new(crate::localize::tr(ctx,match d.mode{Mode::Copy=>"创建副本",Mode::Delete=>"确认删除范围",Mode::Edit=>"配置属性"})).open(&mut open).vscroll(true).default_width(410.).show(ctx,|ui|{
            ui.strong(crate::localize::tr_message(ui.ctx(),format!("Rev {} · 选中 {} 个构件",d.revision,d.ids.len())));
            for e in self.doc.entities.iter().filter(|e|d.ids.contains(&e.id)).take(4){ui.label(format!("{} / {} / {}",e.assembly_group,e.storey,e.name));}
            if d.mode==Mode::Delete{
                let mates=self.doc.mates.iter().filter(|m|d.ids.contains(&m.entity_a_id)||d.ids.contains(&m.entity_b_id)).count();
                if d.ids.iter().any(|id|self.doc.assembly_instances.layout.references_source(*id)){ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"范围包含独立装配实例的源构件，删除将被拒绝。"));}
                let q=self.qto.lines.iter().filter(|l|d.ids.contains(&l.entity_id)).count();
                let cost:Decimal=self.cost.boq_lines.iter().filter(|l|d.ids.contains(&l.entity_id)).map(|l|l.line_total).sum();
                ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("将移除 {mates} 条配合、{q} 条清单，涉及直接费 {} {cost}。工程图与工期将重算，仿真与变更结果失效。不会删除历史共享版本。本操作不可撤销。",self.cost.currency.code())));
            }else{
                ui.label(crate::localize::tr(ui.ctx(),"留空保留原值 · 输入新分组或楼层即可移入"));
                if d.ids.len()==1{field(ui,"名称",&mut d.name);}
                field(ui,"分组",&mut d.group);field(ui,"楼层",&mut d.level);
                for (i,p) in d.offset.iter_mut().enumerate(){field(ui,["ΔX mm","ΔY mm","ΔZ mm"][i],p);}
                field(ui,"颜色 #RRGGBB",&mut d.color);
                field(ui,"自定义属性名",&mut d.field);field(ui,"属性值",&mut d.value);
                egui::ComboBox::from_label(crate::localize::tr(ui.ctx(),"材料")).selected_text(d.material.as_deref().unwrap_or(crate::localize::tr(ui.ctx(),"保持原值"))).show_ui(ui,|ui|{
                    ui.selectable_value(&mut d.material,None,crate::localize::tr(ui.ctx(),"保持原值"));
                    for (pid,p) in &self.doc.property_library.profiles{ui.selectable_value(&mut d.material,Some(pid.clone()),&p.name);}
                });
                let templates=default_paired_templates();
                egui::ComboBox::from_label(crate::localize::tr(ui.ctx(),"PBS/CBS 成对赋码")).selected_text(d.template.map_or(crate::localize::tr(ui.ctx(),"保持原值"),|i|templates[i].label.as_str())).show_ui(ui,|ui|{
                    ui.selectable_value(&mut d.template,None,crate::localize::tr(ui.ctx(),"保持原值"));
                    for (i,t) in templates.iter().enumerate(){ui.selectable_value(&mut d.template,Some(i),&t.label);}
                });
            }
            ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),&d.error));
            ui.horizontal(|ui|{
                apply=crate::icons::action_button(ui,match d.mode{Mode::Edit=>SwIcon::CheckOk,Mode::Copy=>SwIcon::Copy,Mode::Delete=>SwIcon::Trash},match d.mode{Mode::Edit=>"应用并重算",Mode::Copy=>"预览副本",Mode::Delete=>"确认删除"},true,false).clicked();
                cancel=crate::icons::action_button(ui,SwIcon::ClearX,"取消",true,false).clicked();
            });
        });
        if !open || cancel {
            return;
        }
        if apply {
            match self.commit_edit(&d) {
                Ok(()) => return,
                Err(e) => d.error = e,
            }
        }
        self.manager.edit = Some(d);
    }
    fn node_menu(&mut self, ui: &mut Ui, ids: &[Uuid]) {
        macro_rules! act {
            ($label:expr,$body:expr) => {
                if ui.button(crate::localize::tr(ui.ctx(),$label)).clicked() {
                    ui.close_menu();
                    $body;
                }
            };
        }
        act!(
            "配置属性 · 名称 / 分组 / 楼层 / 材料 / 赋码",
            self.begin_edit(ids, Mode::Edit)
        );
        act!("创建副本", self.begin_edit(ids, Mode::Copy));
        act!(
            "复制构件",
            self.manager.clipboard = self
                .doc
                .entities
                .iter()
                .filter(|e| ids.contains(&e.id))
                .cloned()
                .collect()
        );
        ui.separator();
        act!("显示", self.hidden_ids.retain(|id| !ids.contains(id)));
        act!("隐藏", self.hidden_ids.extend(ids.iter().copied()));
        act!("隔离并定位", {
            self.hidden_ids = self
                .doc
                .entities
                .iter()
                .filter(|e| !ids.contains(&e.id))
                .map(|e| e.id)
                .collect();
            self.vp.fit_next = true;
        });
        act!("切换透明", {
            for &id in ids {
                if !self.transparent_ids.insert(id) {
                    self.transparent_ids.remove(&id);
                }
            }
        });
        act!("移出分组，保留构件", {
            if self.begin_edit(ids, Mode::Edit){
                if let Some(d) = &mut self.manager.edit {
                    d.group = "未分组构件".into();
                }
            }
        });
        act!("查看工期、清单与碰撞", self.scope_report(ids));
        if ids.len() == 1 {
            let id = ids[0];
            ui.menu_button(crate::localize::tr(ui.ctx(),"几何与特征"), |ui| {
                self.selected_id = Some(id);
                let traced=self.doc.entities.iter().any(|e|e.id==id && e.property_overrides.contains_key("cad.source_sketch_id"));
                if ui.add_enabled(traced,egui::Button::new(crate::localize::tr(ui.ctx(),"编辑来源草图"))).on_disabled_hover_text(crate::localize::tr(ui.ctx(),"该构件没有可追溯的来源草图记录")).clicked(){self.edit_entity_source_sketch(id);ui.close_menu();}
                self.feature_menu(ui);
            });
            ui.menu_button(crate::localize::tr(ui.ctx(),"跨模块定位"), |ui| {
                for m in ModuleId::ALL {
                    if ui.button(crate::localize::module_label(m,self.ui_lang)).clicked() {
                        self.selected_id = Some(id);
                        self.navigate(m);
                        self.selected_id = Some(id);
                        self.motion4d_state.loaded_entity_id = None;
                        self.props_sync_selected_profile();
                        ui.close_menu();
                    }
                }
            });
            ui.menu_button(crate::localize::tr(ui.ctx(),"配置解析算例"), |ui| {
                for (label, domain) in [
                    ("静力", SimulationDomain::PhysicalStructural),
                    ("热传导", SimulationDomain::PhysicalThermal),
                    ("腐蚀", SimulationDomain::ChemicalCorrosion),
                    ("电磁", SimulationDomain::ElectromagneticEmc),
                ] {
                    if ui.button(crate::localize::tr(ui.ctx(),label)).clicked() {
                        self.run_sim_for_entity(id,domain);
                        ui.close_menu();
                    }
                }
            });
        }
        ui.separator();
        act!("删除构件…", self.begin_edit(ids, Mode::Delete));
    }
    fn scope_report(&mut self, ids: &[Uuid]) {
        let ids: HashSet<_> = ids.iter().copied().collect();
        let mut lines = Vec::new();
        let mut subtotal = Decimal::ZERO;
        let mut carbon = Decimal::ZERO;
        let mut units = BTreeMap::new();
        for row in self.qto.lines.iter().filter(|q| ids.contains(&q.entity_id)) {
            *units
                .entry((&row.cbs_code, &row.unit))
                .or_insert(Decimal::ZERO) += row.billable_quantity;
        }
        let plan = schedule::plan(&self.doc.entities);
        if let Err(e) = &plan {
            lines.push(format!("无法计算关键路径 · {e}"))
        }
        for (i, e) in self
            .doc
            .entities
            .iter()
            .enumerate()
            .filter(|(_, e)| ids.contains(&e.id))
        {
            let slack = plan
                .as_ref()
                .map(|p| format!(" · 总时差 {} 天", p[i].2))
                .unwrap_or_default();
            let status = if e.classification.pbs().is_none() {
                " · 未赋码"
            } else {
                ""
            };
            lines.push(format!(
                "{} · D{}–{}{}{}",
                e.name, e.time.start_day, e.time.end_day, slack, status
            ));
        }
        for ((code, unit), qty) in units {
            lines.push(format!("计量汇总 · {code} · {qty} {unit}"))
        }
        for row in &self.cost.boq_lines {
            if ids.contains(&row.entity_id) {
                subtotal += row.line_total;
                carbon += row.embodied_carbon_kgco2e;
                lines.push(format!(
                    "{} · {} · {} {} × {} = {}",
                    row.entity_name,
                    row.cbs_code,
                    row.billable_quantity,
                    row.unit,
                    row.composite_unit_rate,
                    row.line_total
                ));
            }
        }
        for c in &self.constraints.clashes {
            if ids.contains(&c.entity_a_id) || ids.contains(&c.entity_b_id) {
                lines.push(format!(
                    "{} ↔ {} · {}",
                    c.entity_a_name, c.entity_b_name, c.severity
                ));
            }
        }
        if lines.is_empty() {
            lines.push("范围内没有计价清单或碰撞，请核实赋码状态。".into());
        }
        lines.insert(
            0,
            format!(
                "{} 件 · 直接费 {} {}（未分摊费用与税） · 隐含碳 {} kgCO₂e",
                ids.len(),
                self.cost.currency.code(),
                subtotal,
                carbon
            ),
        );
        self.show_report("选区工期、清单与碰撞", lines.join("\n"));
    }
    pub(super) fn manager_tree(&mut self, ui: &mut Ui) {
        if self.active_module==ModuleId::Features{
            let mut page=self.sidebar.pages[1];let nodes=[crate::compact_ui::TreeEntry::new(0,"构件树",SwIcon::TreeAssembly),crate::compact_ui::TreeEntry::new(1,"特征历史",SwIcon::TreePart)];crate::compact_ui::tree(ui,"模型",&nodes,&mut page);self.sidebar.pages[1]=page;ui.separator();if page==1{self.model_feature_history_ui(ui,self.selected_id);return;}
        }
        ui.spacing_mut().indent = 10.;
        ui.add(
            egui::TextEdit::singleline(&mut self.tree_filter)
                .hint_text(crate::localize::tr(ui.ctx(),"构件 / 分组 / 楼层 / 材料 / 属性"))
                .desired_width(f32::INFINITY),
        );
        let q = self.tree_filter.trim().to_lowercase();
        let mut groups = BTreeMap::<String, BTreeMap<String, Vec<usize>>>::new();
        for (i, e) in self.doc.entities.iter().enumerate() {
            let mat = e
                .property_id
                .as_ref()
                .and_then(|k| self.doc.property_library.get(k))
                .map_or("", |m| m.name.as_str());
            if !q.is_empty()
                && ![&e.name, &e.storey, &e.assembly_group, mat]
                    .iter()
                    .any(|x| x.to_lowercase().contains(&q))
                && !e.property_overrides.iter().any(|(k, v)| {
                    k.starts_with("custom.") && format!("{k} {v}").to_lowercase().contains(&q)
                })
            {
                continue;
            }
            let key = if e.assembly_group.is_empty() {
                "未分组构件"
            } else {
                &e.assembly_group
            };
            groups
                .entry(key.into())
                .or_default()
                .entry(e.storey.clone())
                .or_default()
                .push(i);
        }
        let all_nodes = self.manager.expand.take();
        let expand = if q.is_empty() { all_nodes } else { Some(true) };
        let title = format!("{} · R{}", self.doc.project_name, self.doc.revision);
        let root=egui::CollapsingHeader::new(title).id_salt("engos-root").default_open(true).show(ui,|ui|{
            ui.horizontal_wrapped(|ui|{
                if crate::icons::action_button(ui,crate::icons::SwIcon::DesignLibraryBooks,"材料库",true,false).clicked(){self.task_tab=TaskTab::Library;}
                if crate::icons::action_button(ui,crate::icons::SwIcon::Equations,"方程式",true,false).clicked(){self.open_properties();}
                if crate::icons::action_button(ui,crate::icons::SwIcon::EyeVisible,"全部显示",true,false).clicked(){self.hidden_ids.clear();self.vp.fit_next=true;}
            });
            ui.collapsing(crate::localize::tr(ui.ctx(),"参考几何"),|ui|{
                ui.label(&self.doc.world_origin.crs_code);
                for (name,dir) in [("前视基准面",[0,-1,0]),("上视基准面",[0,0,1]),("右视基准面",[1,0,0])]{if crate::icons::action_button(ui,match name{"前视基准面"=>SwIcon::RefPlane,"上视基准面"=>SwIcon::DrawingSheet,_=>SwIcon::ViewCubeIcon},name,true,false).clicked(){self.vp.show_ref_planes=true;self.orient_view(dir);}}
                ui.checkbox(&mut self.vp.show_origin,crate::localize::tr(ui.ctx(),"显示原点"));
            });
            if groups.is_empty(){ui.label(crate::localize::tr(ui.ctx(),if q.is_empty(){"暂无构件"}else{"未找到匹配构件"}));}
            for (group,levels) in groups{
                let ids:Vec<_>=levels.values().flatten().map(|&i|self.doc.entities[i].id).collect();
                let g=egui::CollapsingHeader::new(format!("{} ({})",group,ids.len())).id_salt(("group",&group)).default_open(true).open(expand).show(ui,|ui|{
                    for (level,indices) in levels{
                        let ids:Vec<_>=indices.iter().map(|&i|self.doc.entities[i].id).collect();
                        let l=egui::CollapsingHeader::new(format!("{} ({})",level,ids.len())).id_salt(("level",&group,&level)).default_open(true).open(expand).show(ui,|ui|{
                            for idx in indices{
                                let e=&self.doc.entities[idx];
                                let id=e.id;
                                let mut flags=Vec::new();
                                if e.is_reference_geometry(){flags.push(crate::localize::tr(ui.ctx(),"参照"));}else if !e.classification.is_classified(){flags.push(crate::localize::tr(ui.ctx(),"待赋码"));}
                                if self.hidden_ids.contains(&id){flags.push(crate::localize::tr(ui.ctx(),"隐藏"));}
                                if idx>=self.rollback_limit{flags.push(crate::localize::tr(ui.ctx(),"回退"));}
                                if e.time.is_temporary{flags.push(crate::localize::tr(ui.ctx(),"临时"));}
                                if e.locked_by.is_some(){flags.push(crate::localize::tr(ui.ctx(),"锁定"));}
                                if self.constraints.clashes.iter().any(|c|c.severity=="HARD_CLASH" && (c.entity_a_id==id||c.entity_b_id==id)){flags.push(crate::localize::tr(ui.ctx(),"碰撞"));}
                                if self.sim_result.as_ref().is_some_and(|s|s.entity_id==id){flags.push(crate::localize::tr(ui.ctx(),"已估算"));}
                                if self.cost.boq_lines.iter().any(|l|l.entity_id==id){flags.push(crate::localize::tr(ui.ctx(),"已计价"));}
                                let name=e.name.clone();let tip=format!("{}\n{}\n{}",name,id,flags.join(" · "));
                                let color=if self.hidden_ids.contains(&id)||idx>=self.rollback_limit{SW_MUTED}else if !e.classification.is_classified(){SW_ERR}else{SW_TEXT};
                                let mut state=egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(),ui.make_persistent_id(("component",id)),false);
                                if let Some(all)=all_nodes{state.set_open(all);}
                                state.show_header(ui,|ui|{
                                    let r=ui.selectable_label(self.selected_id==Some(id),RichText::new(format!("{} {}",name,flags.join(" "))).color(color).size(11.)).on_hover_text(tip);
                                    if r.clicked()||r.secondary_clicked(){self.selected_id=Some(id);self.motion4d_state.loaded_entity_id=None;self.props_sync_selected_profile();}
                                    if r.double_clicked(){self.open_properties();}
                                    r.context_menu(|ui|self.node_menu(ui,&[id]));
                                    if self.display_pane_open && crate::icons::action_button_target(ui,if self.hidden_ids.contains(&id){SwIcon::EyeHidden}else{SwIcon::EyeVisible},if self.hidden_ids.contains(&id){"显示"}else{"隐藏"},&name,if self.hidden_ids.contains(&id){"显示"}else{"隐藏"},true,false).clicked() && !self.hidden_ids.remove(&id){self.hidden_ids.insert(id);}
                                }).body(|ui|{
                                    let ent=self.doc.entities[idx].clone();
                                    self.component_properties(ui,&ent);
                                    ui.collapsing(crate::localize::tr(ui.ctx(),"特征"),|ui|{ui.label(crate::localize::tr_message(ui.ctx(),format!("{} · 开洞 {}",crate::localize::category_label(ent.category,self.ui_lang),ent.openings.len())));if let Some(source)=ent.property_overrides.get("cad.source_sketch_id"){ui.label(crate::localize::tr_message(ui.ctx(),format!("草图来源 {} · v{}",source,ent.property_overrides.get("cad.source_sketch_version").map(String::as_str).unwrap_or("未知"))));if crate::icons::action_button(ui,SwIcon::SketchRect,"编辑来源草图",true,false).clicked(){self.edit_entity_source_sketch(id);}}if crate::icons::action_button(ui,crate::icons::SwIcon::ExtrudeBoss,"编辑特征",true,false).clicked(){self.selected_id=Some(id);self.navigate(ModuleId::Features);}ui.collapsing(crate::localize::tr(ui.ctx(),"持久特征历史"),|ui|self.model_feature_history_ui(ui,Some(id)));});
                                    if crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"关联清单与碰撞",true,false).clicked(){self.scope_report(&[id]);}
                                });
                            }
                        });
                        l.header_response.context_menu(|ui|self.node_menu(ui,&ids));
                    }
                });
                g.header_response.context_menu(|ui|self.node_menu(ui,&ids));
            }
        });
        root.header_response.context_menu(|ui| {
            if ui.button(crate::localize::tr(ui.ctx(),"保存工程包")).clicked() {
                self.export_format("ecp");
                ui.close_menu();
            }
            self.save_as_menu(ui);
            if ui.button(crate::localize::tr(ui.ctx(),"导出工程交付包")).clicked() {
                self.deliver();
                ui.close_menu();
            }
            if ui.button(crate::localize::tr(ui.ctx(),"重建模型")).clicked() {
                self.rebuild_checked();
                ui.close_menu();
            }
            ui.menu_button(crate::localize::tr(ui.ctx(),"工程设置"), |ui| self.project_settings(ui));
            if ui
                .add_enabled(
                    !self.manager.clipboard.is_empty(),
                    egui::Button::new(crate::localize::tr(ui.ctx(),"粘贴构件")),
                )
                .clicked()
            {
                let mut copies = self.manager.clipboard.clone();
                for e in &mut copies {
                    e.id = Uuid::new_v4();
                    e.locked_by = None;
                    e.name.push_str(" 副本");
                }
                self.stage("粘贴构件".into(), copies);
                ui.close_menu();
            }
            for (label, state) in [("展开全部", true), ("折叠全部", false)] {
                if ui.button(crate::localize::tr(ui.ctx(),label)).clicked() {
                    self.manager.expand = Some(state);
                    ui.close_menu();
                }
            }
        });
        ui.add(
            egui::Slider::new(&mut self.rollback_limit, 0..=self.doc.entities.len()).text(crate::localize::tr(ui.ctx(),"回退")),
        );
    }
}
fn field(ui: &mut Ui, name: &str, text: &mut String) {
    ui.horizontal(|ui| {
        ui.label(crate::localize::tr(ui.ctx(),name));
        ui.text_edit_singleline(text);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atomic_tree_edits() {
        let mut app = EngCraftDesktopApp::initial();
        let rev = app.doc.revision;
        let count = app.doc.entities.len();
        let id = app.doc.entities[0].id;
        app.begin_edit(&[id], Mode::Edit);
        let mut d = app.manager.edit.take().unwrap();
        d.offset[0] = "abc".into();
        assert!(app.commit_edit(&d).is_err());
        assert_eq!(app.doc.revision, rev);
        d.offset[0].clear();
        d.name = "测试".into();
        app.commit_edit(&d).unwrap();
        assert_eq!(app.doc.entities[0].name, "测试");
        assert!(app.commit_edit(&d).is_err());
        app.begin_edit(&[id], Mode::Copy);
        let d = app.manager.edit.take().unwrap();
        app.commit_edit(&d).unwrap();
        assert_eq!(app.doc.entities.len(), count);
        app.accept_proposal();
        assert_eq!(app.doc.entities.len(), count + 1);
        let copy = app.doc.entities.last().unwrap().id;
        assert_ne!(copy, id);
        app.begin_edit(&[copy], Mode::Delete);
        let d = app.manager.edit.take().unwrap();
        app.commit_edit(&d).unwrap();
        assert_eq!(app.doc.entities.len(), count);
        assert_eq!(app.doc.revision, rev + 3);
    }
    #[test]
    fn referenced_assembly_source_cannot_be_deleted(){
        let mut a=EngCraftDesktopApp::initial();let id=a.doc.entities[0].id;let count=a.doc.entities.len();let rev=a.doc.revision;
        a.doc.assembly_instances.layout.instances.push(eng_bim::AssemblyOccurrence{id:Uuid::new_v4(),name:"test reference".into(),group:None,source_id:id,source_revision:rev,source_geometry_sha256:"test".into(),local_origin:FixedPoint3D::ORIGIN,fixed:false,suppressed:true,quarter_turns:0});
        a.begin_edit(&[id],Mode::Delete);let d=a.manager.edit.take().unwrap();assert!(a.commit_edit(&d).unwrap_err().contains("独立装配实例"));
        assert_eq!(a.doc.entities.len(),count);assert_eq!(a.doc.revision,rev);assert!(a.doc.entities.iter().any(|e|e.id==id));
    }

}
