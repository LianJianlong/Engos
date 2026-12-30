use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};
use std::thread::JoinHandle;

pub(super) const MESH: &str = "engos.reference.mesh";
const WORKER: &str = include_str!("../cad/exchange.py");
#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
struct Item {
    name: String,
    points: Vec<[f64; 3]>,
    faces: Vec<[usize; 3]>,
    ring: Vec<[f64; 2]>,
    holes: Vec<Vec<[f64; 2]>>,
    z: f64,
    volume: Option<f64>,
    pbs: String,
    cbs: String,
}
fn mm(n: FixedLength) -> f64 {
    n.as_nm() as f64 / 1e6
}
fn fixed(n: f64) -> FixedLength {
    FixedLength::from_nm((n * 1e6).round() as i128)
}

fn serialize(e: &EngineeringEntity) -> Result<Value, String> {
    let origin = [e.origin.x, e.origin.y, e.origin.z].map(mm);
    let mut mesh = None;
    if let Some(data) = e.property_overrides.get(MESH) {
        let mut item: Item = serde_json::from_str(data).map_err(|e| e.to_string())?;
        for p in &mut item.points {
            for i in 0..3 {
                p[i] += origin[i];
            }
        }
        mesh = Some(item);
    }
    let kind = match e.category {
        EntityCategory::BimWall => "IfcWall",
        EntityCategory::BimColumn => "IfcColumn",
        EntityCategory::BimBeam => "IfcBeam",
        EntityCategory::BimSlab => "IfcSlab",
        EntityCategory::MepPipe => "IfcPipeSegment",
        EntityCategory::MepDuct => "IfcDuctSegment",
        _ => "IfcBuildingElementProxy",
    };
    Ok(
        json!({"name":e.name,"kind":kind,"origin":origin,"size":([e.dims.length,e.dims.width,e.dims.height].map(mm)),
            "layers":cad::exchange_layers(e)?,"mesh":mesh,
            "pipe":e.cylinder.map(|c|[c.outer_diameter,c.wall_thickness,c.length].map(mm)),
            "openings":e.openings.iter().map(|o|[o.offset_x,o.sill_height,o.width,o.height].map(mm)).collect::<Vec<_>>(),
            "pbs":e.classification.pbs().map(|p|p.full_code()).or_else(||e.property_overrides.get("source.pbs").cloned()).unwrap_or_default(),
            "cbs":e.classification.cbs().map(|c|c.cbs_code.clone()).or_else(||e.property_overrides.get("source.cbs").cloned()).unwrap_or_default()
        }),
    )
}

impl Item {
    fn entity(mut self, height: f64) -> Result<EngineeringEntity, String> {
        let mut e = EngineeringEntity {
            id: Uuid::new_v4(),
            name: self.name.clone(),
            assembly_group: "CAD".into(),
            storey: "L01".into(),
            category: EntityCategory::SketchExtrusion,
            origin: FixedPoint3D::from_mm(0, 0, 0),
            dims: ExactDimension3D::from_mm(1, 1, 1),
            cylinder: None,
            openings: vec![],
            param_bindings: Default::default(),
            classification: TagClassification::Draft,
            property_id: None,
            property_overrides: Default::default(),
            time: Default::default(),
            locked_by: None,
            color_hex: "#6598b0".into(),
        };
        if !self.ring.is_empty() {
            e.origin.z = fixed(self.z);
            cad::load_dxf_profile(&mut e, self.ring, self.holes, height)?;
            return Ok(e);
        }
        if self.points.is_empty()
            || self.faces.is_empty()
            || self.faces.iter().flatten().any(|&i| i >= self.points.len())
        {
            return Err("无效网格".into());
        }
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for p in &self.points {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        for p in &mut self.points {
            for i in 0..3 {
                p[i] -= min[i];
            }
        }
        let [x, y, z] = min.map(fixed);
        e.origin = FixedPoint3D { x, y, z };
        let [length, width, height] = [0, 1, 2].map(|i| fixed((max[i] - min[i]).max(0.001)));
        e.dims = ExactDimension3D {
            length,
            width,
            height,
        };
        if let Some(v) = self.volume {
            e.property_overrides
                .insert("cad.volume_m3".into(), format!("{v:.12}"));
        }
        for (k, v) in [("source.pbs", &self.pbs), ("source.cbs", &self.cbs)] {
            if !v.is_empty() {
                e.property_overrides.insert(k.into(), v.clone());
            }
        }
        e.property_overrides.insert(
            MESH.into(),
            serde_json::to_string(&self).map_err(|e| e.to_string())?,
        );
        Ok(e)
    }
}

// Keep decoded geometry between frames without retaining an unlimited number of projects.
fn cached_mesh(data: &str) -> Option<std::rc::Rc<Item>> {
    use std::{cell::RefCell, collections::VecDeque, rc::Rc};
    thread_local! {static CACHE:RefCell<VecDeque<(String,Rc<Item>)>>=RefCell::new(VecDeque::new());}
    CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some((_, mesh)) = cache.iter().find(|(key, _)| key == data) {
            return Some(mesh.clone());
        }
        let mesh = Rc::new(serde_json::from_str::<Item>(data).ok()?);
        cache.push_back((data.to_owned(), mesh.clone()));
        while cache.len() > 1
            && cache.iter().map(|(key, _)| key.len()).sum::<usize>() > 24 * 1024 * 1024
        {
            cache.pop_front();
        }
        Some(mesh)
    })
}

pub(super) fn paint(
    data: &str,
    painter: &egui::Painter,
    project: impl Fn(f32, f32, f32) -> (egui::Pos2, f32),
    base: [f32; 3],
    limit: f32,
    color: Color32,
    wire: bool,
) -> bool {
    let Some(item) = cached_mesh(data) else {
        return false;
    };
    let pts: Vec<_> = item
        .points
        .iter()
        .map(|p| {
            project(
                base[0] + p[0] as f32,
                base[1] + p[1] as f32,
                base[2] + p[2] as f32,
            )
        })
        .collect();
    let mut triangles = Vec::new();
    for &f in &item.faces {
        if f.iter()
            .any(|&i| i >= pts.len() || item.points[i][2] as f32 > limit + 0.001)
        {
            continue;
        }
        let [a, b, c] = f.map(|i| pts[i]);
        let cross = (b.0 - a.0).rot90().dot(c.0 - a.0);
        let shade = if cross > 0. {
            color
        } else {
            color.gamma_multiply(0.72)
        };
        triangles.push((a.1 + b.1 + c.1, [a.0, b.0, c.0], shade));
    }
    triangles.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut mesh = egui::Mesh::default();
    for (_, tri, col) in triangles {
        if wire {
            painter.add(egui::Shape::closed_line(
                tri.to_vec(),
                Stroke::new(0.7_f32, col),
            ));
        } else {
            let i = mesh.vertices.len() as u32;
            for pt in tri {
                mesh.colored_vertex(pt, col);
            }
            mesh.add_triangle(i, i + 1, i + 2);
        }
    }
    if !mesh.vertices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
    true
}

fn python() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".engos/cad").join(if cfg!(windows) {
        "Scripts/python.exe"
    } else {
        "bin/python"
    })
}
fn execute(
    mode: &str,
    path: PathBuf,
    entities: Vec<EngineeringEntity>,
    height: f64,
) -> Result<Vec<EngineeringEntity>, String> {
    let items = entities
        .iter()
        .map(serialize)
        .collect::<Result<Vec<_>, _>>()?;
    let mut command = Command::new(python());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command
        .args(["-I", "-c", WORKER, mode])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("请按操作指南安装 CAD 扩展 · {e}"))?;
    let input = child
        .stdin
        .take()
        .unwrap()
        .write_all(json!(items).to_string().as_bytes());
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr)
            .lines()
            .last()
            .unwrap_or("CAD 进程异常")
            .to_string());
    }
    input.map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&output.stdout);
    let rows: Vec<Item> = serde_json::from_str(
        text.split_once("ENGOS_JSON=")
            .ok_or("CAD 未返回结果")?
            .1
            .trim(),
    )
    .map_err(|e| e.to_string())?;
    rows.into_iter().map(|row| row.entity(height)).collect()
}

pub(super) struct Job {
    key: (String, u32),
    path: PathBuf,
    task: JoinHandle<Result<Vec<EngineeringEntity>, String>>,
}
impl EngCraftDesktopApp {
    pub(super) fn exchange_menu(&mut self, ui: &mut Ui) {
        ui.label(self.export_dir.display().to_string());
        if !python().is_file() {
            ui.label(crate::localize::tr(ui.ctx(),"需安装 Python 3.12 和可选 CAD 扩展"));
            if ui.button(crate::localize::tr(ui.ctx(),"查看安装指南")).clicked() {
                self.guide_open = true;
                ui.close_menu();
            }
            return;
        }
        if self.cad_job.is_some() {
            ui.spinner();
            return;
        }
        ui.label(crate::localize::tr(ui.ctx(),"STEP / IFC 读入为参照网格，DXF 闭合轮廓拉伸"));
        ui.add(
            egui::DragValue::new(&mut self.dxf_height)
                .range(0.1..=100000.)
                .prefix(format!("{} ",crate::localize::tr(ui.ctx(),"DXF 高度")))
                .suffix(" mm"),
        );
        for ext in ["step", "ifc", "dxf"] {
            for read in [true, false] {
                let (action, base, verb) = if read {
                    ("预览导入", "import", "read")
                } else {
                    ("导出", "engos", "write")
                };
                let file = format!("{base}.{ext}");
                if ui.button(format!("{} {file}",crate::localize::tr(ui.ctx(),action))).clicked() {
                    let path = self.export_dir.join(file);
                    if let Err(e) = std::fs::create_dir_all(&self.export_dir) {
                        self.notify(e.to_string(), true);
                        return;
                    }
                    if read && !path.is_file() {
                        self.notify(format!("请放入 {}", path.display()), true);
                        return;
                    }
                    let mode = format!("{verb}_{ext}");
                    let entities = if read {
                        vec![]
                    } else {
                        self.doc.entities.clone()
                    };
                    let height = self.dxf_height;
                    let dest = path.clone();
                    self.cad_job = Some(Job {
                        key: (self.doc.project_id.clone(), self.doc.revision),
                        path,
                        task: std::thread::spawn(move || execute(&mode, dest, entities, height)),
                    });
                    self.notify("CAD 正在后台处理", false);
                    ui.close_menu();
                    return;
                }
            }
        }
    }
    pub(super) fn poll_exchange(&mut self, ctx: &egui::Context) {
        let Some(job) = self.cad_job.as_ref() else {
            return;
        };
        if !job.task.is_finished() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
            return;
        }
        let job = self.cad_job.take().unwrap();
        match job
            .task
            .join()
            .unwrap_or_else(|_| Err("CAD 处理失败".into()))
        {
            Err(e) => self.notify(e, true),
            Ok(rows) if rows.is_empty() => {
                self.notify(format!("已导出 {}", job.path.display()), false)
            }
            Ok(_) if job.key != (self.doc.project_id.clone(), self.doc.revision) => {
                self.notify("工程已变更，请重新导入", true)
            }
            Ok(rows) => self.stage(format!("CAD · {}", job.path.display()), rows),
        }
    }
}

#[test]
#[ignore = "requires optional CAD environment"]
fn desktop_cad_round_trip() {
    let app = EngCraftDesktopApp::initial();
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    std::fs::create_dir(&dir).unwrap();
    for ext in ["step", "ifc", "dxf"] {
        let file = dir.join(format!("engos.{ext}"));
        execute(
            &format!("write_{ext}"),
            file.clone(),
            app.doc.entities.clone(),
            3000.,
        )
        .unwrap();
        let objects = execute(&format!("read_{ext}"), file, vec![], 3000.).unwrap();
        assert_eq!(objects.len(), app.doc.entities.len());
        assert_eq!(
            objects[0].property_overrides.contains_key(MESH),
            ext != "dxf"
        );
        if ext == "dxf" {
            assert!(objects[0].property_overrides.contains_key("cad.volume_m3"));
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}
