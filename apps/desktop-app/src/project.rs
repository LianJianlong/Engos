use super::*;

impl EngCraftDesktopApp {
    pub(super) fn project_tree(&mut self, ui: &mut Ui) {
        ui.strong(format!(
            "{} · Rev {}",
            self.doc.project_code, self.doc.revision
        ));
        for (title, range) in [
            ("设计与定义", 0..4),
            ("验证与施工", 4..7),
            ("商务与交付", 7..12),
        ] {
            egui::CollapsingHeader::new(crate::localize::tr(ui.ctx(),title))
                .default_open(true)
                .show(ui, |ui| {
                    for i in range {
                        let m = ModuleId::ALL[i];
                        let status = match self.doc.workflow.steps[i] {
                            eng_bundle::StepStatus::Done => "✓",
                            eng_bundle::StepStatus::Skipped => "–",
                            _ => "○",
                        };
                        if ui
                            .selectable_label(
                                self.active_module == m,
                                format!("{status} {}", crate::localize::module_label(m,self.ui_lang)),
                            )
                            .clicked()
                            && self.active_module != m
                        {
                            self.switch_module(m);
                            self.task_tab = TaskTab::Tree;
                        }
                    }
                });
        }
        let mut groups = std::collections::BTreeMap::new();
        for e in &self.doc.entities {
            groups
                .entry(format!("{:?}", e.category))
                .or_insert_with(Vec::new)
                .push(e);
        }
        for (kind, items) in groups {
            ui.collapsing(format!("{kind} ({})", items.len()), |ui| {
                for e in items {
                    ui.push_id(e.id, |ui| {
                        if ui
                            .selectable_label(self.selected_id == Some(e.id), &e.name)
                            .clicked()
                        {
                            self.selected_id = Some(e.id);
                            self.vp.fit_next = true;
                        }
                    });
                }
            });
        }
    }

    pub(super) fn audit_panel(&mut self, ui: &mut Ui) {
        let mut page=self.sidebar.pages[9];
        let nodes=[crate::compact_ui::TreeEntry::new(0,"规则检查",SwIcon::RuleBolt),crate::compact_ui::TreeEntry::new(1,"问题定位",SwIcon::ProbeSensor),crate::compact_ui::TreeEntry::new(2,"量价核对",SwIcon::CostingBoq),crate::compact_ui::TreeEntry::new(3,"项目阈值",SwIcon::RuleBolt),crate::compact_ui::TreeEntry::new(4,"审计快照",SwIcon::ProbeSensor),crate::compact_ui::TreeEntry::new(5,"整改跟踪",SwIcon::TreeFolder),crate::compact_ui::TreeEntry::new(6,"NRM2 局部审阅交付",SwIcon::ExportArrow),crate::compact_ui::TreeEntry::new(7,"WS15 局部加工审阅",SwIcon::ExportArrow),crate::compact_ui::TreeEntry::new(8,"WS15 离线核验",SwIcon::ProbeSensor)];
        crate::compact_ui::tree(ui,"工程审计",&nodes,&mut page);self.sidebar.pages[9]=page;ui.separator();
        if page==3{self.audit_rule_panel(ui);return;}
        if page==4{self.audit_snapshot_panel(ui);return;}
        if page==5{self.issue_register_panel(ui);return;}
        if page==6{self.nrm_delivery_panel(ui);return;}
        if page==7{self.steel_delivery_panel(ui);return;}
        if page==8{self.steel_verify_panel(ui);return;}

        if crate::icons::action_button(ui,SwIcon::Print,"导出可打印报告（HTML）",true,false).clicked() {
            self.export_audit();
        }
        ui.small(crate::localize::tr(ui.ctx(),"需人工复核"));
        ui.small(crate::localize::tr(ui.ctx(),"项目限值为当前设定，不代表通用规范。"));
        if crate::icons::action_button(ui,SwIcon::RebuildTrafficLight,"重新核算",true,false).clicked() {
            self.refresh_document();
        }
        if page==0{for c in &self.constraints.checks {
            ui.colored_label(
                if c.passed { SW_OK } else { Color32::DARK_RED },
                format!("{} · {}", crate::localize::tr(ui.ctx(),if c.passed { "通过" } else { "复核" }),if c.id.starts_with("chk-")||matches!(c.id.as_str(),"rule-budget"|"rule-carbon"){crate::localize::tr_engine(ui.ctx(),&c.title)}else{c.title.clone()}),
            );
            ui.label(crate::localize::tr_message(ui.ctx(),format!("实测 {} / 阈值 {}", crate::localize::tr_engine(ui.ctx(),&c.actual_value), crate::localize::tr_engine(ui.ctx(),&c.threshold))))
                .on_hover_text(crate::localize::tr_engine(ui.ctx(),&c.message));
        }}
        ui.separator();
        if page==1{let hard = self
            .constraints
            .clashes
            .iter()
            .filter(|c| c.severity == "HARD_CLASH")
            .count();
        ui.horizontal_wrapped(|ui|{
            ui.label(crate::localize::tr_message(ui.ctx(),format!("4D 干涉/候选 · {hard}")));
            if crate::icons::action_button(ui,SwIcon::Motion4D,"碰撞复核",true,false).clicked(){self.switch_module(ModuleId::Motion4D);}
        });
        ui.horizontal_wrapped(|ui|{
            ui.label(crate::localize::tr_message(ui.ctx(),format!("未赋码 · {}",self.qto.unclassified_draft_ids.len())));
            if crate::icons::action_button(ui,SwIcon::DualTags,"赋码核查",true,false).clicked(){self.switch_module(ModuleId::Props);}
        });
        }
        if page==2{let total: Decimal = self.cost.boq_lines.iter().map(|l| l.line_total).sum();
        ui.label(crate::localize::tr_message(ui.ctx(),format!(
            "BOQ 明细合计 {} {}\n与直接费差额 {}",
            self.cost.currency_symbol,
            total,
            total - self.cost.direct_cost_total
        )));
        if crate::icons::action_button(ui,SwIcon::CostingBoq,"核对项目造价",true,false).clicked() {
            self.switch_module(ModuleId::Costing);
        }}
    }
}

pub(super) const NOTES: [&str; 3] = ["BOQ.备品备件", "BOQ.标签", "BOQ.自定义"];

impl EngCraftDesktopApp {
    pub(super) fn boq_notes(&mut self, ui: &mut Ui) {
        ui.collapsing(crate::localize::tr(ui.ctx(),"清单附注（不参与计价）"), |ui| {
            let Some(e) = self
                .doc
                .entities
                .iter_mut()
                .find(|e| Some(e.id) == self.selected_id)
            else {
                ui.label(crate::localize::tr(ui.ctx(),"先在清单中选择构件"));
                return;
            };
            ui.strong(&e.name);
            for key in NOTES {
                ui.label(crate::localize::tr(ui.ctx(),&key[4..]));
                let mut value = e.property_overrides.get(key).cloned().unwrap_or_default();
                if ui.text_edit_singleline(&mut value).changed() {
                    if value.is_empty() {
                        e.property_overrides.remove(key);
                    } else {
                        e.property_overrides.insert(key.into(), value);
                    }
                    self.doc.revision += 1;
                    self.doc.updated_at = Utc::now();
                }
            }
        });
    }
    pub(super) fn project_csv(&self) -> String {
        eng_costing::export_boq_csv_with_notes(&self.cost, |id| {
            let e = self.doc.entities.iter().find(|e| e.id == id);
            NOTES.map(|key| {
                e.and_then(|e| e.property_overrides.get(key))
                    .cloned()
                    .unwrap_or_default()
            })
        })
    }
}

impl EngCraftDesktopApp {
    pub(super) fn start_project(&mut self) {
        if let Err(e)=self.prepare_workspace_transition("新建工程"){self.notify(e,true);return;}
        let doc=blank_document();
        self.project_file=format!("{}.ecp",doc.project_code);
        self.sync.detach();
        self.vp=ViewportState::default();
        self.tree_filter.clear();
        self.dxf_text.clear();
        self.ai_prompt.clear();
        self.drawer_open=false;
        self.task_pinned=false;
        self.task_tab=TaskTab::None;
        self.replace_document(doc);
        self.remember_pristine_blank();
        self.welcome_open=false;
        self.notify("已新建空白工程",false);
    }
}

pub(super) fn blank_document()->ProjectDocument{
    let project_id=Uuid::new_v4().to_string();
    let mut costing_config=eng_costing::CostingConfig::default();
    costing_config.follow_schedule=true;
    // New projects start without active illustrative fees or assumed taxes.
    for fee in &mut costing_config.fee_items{fee.enabled=false;}
    ProjectDocument{
        project_code:format!("ENG-{}",&project_id[..8]),
        project_id,
        project_name:"新建工程".into(),
        revision:1,
        updated_at:Utc::now(),
        world_origin:Default::default(),
        params:Default::default(),
        sketches:Vec::new(),
        cad_sketch:Default::default(),
        cad_sketch_archive:Vec::new(),
        recovery_cad_draft:Default::default(),
        model_features:Vec::new(),
        drawing:Default::default(),
        workflow:eng_bundle::Workflow{current:1,..Default::default()},
        mates:Vec::new(),
        assembly_instances:Default::default(),
        activity_schedule:Default::default(),
        imported_motion:Default::default(),
        simulation_cases:Vec::new(),
        simulation_casebook:serde_json::Value::Null,fem_records:vec![],
        vo_baseline:None,vo_baseline_history:vec![],vo_records:vec![],ve_records:vec![],
        entities:Vec::new(),
        earthworks:eng_bim::SiteEarthworksGrid{
            name:String::new(),
            rows:0,cols:0,
            cell_size:FixedLength::from_m(1),
            existing_elevations:Vec::new(),
            target_formation_elevation:FixedLength::ZERO,
        },
        property_library:Default::default(),
        material_audit:vec![],
        qto_audit:vec![],
        cost_audit:vec![],audit_rules:vec![],audit_rule_events:vec![],audit_snapshots:vec![],audit_issue_events:vec![],
        costing_config,
    }
}

#[cfg(test)]
fn populate_cabin(doc: &mut ProjectDocument) {
    use EntityCategory::*;
    let mut add = |name: &str,
                   cat: EntityCategory,
                   [x, y, z]: [i128; 3],
                   [l, w, h]: [i128; 3],
                   color: &str| {
        let (group, prop, code, section) = match cat {
            BimColumn | BimBeam => ("钢框架", Some("mat-steel-s355"), "Ss_20_10_75_85", "02"),
            BimSlab => ("基础", Some("mat-concrete-c35"), "Ss_30_10_30_25", "01"),
            BimWall => ("木围护", None, "Ss_25_10_30", "03"),
            _ => ("室内陈设", None, "Pr_40_50_00", "04"),
        };
        let classification = if prop.is_some() {
            TagClassification::Classified {
                pbs: PbsTag::new(
                    &doc.project_code,
                    RibaStage::S4TechnicalDesign,
                    "L01",
                    code,
                    "STR",
                    doc.entities.len() as u32 + 1,
                    name,
                )
                .unwrap(),
                cbs: CbsTag::new(
                    "rics-nrm-intl",
                    &format!("CBS-{section}"),
                    &format!("NRM2-{section}"),
                    name,
                    "m3",
                    None,
                )
                .unwrap(),
            }
        } else {
            TagClassification::Draft
        };
        doc.entities.push(EngineeringEntity {
            id: Uuid::new_v4(),
            name: name.into(),
            assembly_group: group.into(),
            storey: "L01".into(),
            category: cat,
            origin: FixedPoint3D::from_mm(x, y, z),
            dims: ExactDimension3D::from_mm(l, w, h),
            cylinder: None,
            openings: vec![],
            param_bindings: Default::default(),
            classification,
            property_id: prop.map(str::to_owned),
            property_overrides: Default::default(),
            time: Default::default(),
            locked_by: None,
            color_hex: color.into(),
        });
    };
    add("地坪", BimSlab, [0, 0, -200], [8000, 6000, 200], "#b8b2a5");
    for x in [0, 3940, 7880] {
        for y in [0, 5880] {
            add(
                &format!("钢柱 {x}/{y}"),
                BimColumn,
                [x, y, 0],
                [120, 120, 2800],
                "#42546a",
            );
        }
        add(
            "屋架横梁",
            BimBeam,
            [x, 0, 2800],
            [120, 6000, 180],
            "#42546a",
        );
    }
    for y in [0, 5880] {
        for x in [120, 4060] {
            add("边梁", BimBeam, [x, y, 2800], [3820, 120, 180], "#42546a");
        }
    }
    for x in [0, 7880] {
        add("木侧墙", BimWall, [x, 120, 0], [120, 5760, 2800], "#b07b50");
    }
    for x in [120, 4060] {
        add(
            "木后墙",
            BimWall,
            [x, 5880, 0],
            [3820, 120, 2800],
            "#c39162",
        );
    }
    for (x, z, l, h) in [
        (120, 0, 1300, 2800),
        (1420, 2100, 1000, 700),
        (2420, 0, 1520, 2800),
        (4060, 0, 3820, 900),
        (4060, 2200, 3820, 600),
        (4060, 900, 700, 1300),
        (7180, 900, 700, 1300),
    ] {
        add("前立面木墙板", BimWall, [x, 0, z], [l, 120, h], "#d2a274");
    }
    add(
        "可隐藏屋面",
        BimWall,
        [-150, -150, 2980],
        [8300, 6300, 120],
        "#916543",
    );
    for (name, pos, size, color) in [
        ("沙发座", [500, 3100, 0], [2000, 850, 420], "#54837f"),
        ("沙发靠背", [500, 3800, 420], [2000, 150, 500], "#40665f"),
        ("茶几", [950, 2000, 0], [1100, 550, 360], "#ae8250"),
        ("电视柜", [700, 250, 0], [1600, 370, 480], "#846042"),
        ("电视", [780, 350, 480], [1400, 70, 790], "#1b2731"),
        ("双人床", [5400, 3100, 0], [1800, 2100, 370], "#957053"),
        ("床垫", [5400, 3100, 370], [1800, 2100, 210], "#e4ded5"),
        ("冰箱", [300, 5100, 0], [720, 700, 1850], "#bbc7ce"),
        ("厨房台面", [1020, 5200, 0], [2900, 600, 860], "#ded5c5"),
        ("电磁炉", [1280, 5250, 860], [700, 500, 40], "#273239"),
        ("洗衣机", [3970, 5200, 0], [600, 600, 850], "#bccbd8"),
        ("餐桌", [4200, 1400, 0], [1300, 800, 760], "#b28e59"),
        ("餐椅", [4450, 880, 0], [450, 450, 460], "#537e80"),
    ] {
        add(name, MepEquipment, pos, size, color);
    }
}

#[test]
fn cabin_round_trip_and_cost_notes() {
    let mut app = EngCraftDesktopApp::initial();
    let mut cabin=blank_document();
    populate_cabin(&mut cabin);
    app.replace_document(cabin);
    assert!(app.doc.entities.len() > 30);
    assert!(!app.cost.boq_lines.is_empty());
    let id = app.cost.boq_lines[0].entity_id;
    app.doc
        .entities
        .iter_mut()
        .find(|e| e.id == id)
        .unwrap()
        .property_overrides
        .insert(NOTES[0].into(), "A,\"B\"".into());
    let bytes = pack_ecp_bundle(&app.export_snapshot()).unwrap();
    app.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);
    assert!(app.project_csv().contains("\"A,\"\"B\"\"\""));
    app.start_project();
    assert!(app.cost.boq_lines.is_empty());
}

const BRANCHES: [&str; 6] = ["几何", "物理", "材料", "时间", "价格", "自定义"];

impl EngCraftDesktopApp {
    fn set_component_field(
        &mut self,
        id: Uuid,
        key: &str,
        value: Option<&str>,
    ) -> Result<(), &'static str> {
        let key = key.trim();
        if key.is_empty() || key.chars().count() > 48 {
            return Err("属性名称应为 1 至 48 个字符");
        }
        let e = self
            .doc
            .entities
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or("构件已删除")?;
        if e.locked_by.is_some() {
            return Err("构件已锁定");
        }
        let field = format!("custom.{key}");
        if let Some(value) = value {
            let value = value.trim();
            if value.is_empty() {
                return Err("请填写属性值");
            }
            e.property_overrides.insert(field, value.to_owned());
        } else {
            e.property_overrides.remove(&field);
        }
        self.selected_id = Some(id);
        self.doc.updated_at = Utc::now();
        Ok(())
    }

    pub(super) fn component_properties(&mut self, ui: &mut Ui, e: &EngineeringEntity) {
        ui.push_id(e.id, |ui| {
            ui.spacing_mut().indent = 13.;
            for title in BRANCHES {
                let response =
                    egui::CollapsingHeader::new(RichText::new(crate::localize::tr(ui.ctx(),title)).size(12.).color(SW_TEXT))
                        .id_salt((e.id, title))
                        .show(ui, |ui| {
                            let profile = e
                                .property_id
                                .as_ref()
                                .and_then(|pid| self.doc.property_library.get(pid));
                            match title {
                                "几何" => {
                                    if e.is_reference_geometry(){ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"参照外包（非实体）"));}else{ui.label(crate::localize::category_label(e.category,self.ui_lang));}
                                    ui.label(format!("{} · {}", e.assembly_group, e.storey));
                                    ui.label(crate::localize::tr_message(ui.ctx(),format!(
                                        "长 × 宽 × 高 (mm)\n{} × {} × {}",
                                        e.dims.length.to_decimal_mm(),
                                        e.dims.width.to_decimal_mm(),
                                        e.dims.height.to_decimal_mm()
                                    )));
                                    ui.label(crate::localize::tr_message(ui.ctx(),format!(
                                        "原点 (mm)\n{}, {}, {}",
                                        e.origin.x.to_decimal_mm(),
                                        e.origin.y.to_decimal_mm(),
                                        e.origin.z.to_decimal_mm()
                                    )));
                                    if let Some(v) = e.property_overrides.get("cad.volume_m3").filter(|_|!e.is_reference_geometry()) {
                                        ui.label(crate::localize::tr_message(ui.ctx(),format!("体积 {v} m³")));
                                    }
                                }
                                "时间" => {
                                    ui.label(&e.time.phase_label);
                                    ui.label(crate::localize::tr_message(ui.ctx(),format!(
                                        "第 {} 至 {} 天",
                                        e.time.start_day, e.time.end_day
                                    )));
                                    ui.label(crate::localize::tr(ui.ctx(),if e.time.is_temporary {
                                        "临时构件"
                                    } else {
                                        "永久构件"
                                    }));
                                }
                                "自定义" => {
                                    let id = ui.make_persistent_id("custom-draft");
                                    let (mut key, mut val) = ui
                                        .data_mut(|d| d.get_temp::<(String, String)>(id))
                                        .unwrap_or_default();
                                    let mut action = None;
                                    for (name, value) in &e.property_overrides {
                                        if let Some(k) = name.strip_prefix("custom.") {
                                            ui.horizontal_wrapped(|ui| {
                                                if ui
                                                    .link(format!("{k} · {value}"))
                                                    .on_hover_text(crate::localize::tr(ui.ctx(),"载入编辑"))
                                                    .clicked()
                                                {
                                                    key = k.into();
                                                    val = value.clone();
                                                }
                                                if crate::icons::action_button_target(ui,SwIcon::Trash,"删除构件自定义字段",k,crate::localize::tr(ui.ctx(),"删除"),true,false).clicked() {
                                                    action = Some((k.to_owned(), None));
                                                }
                                            });
                                        }
                                    }
                                    ui.add(
                                        egui::TextEdit::singleline(&mut key)
                                            .hint_text(crate::localize::tr(ui.ctx(),"属性名称"))
                                            .desired_width(f32::INFINITY),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut val)
                                            .hint_text(crate::localize::tr(ui.ctx(),"属性值"))
                                            .desired_width(f32::INFINITY),
                                    );
                                    if crate::icons::action_button_target(ui,SwIcon::CheckOk,"添加 / 更新同名属性",&key,crate::localize::tr(ui.ctx(),"添加 / 更新同名属性"),true,false).clicked() {
                                        action = Some((key.clone(), Some(val.clone())));
                                    }
                                    if let Some((name, value)) = action {
                                        match self.set_component_field(
                                            e.id,
                                            &name,
                                            value.as_deref(),
                                        ) {
                                            Ok(()) => {
                                                key.clear();
                                                val.clear();
                                                self.notify(
                                                    "构件属性已更新，Ctrl+S 保存工程",
                                                    false,
                                                );
                                            }
                                            Err(err) => self.notify(err, true),
                                        }
                                    }
                                    ui.data_mut(|d| d.insert_temp(id, (key, val)));
                                }
                                _ => {
                                    if let Some(mat) = profile {
                                        match title {
                                            "物理" => {
                                                ui.label(crate::localize::tr_message(ui.ctx(),format!(
                                                    "密度 {} kg/m³",
                                                    mat.physical.density_kg_m3
                                                )));
                                                ui.label(crate::localize::tr_message(ui.ctx(),format!(
                                                    "弹性模量 {} MPa",
                                                    mat.physical.youngs_modulus_mpa
                                                )));
                                            }
                                            "材料" => {
                                                ui.label(&mat.name);
                                                ui.label(&mat.category);
                                                ui.small(&mat.id);
                                            }
                                            _ => {
                                                let c = &mat.cost;
                                                ui.label(crate::localize::tr_message(ui.ctx(),format!(
                                                    "综合单价 {} {:?}/{}",
                                                    c.composite_unit_rate(),
                                                    c.currency,
                                                    c.unit
                                                )));
                                                ui.label(crate::localize::tr_message(ui.ctx(),format!(
                                                    "材料 {} · 人工 {}",
                                                    c.material_rate, c.labor_rate
                                                )));
                                                ui.label(crate::localize::tr_message(ui.ctx(),format!(
                                                    "机械 {} · 分包 {}",
                                                    c.plant_rate, c.subcontract_rate
                                                )));
                                            }
                                        }
                                    } else {
                                        ui.weak("尚未绑定材料");
                                    }
                                }
                            }
                        });
                if response.header_response.clicked() {
                    self.selected_id = Some(e.id);
                }
            }
        });
    }
}

#[test]
fn component_custom_data_survives_ecp_without_overwriting_geometry() {
    let mut a = EngCraftDesktopApp::initial();
    let id = a.doc.entities[0].id;
    assert!(a.set_component_field(id, " ", Some("a")).is_err());
    a.set_component_field(id, "编号", Some("A-1")).unwrap();
    a.set_component_field(id, "编号", Some("A-2")).unwrap();
    let bytes = eng_bundle::pack_ecp_bundle(&a.export_snapshot()).unwrap();
    let (_, doc) = eng_bundle::unpack_ecp_bundle(&bytes).unwrap();
    assert_eq!(doc.entities[0].property_overrides["custom.编号"], "A-2");
    assert!(!doc.entities[1]
        .property_overrides
        .contains_key("custom.编号"));
    a.set_component_field(id, "编号", None).unwrap();
    assert!(!a.doc.entities[0]
        .property_overrides
        .contains_key("custom.编号"));
}

#[test]
fn tree_branches_expand_for_each_component() {
    let mut a = EngCraftDesktopApp::initial();
    let ctx = egui::Context::default();
    let e = a.doc.entities[0].clone();
    let mut frame = |events| {
        ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(276., 1200.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| a.component_properties(ui, &e));
            },
        )
    };
    for label in BRANCHES {
        for _ in 0..15 {
            frame(vec![]);
        }
        let pos = frame(vec![])
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap();
        frame(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(vec![egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            }]);
        }
    }
    for _ in 0..15 {
        frame(vec![]);
    }
    let out = frame(vec![]);
    assert!(crate::action_help::test_position(&ctx,"添加 / 更新同名属性").is_some());
    assert!(!out.shapes.iter().any(
        |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("更新同名属性"))
    ));
    assert_eq!(a.selected_id, Some(e.id));
}

#[test]
fn startup_and_new_project_are_empty_and_independent(){
    let mut a=EngCraftDesktopApp::blank();
    let check=|a:&EngCraftDesktopApp|{
        assert!(a.doc.entities.is_empty() && a.doc.sketches.is_empty());
        assert!(a.doc.params.defs.is_empty() && a.doc.earthworks.existing_elevations.is_empty());
        assert!(a.doc.mates.is_empty() && a.doc.simulation_cases.is_empty());
        assert!(a.baseline.entities.is_empty() && a.selected_id.is_none());
        assert!(a.cost.boq_lines.is_empty() && a.qto.lines.is_empty());
        assert_eq!(a.doc.world_origin,eng_core::WorldOrigin::default());
        assert!(a.dxf_text.is_empty() && a.ai_prompt.is_empty());
        assert!(!a.vp.show_origin && !a.vp.show_grid && !a.vp.show_ref_planes);
        assert!(a.vp.mode==ViewportMode::Single3D && !cad::sketch_editing(a));
        assert_eq!(a.active_module,ModuleId::Features);
        assert_eq!(a.rollback_limit,0);
    };
    check(&a);
    let first=a.project_file.clone();
    let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();
    let mut b=EngCraftDesktopApp::initial();
    let model=pack_ecp_bundle(&b.export_snapshot()).unwrap();
    b.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);
    check(&b);
    a.replace_document(unpack_ecp_bundle(&model).unwrap().1);
    assert!(!a.doc.entities.is_empty());
    a.switch_module(ModuleId::Drawing2D);
    a.start_project();
    check(&a);
    assert_ne!(first,a.project_file);
}
