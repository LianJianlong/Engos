use super::*;
const CATALOG: [(&str, &str, [i128; 3]); 16] = [
    ("家具", "单人床", [2100, 1000, 550]),
    ("家具", "双人床", [2100, 1800, 550]),
    ("家具", "三人沙发", [2200, 880, 820]),
    ("家具", "餐椅", [460, 480, 880]),
    ("家具", "六人餐桌", [1800, 900, 760]),
    ("家具", "书桌", [1400, 700, 750]),
    ("家具", "衣柜", [1800, 600, 2300]),
    ("家具", "床头柜", [500, 420, 480]),
    ("家电", "冰箱", [830, 710, 1850]),
    ("家电", "洗衣机", [600, 620, 850]),
    ("家电", "嵌入式烤箱", [595, 560, 595]),
    ("家电", "电视机", [1450, 80, 840]),
    ("设备", "风机盘管", [1200, 520, 250]),
    ("设备", "空调室外机", [950, 400, 850]),
    ("设备", "循环水泵", [920, 460, 600]),
    ("设备", "配电柜", [800, 600, 2000]),
];

#[derive(Default)]
pub(super) struct Catalog {
    pub query: String,
    position: [i32; 3],
}

impl EngCraftDesktopApp {
    pub(super) fn catalog_panel(&mut self, ui: &mut Ui) {
        ui.add(
            egui::TextEdit::singleline(&mut self.catalog.query)
                .hint_text(crate::localize::tr(ui.ctx(),"检索家具、家电、设备或材料")),
        );
        let q = self.catalog.query.trim().to_lowercase();
        egui::CollapsingHeader::new(crate::localize::tr(ui.ctx(),"设备与家具 · 占位模型"))
            .default_open(true)
            .show(ui, |ui| {
                ui.label(crate::localize::tr(ui.ctx(),"放置原点 mm · 预览确认后加入待赋码清单"));
                ui.horizontal_wrapped(|ui| {
                    for (i, p) in self.catalog.position.iter_mut().enumerate() {
                        ui.add(
                            egui::DragValue::new(p)
                                .speed(10.)
                                .prefix(["X ", "Y ", "Z "][i]),
                        );
                    }
                });
                for (group, name, [l, w, h]) in CATALOG {
                    if !format!("{group}{name}").contains(&q) && !format!("{} {}",crate::localize::tr(ui.ctx(),group),crate::localize::tr(ui.ctx(),name)).to_lowercase().contains(&q) {
                        continue;
                    }
                    ui.horizontal_wrapped(|ui| {
                        let target=crate::localize::tr(ui.ctx(),name).to_owned();
                        ui.label(&target);
                        if crate::icons::action_button_target(ui,SwIcon::InsertComponent,"预览设计库占位", &target,&target,true,false).clicked() {
                            let [x, y, z] = self.catalog.position.map(i128::from);
                            let e = EngineeringEntity {
                                id: Uuid::new_v4(),
                                name: name.into(),
                                assembly_group: group.into(),
                                storey: "L01".into(),
                                category: if group == "家具" {
                                    EntityCategory::SketchExtrusion
                                } else {
                                    EntityCategory::MepEquipment
                                },
                                origin: FixedPoint3D::from_mm(x, y, z),
                                dims: ExactDimension3D::from_mm(l, w, h),
                                cylinder: None,
                                openings: vec![],
                                param_bindings: Default::default(),
                                classification: TagClassification::Draft,
                                property_id: None,
                                property_overrides: Default::default(),
                                time: Default::default(),
                                locked_by: None,
                                color_hex: if group == "家具" {
                                    "#ae8458"
                                } else {
                                    "#728b9a"
                                }
                                .into(),
                            };
                            self.stage(format!("设计库 · {group} / {name}"), vec![e]);
                        }
                        ui.small(format!("{l} × {w} × {h}"));
                    });
                }
            });
        ui.separator();
        ui.strong(crate::localize::tr(ui.ctx(),"材料与费率"));
        ui.small(crate::localize::tr(ui.ctx(),"概算示例的物性、碳排与费率未经核定，请按项目实际修订。"));
        if crate::icons::action_button(ui,SwIcon::NewDoc,"补充缺失的内置材料",true,false).clicked() {
            let profiles = &mut self.doc.property_library.profiles;
            let old = profiles.len();
            for (k, v) in eng_props::PropertyLibrary::default().profiles {
                profiles.entry(k).or_insert(v);
            }
            let count = profiles.len() - old;
            if count > 0 {
                self.recompute_all();
            }
            self.notify(format!("已补充 {count} 项，保留原工程自定义值"), false);
        }
    }
}
#[test]
fn catalog_templates_are_unique() {
    let templates = default_paired_templates();
    let ids: std::collections::HashSet<_> = templates.iter().map(|t| &t.id).collect();
    assert_eq!(ids.len(), templates.len());
    assert!(templates.len() >= 23);
    assert_eq!(
        eng_props::PropertyLibrary::default().profiles["sample-timber"]
            .cost
            .unit,
        "m3"
    );
}
