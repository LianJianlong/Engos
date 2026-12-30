//! OBJ exchange for coordination envelopes, in millimetres.
use super::*;
use std::fmt::Write;

fn bounds(text: &str) -> Result<Vec<([i128; 3], [i128; 3])>, String> {
    let mut groups = Vec::new();
    let mut current: Option<([i128; 3], [i128; 3])> = None;
    for line in text.lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("o") => {
                groups.extend(current.take());
            }
            Some("v") => {
                let (lo, hi) = current.get_or_insert(([i128::MAX; 3], [i128::MIN; 3]));
                for j in 0..3 {
                    let n = words
                        .next()
                        .and_then(|w| w.parse::<f64>().ok())
                        .filter(|v| v.abs() <= 1e7)
                        .ok_or("坐标无效或超出范围")?;
                    lo[j] = lo[j].min(n.floor() as i128);
                    hi[j] = hi[j].max(n.ceil() as i128);
                }
            }
            _ => {}
        }
    }
    groups.extend(current);
    if groups.is_empty() || groups.len() > 1000 {
        return Err("需要 1–1000 个含顶点的 OBJ 对象".into());
    }
    for (lo, hi) in &mut groups {
        for j in 0..3 {
            hi[j] -= lo[j];
            if hi[j] == 0 {
                return Err("检测到零厚度对象，已取消导入".into());
            }
        }
    }
    Ok(groups)
}

impl EngCraftDesktopApp {
    fn obj_text(&self) -> String {
        let mut out = String::from("# Engos coordination envelopes (mm)\n");
        for (i, e) in self.doc.entities.iter().enumerate() {
            writeln!(out, "o {}", e.id).unwrap();
            let [x, y, z, l, w, h] = [
                e.origin.x,
                e.origin.y,
                e.origin.z,
                e.dims.length,
                e.dims.width,
                e.dims.height,
            ]
            .map(FixedLength::to_decimal_mm);
            for (a, b) in [(x, y), (x + l, y), (x + l, y + w), (x, y + w)] {
                writeln!(out, "v {a} {b} {z}\nv {a} {b} {}", z + h).unwrap();
            }
            for face in [
                [1, 7, 5, 3],
                [2, 4, 6, 8],
                [1, 3, 4, 2],
                [3, 5, 6, 4],
                [5, 7, 8, 6],
                [7, 1, 2, 8],
            ] {
                let [a, b, c, d] = face.map(|v| v + 8 * i);
                writeln!(out, "f {a} {b} {c} {d}").unwrap();
            }
        }
        out
    }
    pub(super) fn obj_menu(&mut self, ui: &mut Ui) {
        ui.label(crate::localize::tr(ui.ctx(),"OBJ · 毫米 · 仅包围盒，不保留网格与材质"));
        if ui.button(crate::localize::tr(ui.ctx(),"导出 exports/model.obj")).clicked() {
            self.save_export_file("model.obj", self.obj_text().as_bytes());
            ui.close_menu();
        }
        if ui.button(crate::localize::tr(ui.ctx(),"追加 exports/import.obj 为草稿")).clicked() {
            let result = std::fs::read_to_string(self.export_dir.join("import.obj"))
                .map_err(|e| e.to_string())
                .and_then(|text| bounds(&text));
            match result {
                Err(e) => self.notify(e, true),
                Ok(groups) => {
                    let count = groups.len();
                    for ([x, y, z], [l, w, h]) in groups {
                        self.doc.entities.push(EngineeringEntity {
                            id: Uuid::new_v4(),
                            name: format!("OBJ 参照 {}", self.doc.entities.len() + 1),
                            assembly_group: "OBJ".into(),
                            storey: "L01".into(),
                            category: EntityCategory::SketchExtrusion,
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
                            color_hex: "#708aa7".into(),
                        });
                    }
                    self.recompute_all();
                    self.vp.fit_next = true;
                    self.notify(format!("已导入 {count} 个包围盒"), false);
                }
            }
            ui.close_menu();
        }
    }
}
#[test]
fn coordination_obj() {
    let app = EngCraftDesktopApp::initial();
    let boxes = bounds(&app.obj_text()).unwrap();
    assert_eq!(boxes.len(), app.doc.entities.len());
    assert_eq!(boxes[0], ([-1000, -1000, -600], [18000, 12000, 600]));
    assert!(bounds("v nan 0 0").is_err());
}
