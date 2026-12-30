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
    let openings=if e.openings.is_empty(){vec![]}else{
        eng_qto::opening::opening_measure(e)?.1.into_iter().map(|o|{
            let x=o.x_offset_m*Decimal::from(1000);let q=o.face_offset_m*Decimal::from(1000);let a=o.width_m*Decimal::from(1000);let b=o.face_height_or_width_m*Decimal::from(1000);let depth=o.actual_depth_m*Decimal::from(1000);
            match o.orientation{
                eng_core::OpeningOrientation::WallXzThroughY=>json!({"origin":[x,Decimal::ZERO,q],"dims":[a,depth,b],"through_axis":1}),
                eng_core::OpeningOrientation::SlabXyThroughZ=>json!({"origin":[x,q,Decimal::ZERO],"dims":[a,b,depth],"through_axis":2}),
            }
        }).collect::<Vec<_>>()
    };
    Ok(
        json!({"name":e.name,"kind":kind,"origin":origin,"size":([e.dims.length,e.dims.width,e.dims.height].map(mm)),
            "layers":cad::exchange_layers(e)?,"mesh":mesh,
            "pipe":e.cylinder.map(|c|[c.outer_diameter,c.wall_thickness,c.length].map(mm)),
            "openings":openings,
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
    execute_with_python(mode,path,entities,height,python())
}
fn execute_with_python(mode:&str,path:PathBuf,entities:Vec<EngineeringEntity>,height:f64,interpreter:PathBuf)->Result<Vec<EngineeringEntity>,String>{
    if mode=="write_ifc"{return Err("IFC 实体须通过本机验证导出入口".into());}
    let verified=if mode=="write_step"{Some(eng_interop::validate_solid_export(&entities)?)}else{None};
    if !interpreter.is_file(){return Err("STEP AP242 实体导出需要已安装并实际执行的CAD几何扩展；未生成占位文件".into());}
    if mode.starts_with("write")&&path.exists(){return Err("交换输出文件已存在；未覆盖原文件".into());}
    let mut items=entities.iter().map(serialize).collect::<Result<Vec<_>,_>>()?;
    if let Some(evidence)=verified{for (item,ev) in items.iter_mut().zip(evidence){item["expected_geometry_volume_m3"]=json!(ev.net_volume_m3);}}
    let mut command = Command::new(interpreter);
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
        text.lines().find_map(|line|line.strip_prefix("ENGOS_JSON="))
            .ok_or("CAD 未返回结果")?,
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
    fn committed_exchange_sources(&self,selected:bool)->Result<Vec<EngineeringEntity>,String>{
        if self.cad_active()||self.sketch_has_draft()||self.unconfirmed_feature(){return Err("先应用或取消CAD草稿/特征预览，再导出已提交实体".into());}
        if selected{self.doc.entities.iter().find(|e|Some(e.id)==self.selected_id).cloned().map(|e|vec![e]).ok_or("请选择要交换的构件".into())}
        else{Ok(self.doc.entities.clone())}
    }
    fn exchange_path(&self,base:&str,ext:&str)->PathBuf{
        let first=self.export_dir.join(format!("{base}.{ext}"));
        if first.exists(){self.export_dir.join(format!("{base}_R{}_{}.{}",self.doc.revision,&Uuid::new_v4().simple().to_string()[..8],ext))}else{first}
    }
    pub(super) fn native_ifc_export(&mut self,selected:bool){
        let run=(||->Result<(PathBuf,eng_interop::IfcExport),String>{
            let entities=self.committed_exchange_sources(selected)?;
            let result=eng_interop::export_ifc43(&self.doc.project_code,&entities)?;
            std::fs::create_dir_all(&self.export_dir).map_err(|e|e.to_string())?;
            let path=self.exchange_path("model_ifc43","ifc");
            recovery::write_new(&path,result.text.as_bytes()).map_err(|e|format!("交换文件写入失败；原文件未覆盖：{e}"))?;
            Ok((path,result))
        })();
        match run{
            Ok((path,result))=>{
                let openings:usize=result.evidence.iter().map(|e|e.native_openings).sum();
                let volume:Decimal=result.evidence.iter().map(|e|e.net_volume_m3).sum();
                let rows=result.evidence.iter().take(100).map(|e|format!("{} · {} m³ · {} · {}",e.name,e.net_volume_m3,e.storey,e.geometry_basis)).collect::<Vec<_>>().join("
");
                self.show_report("IFC 4.3 实体导出",format!("已创建真实IFC实体 {} 件 · 原生贯通洞口 {} 个
已知几何净体积合计 {} m³；毫米单位，源UUID及分类保留。
{}
{}
非全专业/MVD认证，未包含参数化特征历史。",result.evidence.len(),openings,volume,path.display(),rows));
                self.notify(format!("已导出 {}",path.display()),false);
            }
            Err(e)=>{
                self.show_report("IFC 4.3 导出阻断",format!("没有生成占位/部分文件，原文件保持。
{e}
混合模型可明确选择单个受支持构件导出。"));
                self.notify("IFC 实体导出未完成；请查看阻断依据",true);
            }
        }
    }
    pub(super) fn start_step_export(&mut self){
        let run=(||->Result<(),String>{
            if self.cad_job.is_some(){return Err("CAD交换后台任务运行中".into());}
            let entities=self.committed_exchange_sources(false)?;eng_interop::validate_solid_export(&entities)?;
            if !python().is_file(){return Err("STEP AP242 实体导出需要已安装并实际执行的CAD几何扩展；未生成占位文件".into());}
            std::fs::create_dir_all(&self.export_dir).map_err(|e|e.to_string())?;
            let path=self.exchange_path("assembly_ap242","step");let dest=path.clone();
            self.cad_job=Some(Job{key:(self.doc.project_id.clone(),self.doc.revision),path,task:std::thread::spawn(move||execute("write_step",dest,entities,0.))});
            self.notify("CAD 正在后台处理",false);Ok(())
        })();
        if let Err(e)=run{self.show_report("STEP AP242 导出阻断",format!("没有生成占位/部分文件，原文件保持。
{e}"));self.notify("STEP 实体导出未完成；请查看阻断依据",true);}
    }
    pub(super) fn exchange_menu(&mut self, ui: &mut Ui) {
        ui.label(self.export_dir.display().to_string());
        if ui.button(crate::localize::tr(ui.ctx(),"IFC 4.3 实体（本机）")).clicked(){self.export_format("ifc");ui.close_menu();return;}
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
                if !read&&ext=="ifc"{continue;}
                if !read&&ext=="step"{if ui.button(crate::localize::tr(ui.ctx(),"STEP AP242 实体（需CAD扩展）")).clicked(){self.export_format("step");ui.close_menu();return;}continue;}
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
            Err(e) => {
                self.show_report("CAD交换未完成",format!("没有生成占位/部分文件，原文件保持。\n{e}"));
                self.notify(e,true);
            }
            Ok(rows) if rows.is_empty() => {
                self.show_report("CAD实体交换完成",format!("实际适配器导出 {} \n源工程修订 R{}；不包含参数化特征历史。",job.path.display(),job.key.1));
                self.notify(format!("已导出 {}", job.path.display()), false);
            }
            Ok(_) if job.key != (self.doc.project_id.clone(), self.doc.revision) => {
                self.notify("工程已变更，请重新导入", true)
            }
            Ok(rows) => self.stage(format!("CAD · {}", job.path.display()), rows),
        }
    }
}

#[cfg(test)]
mod verified_exchange_tests {
    use super::*;
    fn wall() -> EngineeringEntity {
        let mut e=EngCraftDesktopApp::initial().doc.entities[0].clone();
        e.id=Uuid::from_u128(1);e.name="Wall demo".into();e.category=EntityCategory::BimWall;
        e.origin=FixedPoint3D::from_mm(1000,2000,0);e.dims=ExactDimension3D::from_mm(4000,300,3000);
        e.cylinder=None;e.property_overrides.clear();e.openings=vec![eng_core::ExactOpening{id:"Door".into(),label:"Door".into(),orientation:Some(eng_core::OpeningOrientation::WallXzThroughY),width:FixedLength::from_mm(1000),height:FixedLength::from_mm(2000),offset_x:FixedLength::from_mm(500),sill_height:FixedLength::from_mm(500)}];e
    }
    fn test_directory() -> PathBuf {let p=std::env::temp_dir().join(format!("engos-i01-{}",Uuid::new_v4()));std::fs::create_dir(&p).unwrap();p}
    #[test]
    fn i01_actual_export_menu_mixed_rejection_and_selected_geometry() {
        let mut a=EngCraftDesktopApp::blank();let e=wall();let mut unsupported=e.clone();unsupported.id=Uuid::from_u128(2);unsupported.name="Unknown equipment envelope".into();unsupported.category=EntityCategory::MepEquipment;unsupported.openings.clear();a.doc.entities=vec![e.clone(),unsupported];a.selected_id=Some(e.id);a.switch_module(ModuleId::Features);a.export_dir=test_directory();let original=a.doc.clone();
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        use crate::compact_ui_tests::{full_click,capture};
        full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"导出");full_click(&mut a,&ctx,"IFC 4.3 实体（本机）");assert_eq!(a.manager.report.as_ref().unwrap().0,"IFC 4.3 导出阻断");assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),0);capture(&mut a,"I01_mixed_blocked");
        a.manager.report=None;std::fs::write(a.export_dir.join("model_ifc43.ifc"),b"original synthetic file").unwrap();
        full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"导出");full_click(&mut a,&ctx,"IFC 4.3 · 当前构件");assert_eq!(a.manager.report.as_ref().unwrap().0,"IFC 4.3 实体导出");assert_eq!(std::fs::read(a.export_dir.join("model_ifc43.ifc")).unwrap(),b"original synthetic file");let p=std::fs::read_dir(&a.export_dir).unwrap().filter_map(Result::ok).find(|p|p.file_name().to_string_lossy().starts_with("model_ifc43_R")).unwrap().path();let data=std::fs::read_to_string(p).unwrap();assert!(data.contains("IFCEXTRUDEDAREASOLID")&&data.contains("IFCRELVOIDSELEMENT"));assert_eq!(serde_json::to_value(&a.doc).unwrap(),serde_json::to_value(&original).unwrap());capture(&mut a,"I01_selected_ifc");a.ui_lang=UiLang::EnUs;capture(&mut a,"I01_selected_ifc_en");
        let no_adapter=a.export_dir.join("no-adapter");let step=a.export_dir.join("no-fake.step");assert!(execute_with_python("write_step",step.clone(),vec![e],0.,no_adapter).is_err());assert!(!step.exists());
    }
    #[test]
    #[ignore="requires explicit real CAD adapter interpreter"]
    fn i01_real_ap242_adapter_roundtrip() {
        let python=PathBuf::from(std::env::var_os("ENGOS_TEST_CAD_PYTHON").expect("explicit CAD interpreter"));let mut slab=wall();slab.id=Uuid::from_u128(2);slab.name="Slab demo".into();slab.category=EntityCategory::BimSlab;slab.origin=FixedPoint3D::from_mm(7000,2000,4000);slab.dims=ExactDimension3D::from_mm(4000,3000,250);let op=&mut slab.openings[0];op.orientation=Some(eng_core::OpeningOrientation::SlabXyThroughZ);op.width=FixedLength::from_mm(1000);op.height=FixedLength::from_mm(500);op.offset_x=FixedLength::from_mm(1000);op.sill_height=FixedLength::from_mm(500);
        let dir=test_directory();let path=dir.join("actual.step");let es=vec![wall(),slab];execute_with_python("write_step",path.clone(),es.clone(),0.,python.clone()).unwrap();let bytes=std::fs::read(&path).unwrap();assert!(String::from_utf8_lossy(&bytes).contains("AP242"));let rows=execute_with_python("read_step",path.clone(),vec![],0.,python.clone()).unwrap();assert_eq!(rows.len(),2);let mut volumes=rows.iter().map(|e|e.property_overrides["cad.volume_m3"].parse::<f64>().unwrap()).collect::<Vec<_>>();volumes.sort_by(f64::total_cmp);assert!((volumes[0]-2.875).abs()<1e-8&&(volumes[1]-3.).abs()<1e-8);assert!(rows.iter().all(|e|e.property_overrides.contains_key(MESH)));assert!(execute_with_python("write_step",path.clone(),es,0.,python).is_err());assert_eq!(std::fs::read(&path).unwrap(),bytes);
        if let Some(output)=std::env::var_os("ENGOS_STEP_TEST_OUTPUT"){let d=PathBuf::from(output);std::fs::create_dir_all(&d).unwrap();std::fs::write(d.join("I01_actual.step"),bytes).unwrap();std::fs::write(d.join("I01_step_evidence.json"),serde_json::to_vec_pretty(&rows).unwrap()).unwrap();}
    }
}
