use super::*;

#[derive(Default)]
pub(super) struct Model {
    pub axis: usize,
    pub angle: f64,
    pub copies: Vec<EngineeringEntity>,
    pub midpoint: bool,
    pub merge: bool,
    pub counterbore: bool,
    pub bore_d: f64,
    pub bore_h: f64,
    pub name: String,
    pub level: String,
    pub group: String,
    pub material: Option<String>,
    pub category: Option<EntityCategory>,
    pub context: bool,
    undo: Vec<Change>,
    redo: Vec<Change>,
}
impl Model {
    pub(super) fn new() -> Self {
        Self {
            angle: 360.,
            ..Default::default()
        }
    }
}
struct Change {
    start: usize,
    before: Vec<EngineeringEntity>,
    after: Vec<EngineeringEntity>,
    previous: Option<Uuid>,
    selected: Option<Uuid>,
}
impl Op {
    pub(super) fn copies(self) -> bool {
        matches!(self, Op::Pattern | Op::Mirror)
    }
}
impl Body {
    fn flip_z(&mut self) {
        let height = self.height();
        self.0.reverse();
        for l in &mut self.0 {
            (l.lo, l.hi) = (height - l.hi, height - l.lo);
        }
    }
    pub(super) fn directed_cut(&self, tool: &Region, depth: f64, bottom: bool) -> Res<Self> {
        if !bottom {
            return self.cut(tool, depth);
        }
        let mut b = self.clone();
        b.flip_z();
        let mut result = b.cut(tool, depth)?;
        result.flip_z();
        Ok(result)
    }
}
impl Cad {
    pub(super) fn copies(&self, source: Option<&EngineeringEntity>) -> Res<Vec<EngineeringEntity>> {
        let src = source.ok_or("请选择要复制的构件")?;
        let axis = self.model.axis;
        let mirror = self.op == Op::Mirror;
        let n = if mirror { 2 } else { self.count };
        if !(2..=64).contains(&n) || (!mirror && self.spacing < 0.01) {
            return Err("检查数量和间距");
        }
        if mirror
            && (!src.openings.is_empty() || src.property_overrides.contains_key(exchange::MESH))
        {
            return Err("带原生洞口或参照网格的构件暂不支持镜像");
        }
        let size = [src.dims.length, src.dims.width, src.dims.height][axis];
        let mut result = Vec::new();
        for i in 1..n {
            let mut item = src.clone();
            item.id = Uuid::new_v4();
            item.locked_by = None;
            item.name = format!("{} · {} {}", src.name, self.op.title(), i + 1);
            let coord = match axis {
                0 => &mut item.origin.x,
                1 => &mut item.origin.y,
                _ => &mut item.origin.z,
            };
            let offset = if mirror {
                2. * self.elevation - 2. * mm(*coord) - mm(size)
            } else {
                self.spacing * i as f64 * if self.reverse { -1. } else { 1. }
            };
            if !offset.is_finite() || offset.abs() > 1e10 {
                return Err("偏移量超出支持范围");
            }
            *coord = FixedLength::from_nm(coord.as_nm() + (offset * 1e6).round() as i128);
            if mirror && item.property_overrides.contains_key(KEY) {
                let mut body = Body::load(&item)?;
                if axis == 2 {
                    body.flip_z();
                } else {
                    for layer in &mut body.0 {
                        layer.area = layer.area.map_coords(|q| {
                            if axis == 0 {
                                p(mm(size) - q.x, q.y)
                            } else {
                                p(q.x, mm(size) - q.y)
                            }
                        });
                    }
                }
                body.store(&mut item)?;
            }
            result.push(item);
        }
        Ok(result)
    }
    pub(super) fn copy_controls(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(if self.op == Op::Pattern {
                "方向"
            } else {
                "法向"
            });
            for (i, key) in ["X", "Y", "Z"].iter().enumerate() {
                ui.selectable_value(&mut self.model.axis, i, *key);
            }
        });
        if self.op == Op::Pattern {
            number(ui, "中心间距 mm", &mut self.spacing, 0.01);
            ui.add(egui::Slider::new(&mut self.count, 2..=64).text("总数（含原件）"));
            ui.checkbox(&mut self.reverse, "反向");
        } else {
            number(ui, "镜像平面坐标 mm", &mut self.elevation, -1e7);
        }
        ui.small("保留材料、分类、工期和自定义属性。确认后生成独立构件。");
    }
}
impl EngCraftDesktopApp {
    pub(super) fn bim_controls(&mut self, ui: &mut Ui) {
        let m = &mut self.cad.model;
        ui.collapsing("BIM · 名称、楼层、分组、材料", |ui| {
            for (label, v) in [
                ("名称", &mut m.name),
                ("楼层", &mut m.level),
                ("分组", &mut m.group),
            ] {
                ui.horizontal(|ui| {
                    ui.label(label);
                    ui.add(egui::TextEdit::singleline(v).desired_width(145.));
                });
            }
            let kinds = [
                (EntityCategory::SketchExtrusion, "常规模型"),
                (EntityCategory::BimWall, "墙"),
                (EntityCategory::BimSlab, "板"),
                (EntityCategory::BimBeam, "梁"),
                (EntityCategory::BimColumn, "柱"),
                (EntityCategory::BimCurtainWall, "幕墙"),
                (EntityCategory::MepEquipment, "设备"),
                (EntityCategory::MepDuct, "风管"),
                (EntityCategory::MepPipe, "管道"),
            ];
            egui::ComboBox::from_id_salt("bim-kind")
                .selected_text(
                    kinds
                        .iter()
                        .find(|k| Some(k.0) == m.category)
                        .map_or("常规模型", |k| k.1),
                )
                .show_ui(ui, |ui| {
                    for (kind, label) in kinds {
                        ui.selectable_value(&mut m.category, Some(kind), label);
                    }
                });
            let lib = &self.doc.property_library;
            egui::ComboBox::from_id_salt("bim-material")
                .selected_text(
                    m.material
                        .as_ref()
                        .and_then(|id| lib.get(id))
                        .map_or("未绑定材料", |p| p.name.as_str()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut m.material, None, "未绑定材料");
                    for (id, mat) in &lib.profiles {
                        ui.selectable_value(&mut m.material, Some(id.clone()), &mat.name);
                    }
                });
            ui.small("构件保留草稿状态，在属性模块完成 PBS / CBS 赋码后计价。");
        });
    }
    pub(crate) fn model_scene(&self) -> Option<Vec<EngineeringEntity>> {
        let e = self.cad_preview()?;
        let mut items = if self.cad.model.context {
            self.doc
                .entities
                .iter()
                .filter(|v| v.id != e.id && !self.hidden_ids.contains(&v.id))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        if self.cad.op.copies() && !self.cad.model.context {
            if let Some(src) = self
                .doc
                .entities
                .iter()
                .find(|x| Some(x.id) == self.selected_id)
            {
                items.push(src.clone());
            }
        }
        items.push(e.clone());
        items.extend(self.cad.model.copies.iter().cloned());
        Some(items)
    }
    pub(super) fn remember_model(
        &mut self,
        start: usize,
        before: Vec<EngineeringEntity>,
        previous: Option<Uuid>,
    ) {
        let end = if before.is_empty() {
            self.doc.entities.len()
        } else {
            start + before.len()
        };
        if end <= start {
            return;
        }
        let m = &mut self.cad.model;
        m.undo.push(Change {
            start,
            before,
            after: self.doc.entities[start..end].to_vec(),
            previous,
            selected: self.selected_id,
        });
        if m.undo.len() > 20 {
            m.undo.remove(0);
        }
        m.redo.clear();
        self.invalidate_model_reports();
    }
    pub(crate) fn pick_model_target(&mut self, id: Uuid) {
        if self.cad.adds_body() {
            return;
        }
        if let Some(e) = self.doc.entities.iter().find(|e| e.id == id) {
            self.selected_id = Some(id);
            self.cad.hole = p(mm(e.dims.length) / 2., mm(e.dims.width) / 2.);
            self.cad.preview_key = None;
            self.left_tab = LeftTab::PropertyMgr;
            self.left_pane_visible = true;
        }
    }
    fn invalidate_model_reports(&mut self) {
        self.sim_result = None;
        self.pareto_report = None;
        self.vo_report = None;
        self.cancel_preview();
    }
    pub(super) fn model_history(&mut self, redo: bool) {
        if !self.can_leave_cad() { return; }
        let m = &mut self.cad.model;
        let (from, to) = if redo {
            (&mut m.redo, &mut m.undo)
        } else {
            (&mut m.undo, &mut m.redo)
        };
        let Some(change) = from.last() else {
            self.notify("没有可用的特征记录", true);
            return;
        };
        let (expected, replace, sel) = if redo {
            (&change.before, &change.after, change.selected)
        } else {
            (&change.after, &change.before, change.previous)
        };
        let range = change.start..change.start + expected.len();
        if self.doc.entities.get(range.clone()) != Some(expected.as_slice())
            || (expected.is_empty()
                && (change.start != self.doc.entities.len()
                    || replace
                        .iter()
                        .any(|e| self.doc.entities.iter().any(|v| v.id == e.id))))
        {
            self.notify("构件已经变更，无法覆盖后续修改", true);
            return;
        }
        self.doc.entities.splice(range, replace.iter().cloned());
        self.selected_id = sel.filter(|id| self.doc.entities.iter().any(|e| e.id == *id));
        to.push(from.pop().unwrap());
        self.cad_leave();
        self.invalidate_model_reports();
        self.recompute_all();
        self.vp.fit_next = true;
        self.left_tab = LeftTab::FeaturePbs;
    }
}

impl Cad {
    pub(super) fn adds_body(&self) -> bool {
        self.op.new_body() && !(self.op == Op::Boss && self.model.merge)
    }
}
impl Body {
    // Split at both sets of Z boundaries. Shared caps join only with nonzero contact area.
    pub(super) fn fuse(&self, add: &Region, base: f64, depth: f64) -> Res<Self> {
        let end = base + depth;
        let mut cuts = vec![base, end];
        for l in &self.0 {
            cuts.extend([l.lo, l.hi]);
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-8);
        for poly in &add.0 {
            if !self.0.iter().any(|l| {
                l.lo <= end + 1e-8
                    && l.hi >= base - 1e-8
                    && l.area
                        .intersection(&MultiPolygon(vec![poly.clone()]))
                        .unsigned_area()
                        > 1e-6
            }) {
                return Err("各区域须与目标实体相交或贴合端面，可取消合并以新建实体");
            }
        }
        let offset = base.min(0.);
        let mut layers = Vec::new();
        for pair in cuts.windows(2) {
            let z = (pair[0] + pair[1]) * 0.5;
            let old = self.0.iter().find(|l| z >= l.lo && z < l.hi);
            let area = match (old, z >= base && z < end) {
                (Some(l), true) => l.area.union(add),
                (Some(l), false) => l.area.clone(),
                (None, true) => add.clone(),
                (None, false) => continue,
            };
            layers.push(Layer {
                lo: pair[0] - offset,
                hi: pair[1] - offset,
                area,
            });
        }
        let body = Self(layers);
        if body.volume() <= self.volume() + 1e-5 {
            return Err("拉伸完全位于原实体内，没有新增体积");
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn base() -> Cad {
        let mut c = Cad::default();
        c.op = Op::Boss;
        c.depth = 100.;
        c.elevation = 0.;
        c.drawing.curves = vec![Curve::new(Rect, vec![p(0., 0.), p(200., 100.)])];
        c
    }
    #[test]
    fn sector_revolve_and_outward_draft() {
        let mut c = base();
        c.op = Op::Revolve;
        c.size = 0.;
        let full = Body::load(&c.operation(None).unwrap()).unwrap().volume();
        c.model.angle = 90.;
        for reverse in [true, false] {
            c.reverse = reverse;
            let quarter = Body::load(&c.operation(None).unwrap()).unwrap().volume();
            assert!((quarter * 4. - full).abs() < 0.01);
        }
        let e = base().operation(None).unwrap();
        c.op = Op::Draft;
        c.reverse = true;
        c.size = 3.;
        assert!(
            Body::load(&c.operation(Some(&e)).unwrap())
                .unwrap()
                .volume()
                > 2e6
        );
    }
    #[test]
    fn merge_midplane_reverse_hole_mirror_and_roundtrip() {
        let mut c = base();
        let mut e = c.operation(None).unwrap();
        e.property_overrides
            .insert("custom.code".into(), "B-01".into());
        c.drawing.curves = vec![Curve::new(Rect, vec![p(0., 0.), p(100., 50.)])];
        c.model.merge = true;
        c.model.midpoint = true;
        c.elevation = 100.;
        let fused = c.operation(Some(&e)).unwrap();
        assert_eq!(fused.id, e.id);
        assert_eq!(Body::load(&fused).unwrap().volume(), 2250000.);
        c.elevation = 300.;
        assert!(c.operation(Some(&e)).is_err());
        c.elevation = 0.;
        let down = c.operation(Some(&e)).unwrap();
        assert_eq!(mm(down.origin.z), -50.);
        c.op = Op::Hole;
        c.hole = p(40., 40.);
        c.size = 10.;
        c.reverse = true;
        c.through = false;
        c.depth = 30.;
        c.model.counterbore = true;
        c.model.bore_h = 5.;
        c.model.bore_d = 20.;
        let drilled = c.operation(Some(&e)).unwrap();
        let body = Body::load(&drilled).unwrap();
        assert_eq!(body.0.len(), 3);
        assert!((body.volume() - (2000000. - PI * (5. * 100. + 25. * 25.))).abs() < 4.);
        assert_eq!(body.0[0].hi, 5.);
        c.model.bore_d = 100.;
        assert!(c.operation(Some(&e)).is_err());
        c.op = Op::Mirror;
        c.elevation = 0.;
        for axis in 0..3 {
            c.model.axis = axis;
            let copy = c.copies(Some(&drilled)).unwrap().remove(0);
            assert_ne!(copy.id, e.id);
            assert_eq!(copy.property_overrides["custom.code"], "B-01");
            let reflected = Body::load(&copy).unwrap();
            assert!((reflected.volume() - body.volume()).abs() < 1e-4);
            if axis == 2 {
                assert_eq!(reflected.0.last().unwrap().lo, 95.);
            }
        }
    }
    #[test]
    fn confirm_pattern_history_and_bim_bundle() {
        let mut a = EngCraftDesktopApp::initial();
        a.switch_module(ModuleId::Features);
        a.cad = base();
        a.cad_feature(Op::Boss);
        let ctx = egui::Context::default();
        let frame = |a: &mut EngCraftDesktopApp, key: Option<egui::Key>| {
            let mut input = egui::RawInput::default();
            if let Some(key) = key {
                for pressed in [true, false] {
                    input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Default::default(),
                    });
                }
            }
            let _ = ctx.run(input, |ctx| {
                egui::SidePanel::left("model").show(ctx, |ui| a.cad_panel(ui));
            });
        };
        let n = a.doc.entities.len();
        a.cad.model.name = "B1".into();
        a.cad.model.level = "L02".into();
        a.cad.model.material = Some("mat-ss316l".into());
        a.cad.model.category = Some(EntityCategory::BimBeam);
        frame(&mut a, Some(egui::Key::Enter));
        assert_eq!(a.doc.entities.len(), n + 1);
        a.cad_feature(Op::Pattern);
        a.cad.model.axis = 2;
        a.cad.spacing = 250.;
        a.cad.count = 4;
        frame(&mut a, None);
        assert_eq!(a.model_scene().unwrap().len(), 4);
        assert_eq!(a.doc.entities.len(), n + 1);
        frame(&mut a, Some(egui::Key::Enter));
        assert_eq!(a.doc.entities.len(), n + 4);
        let last = a.doc.entities.last().unwrap().clone();
        assert_eq!(mm(last.origin.z) - mm(a.doc.entities[n].origin.z), 750.);
        assert_eq!(last.storey, "L02");
        assert_eq!(last.category, EntityCategory::BimBeam);
        assert_eq!(last.property_id.as_deref(), Some("mat-ss316l"));
        for redo in [false, false, true, true] {
            a.model_history(redo);
        }
        assert_eq!(a.doc.entities.last().unwrap(), &last);
        let bytes = pack_ecp_bundle(&a.export_snapshot()).unwrap();
        let (_, doc) = eng_bundle::unpack_ecp_bundle(&bytes).unwrap();
        assert_eq!(doc.entities.last().unwrap(), &last);
        a.cad_feature(Op::Mirror);
        frame(&mut a, Some(egui::Key::Escape));
        assert_eq!(a.doc.entities.len(), n + 4);
        a.doc.entities.last_mut().unwrap().name = "edited".into();
        a.model_history(false);
        assert_eq!(a.doc.entities.len(), n + 4);
    }
    #[test]
    fn click_21_feature_entries_and_flyouts() {
        let mut a = EngCraftDesktopApp::initial();
        a.switch_module(ModuleId::Features);
        let dir = std::env::temp_dir().join(format!("engos-feature-{}", Uuid::new_v4()));
        a.export_dir = dir.clone();
        let ctx = egui::Context::default();
        install_solidworks_theme(&ctx);
        let run = |app: &mut EngCraftDesktopApp, events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(2350., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.top_bar(ctx),
            )
        };
        let click = |app: &mut EngCraftDesktopApp, t: &str| {
            run(app, vec![]);
            let out = run(app, vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(txt)
                        if txt.galley.text() == t && shape.clip_rect.contains(txt.pos) =>
                    {
                        Some(txt.pos + txt.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {t}"));
            run(app, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                run(
                    app,
                    vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    }],
                );
            }
        };

        for op in [
            Op::Boss,
            Op::Cut,
            Op::Hole,
            Op::Fillet,
            Op::Chamfer,
            Op::Shell,
            Op::Draft,
            Op::Revolve,
            Op::Sweep,
            Op::Loft,
            Op::Rib,
            Op::Pattern,
            Op::Mirror,
        ] {
            click(&mut a, op.title());
            assert!(a.cad.op == op, "{}", op.title());
            // Explicitly cancel each preview before opening the next feature.
            a.discard_feature();
        }
        click(&mut a, "方程式");
        assert!(a.left_tab == LeftTab::PropertyMgr && !a.cad_active());
        let n = a.doc.entities.len();
        for label in [
            "旋转 · 压力容器",
            "扫描 · DN200 管道",
            "放样 · 风管",
            "筋 · 斜撑",
        ] {
            click(&mut a, "预设特征");
            click(&mut a, label);
        }
        assert_eq!(a.doc.entities.len(), n + 4);
        click(&mut a, "撤销特征");
        assert_eq!(a.doc.entities.len(), n + 3);
        click(&mut a, "重做特征");
        assert_eq!(a.doc.entities.len(), n + 4);
        let prev = (a.vp.show_ref_planes, a.vp.show_grid, a.vp.show_origin);
        for label in ["基准面", "轴网", "原点"] {
            click(&mut a, "参考几何");
            click(&mut a, label);
        }
        assert_eq!(
            (a.vp.show_ref_planes, a.vp.show_grid, a.vp.show_origin),
            (!prev.0, !prev.1, !prev.2)
        );
        for (label, file) in [
            ("保存 .ecp", "project_epc01.ecp"),
            ("IFC 4.3", "model_ifc43.ifc"),
            ("STEP AP242", "assembly_ap242.step"),
            ("SolidCraft 脚本", "solidcraft.sc.json"),
        ] {
            click(&mut a, "导出模型");
            click(&mut a, label);
            let path = dir.join(file);
            assert!(path.metadata().unwrap().len() > 10);
            std::fs::remove_file(path).unwrap();
        }
        click(&mut a, "草图曲线");
        assert!(a.cad.tool == Spline);
        a.switch_module(ModuleId::Features);
        click(&mut a, "编辑草图");
        assert!(a.active_module == ModuleId::Sketch && a.cad.editing);
    }
}
