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

pub(super) fn serialize(e: &EngineeringEntity) -> Result<Value, String> {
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
    let kernel_brep=eng_bim::KernelBrepEvidence::from_entity(e)?;
    Ok(
        json!({"name":e.name,"kind":kind,"origin":origin,"size":([e.dims.length,e.dims.width,e.dims.height].map(mm)),
            "layers":cad::exchange_layers(e)?,"mesh":mesh,"kernel_brep":kernel_brep,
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

pub(super) fn valid_view_mesh(e:&EngineeringEntity)->bool{
    let Some(data)=e.property_overrides.get(MESH) else{return false;};
    if data.len()>24*1024*1024{return false;}
    let Some(item)=cached_mesh(data) else{return false;};
    if item.points.is_empty()||item.faces.is_empty()||item.points.len()>250_000||item.faces.len()>500_000{return false;}
    let dims=[e.dims.length,e.dims.width,e.dims.height].map(mm);
    item.points.iter().all(|p|p.iter().zip(dims).all(|(v,d)|v.is_finite()&&*v>=-0.002&&*v<=d+0.002))&&
    item.faces.iter().all(|f|f.iter().all(|i|*i<item.points.len())&&f[0]!=f[1]&&f[1]!=f[2]&&f[0]!=f[2])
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
    paint_points(&item.points,&item.faces,painter,project,base,limit,color,wire,false)
}
pub(super) fn paint_points(points:&[[f64;3]],faces:&[[usize;3]],painter:&egui::Painter,project:impl Fn(f32,f32,f32)->(egui::Pos2,f32),base:[f32;3],limit:f32,color:Color32,wire:bool,real_surface:bool)->bool{
    let pts: Vec<_> = points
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
    for &f in faces {
        if f.iter()
            .any(|&i| i >= pts.len() || points[i][2] as f32 > limit + 0.001)
        {
            continue;
        }
        let [a, b, c] = f.map(|i| pts[i]);
        let cross = (b.0 - a.0).rot90().dot(c.0 - a.0);
        if !cross.is_finite()||cross.abs()<1e-5{continue;}
        let shade = if real_surface {
            let [u,v,w]=f.map(|i|points[i]);let a=[v[0]-u[0],v[1]-u[1],v[2]-u[2]];let b=[w[0]-u[0],w[1]-u[1],w[2]-u[2]];let n=[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];let len=(n[0]*n[0]+n[1]*n[1]+n[2]*n[2]).sqrt();
            let light=if len>1e-12{((-0.40*n[0]-0.45*n[1]+0.80*n[2])/len).max(0.)}else{0.};color.gamma_multiply((0.42+0.58*light)as f32)
        }else if cross > 0. { color } else { color.gamma_multiply(0.72) };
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
pub(super) fn execute_with_python(mode:&str,path:PathBuf,entities:Vec<EngineeringEntity>,height:f64,interpreter:PathBuf)->Result<Vec<EngineeringEntity>,String>{
    if mode=="write_dxf"{return Err("旧DXF包络导出已停用；请使用本机模型水平截面DXF".into());}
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
        if self.vertical_tank_pending()||self.box_girder_pending()||self.proposal_has_pending(){return Err("先确认或取消建模候选，再导出已提交实体".into());}
        if self.cad_active()||self.sketch_has_draft()||self.unconfirmed_feature(){return Err("先应用或取消CAD草稿/特征预览，再导出已提交实体".into());}
        if selected{self.doc.entities.iter().find(|e|Some(e.id)==self.selected_id).cloned().map(|e|vec![e]).ok_or("请选择要交换的构件".into())}
        else{Ok(self.doc.entities.clone())}
    }
    fn exchange_path(&self,base:&str,ext:&str)->PathBuf{
        let first=self.export_dir.join(format!("{base}.{ext}"));
        if first.exists(){self.export_dir.join(format!("{base}_R{}_{}.{}",self.doc.revision,&Uuid::new_v4().simple().to_string()[..8],ext))}else{first}
    }
    pub(super) fn export_model_envelope_preview(&mut self,mjcf:bool){
        let run=(||->Result<(PathBuf,eng_bim::ModelEnvelopePreview),String>{
            if !self.collaboration_pending().is_empty(){return Err("先确认或取消工作候选，再导出已提交模型包络".into());}
            let entities=self.committed_exchange_sources(false)?;
            let (bytes,p,base,ext)=if mjcf{
                let (xml,p)=eng_sim::export_mujoco_visual_envelopes(&self.doc.project_id,self.doc.revision,&entities)?;
                (xml.into_bytes(),p,"mujoco_static_visual_envelopes","xml")
            }else{
                let p=eng_bim::model_envelope_preview(&self.doc.project_id,self.doc.revision,&entities)?;
                let bytes=serde_json::to_vec_pretty(&p).map_err(|e|e.to_string())?;
                (bytes,p,"model_envelope_preview","json")
            };
            std::fs::create_dir_all(&self.export_dir).map_err(|e|e.to_string())?;
            let path=self.exchange_path(base,ext);recovery::write_new(&path,&bytes).map_err(|e|format!("交换文件写入失败；原文件未覆盖：{e}"))?;Ok((path,p))
        })();
        match run{
            Ok((path,p))=>{
                let refs=p.envelopes.iter().filter(|e|e.reference).count();
                let rows=p.envelopes.iter().take(80).map(|e|format!("{} · {} · XYZ ({}, {}, {}) mm · {} × {} × {} mm",e.source_name,e.source_kind,e.origin_mm[0],e.origin_mm[1],e.origin_mm[2],e.size_mm[0],e.size_mm[1],e.size_mm[2])).collect::<Vec<_>>().join("\n");
                self.show_report(if mjcf{"MuJoCo静态可视包络导出"}else{"模型包络预览JSON导出"},format!("{} 个存储外包尺寸，仅可视预览；其中 {} 个参照对象。\n设计源世界坐标，非装配或施工位姿；不保留孔洞、曲面及真实层体。\n非实体、非正式工程量、非碰撞模型、未执行动力学。\n{}\n{}\n{}",p.envelopes.len(),refs,if mjcf{"MJCF米单位，固定worldbody；碰撞掩码0/0，不含关节或驱动。"}else{"JSON毫米单位；Engos非执行预览，非SolidCraft脚本。"},path.display(),rows));
                self.notify("明确包络预览已导出；请查看范围",false);
            }
            Err(e)=>{
                self.show_report("模型包络预览阻断",format!("没有生成占位/部分文件，原文件保持。\n{e}"));self.notify("模型包络预览未导出；请查看阻断依据",true);
            }
        }
    }
    pub(super) fn native_dxf_sections_export(&mut self,selected:bool){
        let run=(||->Result<(PathBuf,eng_interop::DxfSectionExport),String>{
            if !self.collaboration_pending().is_empty(){return Err("先确认或取消工作候选，再导出已提交模型截面".into());}
            let entities=self.committed_exchange_sources(selected)?;
            let sketches=if selected{vec![]}else{self.export_snapshot().sketches};
            let result=eng_interop::export_dxf_sections(&entities,&sketches)?;
            std::fs::create_dir_all(&self.export_dir).map_err(|e|e.to_string())?;
            let path=self.exchange_path("model_horizontal_sections","dxf");
            recovery::write_new(&path,result.text.as_bytes()).map_err(|e|format!("交换文件写入失败；原文件未覆盖：{e}"))?;Ok((path,result))
        })();
        match run{
            Ok((path,result))=>{
                let rows=result.evidence.iter().take(80).map(|e|if let Some(plane)=&e.sketch_plane{format!("{} · {} @ {} mm · Z={}…{} mm · {} LINE · WCS sketch, no section area",e.source_name,plane,e.sketch_offset_mm.unwrap().normalize(),e.z_low_mm.normalize(),e.z_high_mm.normalize(),e.segments)}else{format!("{} · Z={}…{} mm @ {} mm · {} · {} LINE",e.source_name,e.z_low_mm.normalize(),e.z_high_mm.normalize(),e.sample_z_mm.normalize(),e.area_mm2.map(|a|format!("{} m²",(a/dec!(1000000)).normalize())).unwrap_or("N/A (sketch)".into()),e.segments)}).collect::<Vec<_>>().join("\n");
                self.show_report("模型水平截面DXF导出",format!("已导出 {} 个独立截面/草图层，{} 条线段。\n毫米单位；世界XYZ；模型在实际层区间中点取截面；草图按已应用正交平面输出世界线段；保留源UUID/摘要。\n非合成平面图、非三维实体、非工程图。DXF不得自动重建为计量实体。\n主视口显示不等于DXF截面；请在CAD中查看各独立层。\n{}\n{}",result.evidence.len(),result.evidence.iter().map(|e|e.segments).sum::<usize>(),path.display(),rows));
                self.notify("模型水平截面DXF已导出；请查看范围",false);
            }
            Err(e)=>{
                self.show_report("模型水平截面DXF阻断",format!("没有生成占位/部分文件，原文件保持。\n{e}\n可明确选择单个受支持构件；参照、未知及圆管不代替实体截面。"));
                self.notify("模型水平截面DXF未导出；请查看阻断依据",true);
            }
        }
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
                if !read&&ext=="dxf"{if ui.button(crate::localize::tr(ui.ctx(),"模型水平截面 DXF（源坐标）")).clicked(){self.export_format("dxf-sections");ui.close_menu();return;}continue;}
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
    fn r10_old_dxf_command_missing_opening_and_elevation(){
        let mut a=EngCraftDesktopApp::blank();let mut e=wall();
        e.category=EntityCategory::BimSlab;e.origin=FixedPoint3D::from_mm(7000,2000,4000);e.dims=ExactDimension3D::from_mm(4000,3000,250);
        let op=&mut e.openings[0];op.orientation=Some(eng_core::OpeningOrientation::SlabXyThroughZ);op.width=FixedLength::from_mm(1000);op.height=FixedLength::from_mm(500);op.offset_x=FixedLength::from_mm(1000);op.sill_height=FixedLength::from_mm(500);
        a.doc.entities=vec![e];a.switch_module(ModuleId::Features);a.export_dir=test_directory();
        a.export_format("dxf");let path=a.export_dir.join("model_horizontal_sections.dxf");let data=std::fs::read_to_string(path).unwrap();
        assert!(data.contains("8000")&&data.contains("2500")&&data.contains("4125")&&data.contains("$INSUNITS"),"actual DXF lacks inner opening, section elevation and units: {}",data);
    }
    fn r10_slab()->EngineeringEntity{
        let mut e=wall();e.id=Uuid::from_u128(2);e.name="Elevated slab opening".into();e.category=EntityCategory::BimSlab;e.origin=FixedPoint3D::from_mm(7000,2000,4000);e.dims=ExactDimension3D::from_mm(4000,3000,250);
        let op=&mut e.openings[0];op.orientation=Some(eng_core::OpeningOrientation::SlabXyThroughZ);op.width=FixedLength::from_mm(1000);op.height=FixedLength::from_mm(500);op.offset_x=FixedLength::from_mm(1000);op.sill_height=FixedLength::from_mm(500);e
    }
    fn r10_layers()->EngineeringEntity{
        let mut e=wall();e.id=Uuid::from_u128(3);e.name="Eccentric hole layers".into();e.category=EntityCategory::SketchExtrusion;e.origin=FixedPoint3D::from_mm(-2000,1000,2000);e.dims=ExactDimension3D::from_mm(1000,600,200);e.openings.clear();
        e.property_overrides.insert("engcraft.profile.v1".into(),r#"[{"lo":0,"hi":100,"area":[{"exterior":[{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":600},{"x":0,"y":600},{"x":0,"y":0}],"interiors":[]}]},{"lo":100,"hi":200,"area":[{"exterior":[{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":600},{"x":0,"y":600},{"x":0,"y":0}],"interiors":[[{"x":100,"y":100},{"x":100,"y":300},{"x":300,"y":300},{"x":300,"y":100},{"x":100,"y":100}]]}]}]"#.into());
        for(k,v)in [("cad.volume_m3","0.116"),("cad.area_m2","0.6"),("cad.surface_m2","1.92")]{e.property_overrides.insert(k.into(),v.into());}e
    }
    fn r10_menu(a:&mut EngCraftDesktopApp,ctx:&egui::Context,label:&str,advanced:bool){
        use crate::compact_ui_tests::full_click;
        let (file,export,adv)=if a.ui_lang==UiLang::EnUs{("File","Export","Advanced CAD exchange")}else{("文件","导出","高级 CAD 交换")};
        full_click(a,ctx,file);full_click(a,ctx,export);if advanced{full_click(a,ctx,adv);}full_click(a,ctx,label);
    }
    #[test]
    fn r10_actual_menu_sections_world_units_openings_and_layer_intervals(){
        let mut a=EngCraftDesktopApp::blank();a.doc.entities=vec![wall(),r10_slab(),r10_layers()];
        let mut sk=eng_core::Sketch2D::rectangle("rotated-world","Rotated sketch source",60,100,500);
        sk.points=vec![eng_core::SketchPoint2D::from_mm(1000,2000),eng_core::SketchPoint2D::from_mm(1000,2100),eng_core::SketchPoint2D::from_mm(940,2100),eng_core::SketchPoint2D::from_mm(940,2000)];
        a.doc.sketches=vec![sk];a.recompute_all();a.switch_module(ModuleId::Features);a.selected_id=Some(Uuid::from_u128(2));a.export_dir=test_directory();
        let original=serde_json::to_value(&a.doc).unwrap();let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        r10_menu(&mut a,&ctx,"模型水平截面 DXF（源坐标）",false);
        assert_eq!(a.manager.report.as_ref().unwrap().0,"模型水平截面DXF导出");
        crate::compact_ui_tests::capture_context(&mut a,&ctx,"R10_zh_sections");
        let p=a.export_dir.join("model_horizontal_sections.dxf");let raw=std::fs::read_to_string(&p).unwrap();assert!(eng_interop::is_section_dxf(&raw));
        let meta=raw.lines().filter_map(|s|s.strip_prefix("ENGOS_SECTION ")).map(|s|serde_json::from_str::<eng_interop::DxfSectionEvidence>(s).unwrap()).collect::<Vec<_>>();
        assert_eq!(meta.len(),7);assert_eq!(meta[0].area_mm2,Some(dec!(1200000)));assert_eq!(meta[1].area_mm2,Some(dec!(900000)));assert_eq!(meta[2].area_mm2,Some(dec!(1200000)));
        assert_eq!(meta[3].sample_z_mm,dec!(4125));assert_eq!(meta[3].area_mm2,Some(dec!(11500000)));
        assert_eq!(meta[4].sample_z_mm,dec!(2050));assert_eq!(meta[5].sample_z_mm,dec!(2150));assert_eq!(meta[5].area_mm2,Some(dec!(560000)));
        assert_eq!(meta[6].sample_z_mm,dec!(500));assert_eq!(meta[6].area_mm2,None);
        assert_eq!(serde_json::to_value(&a.doc).unwrap(),original);
        a.ui_lang=UiLang::EnUs;crate::compact_ui_tests::capture_context(&mut a,&ctx,"R10_en_sections");
        a.manager.report=None;
        // The advanced CAD route must use exactly the same native validator,
        // not the old Python bbox or any optional adapter.
        r10_menu(&mut a,&ctx,"Model horizontal sections DXF (source coordinates)",true);
        assert_eq!(a.manager.report.as_ref().unwrap().0,"模型水平截面DXF导出");assert!(a.cad_job.is_none());
        let next=std::fs::read_dir(&a.export_dir).unwrap().filter_map(Result::ok).find(|p|p.file_name().to_string_lossy().starts_with("model_horizontal_sections_R")).unwrap().path();
        assert_eq!(std::fs::read_to_string(next).unwrap(),raw);
        assert_eq!(std::fs::read_to_string(&p).unwrap(),raw);assert_eq!(serde_json::to_value(&a.doc).unwrap(),original);
        if let Some(output)=std::env::var_os("ENGOS_DXF_TEST_OUTPUT"){let d=PathBuf::from(output);std::fs::create_dir_all(&d).unwrap();std::fs::write(d.join("R10_actual_sections.dxf"),raw).unwrap();std::fs::write(d.join("R10_source.json"),serde_json::to_vec_pretty(&a.doc.entities).unwrap()).unwrap();}
        std::fs::remove_dir_all(&a.export_dir).unwrap();
    }
    #[test]
    fn r10_actual_mixed_invalid_reference_selected_and_pending(){
        let mut a=EngCraftDesktopApp::blank();let mut bad=r10_slab();bad.openings[0].orientation=None;a.doc.entities=vec![wall(),bad];a.selected_id=Some(Uuid::from_u128(1));a.switch_module(ModuleId::Features);a.export_dir=test_directory();
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        r10_menu(&mut a,&ctx,"模型水平截面 DXF（源坐标）",false);assert_eq!(a.manager.report.as_ref().unwrap().0,"模型水平截面DXF阻断");assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),0);
        crate::compact_ui_tests::capture_context(&mut a,&ctx,"R10_zh_invalid_direction");a.manager.report=None;
        let p=a.export_dir.join("model_horizontal_sections.dxf");std::fs::write(&p,b"prior immutable").unwrap();
        r10_menu(&mut a,&ctx,"模型截面 DXF · 当前构件",false);assert_eq!(a.manager.report.as_ref().unwrap().0,"模型水平截面DXF导出");assert_eq!(std::fs::read(&p).unwrap(),b"prior immutable");assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),2);a.manager.report=None;
        let mut ref_entity=wall();ref_entity.id=Uuid::from_u128(12);ref_entity.assembly_group="2D-DXF-Reconstructed".into();a.doc.entities.push(ref_entity);a.selected_id=Some(Uuid::from_u128(12));a.ui_lang=UiLang::EnUs;
        r10_menu(&mut a,&ctx,"Model sections DXF · selected component",false);assert_eq!(a.manager.report.as_ref().unwrap().0,"模型水平截面DXF阻断");assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),2);crate::compact_ui_tests::capture_context(&mut a,&ctx,"R10_en_reference_blocked");a.manager.report=None;
        a.ai_prompt="建一个 5.5米 x 2.2米 x 2.4米 的钢结构模块化水泵撬块".into();a.ai_run_prompt();assert!(a.proposal_has_pending());a.export_format("dxf-sections");assert!(a.proposal_has_pending());assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),2);a.cancel_preview();
        a.doc.entities[2].category=EntityCategory::MepPipe;a.doc.entities[2].assembly_group="Native".into();a.doc.entities[2].openings.clear();a.doc.entities[2].dims=ExactDimension3D::from_mm(2000,200,200);
        a.doc.entities[2].cylinder=Some(eng_core::ExactCylinder{outer_diameter:FixedLength::from_mm(200),wall_thickness:FixedLength::from_mm(10),length:FixedLength::from_mm(2000)});
        a.export_format("dxf-sections-selected");assert!(a.manager.report.as_ref().unwrap().1.contains("不支持圆柱/圆管水平截面"));assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),2);
        std::fs::remove_dir_all(&a.export_dir).unwrap();
    }
    #[test]
    fn r10_actual_reference_dxf_reconstruction_no_qto_or_solid_export(){
        let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Features);
        let raw="0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nWALL_NORTH\n10\n0\n20\n0\n11\n8000\n21\n0\n0\nLINE\n8\nWALL_NORTH\n10\n8000\n20\n0\n11\n8000\n21\n250\n0\nTEXT\n8\nWALL_NORTH\n10\n0\n20\n0\n1\nNorth Wall H=3600mm\n0\nENDSEC\n0\nEOF\n";
        a.preview_dxf(raw);assert!(a.proposal_has_pending());let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::compact_ui_tests::capture_context(&mut a,&ctx,"R10_zh_reference_preview");a.ui_lang=UiLang::EnUs;crate::compact_ui_tests::capture_context(&mut a,&ctx,"R10_en_reference_preview");a.ui_lang=UiLang::ZhCn;
        crate::compact_ui_tests::full_click(&mut a,&ctx,"确认添加");assert_eq!(a.doc.entities.len(),1);
        let e=&a.doc.entities[0];assert_eq!(eng_bim::reference_geometry_status(e),eng_bim::ReferenceGeometryStatus::ReferenceEnvelope);assert!(matches!(e.classification,TagClassification::Draft));assert!(e.property_id.is_none());
        assert!(eng_qto::measurement_trace(e).is_err());assert!(eng_interop::validate_solid_export(&[e.clone()]).is_err());assert!(a.qto.lines.is_empty());
        let source=e.property_overrides[eng_bim::REFERENCE_ENVELOPE_KEY].clone();assert!(source.contains(&eng_interop::dxf_source_sha256(raw.as_bytes())));
        let pack=pack_ecp_bundle(&a.export_snapshot()).unwrap();a.replace_document(unpack_ecp_bundle(&pack).unwrap().1);
        assert_eq!(a.doc.entities[0].property_overrides[eng_bim::REFERENCE_ENVELOPE_KEY],source);assert!(a.doc.entities[0].is_reference_geometry());
        let export=eng_interop::export_dxf_sections(&[wall()],&[]).unwrap();a.preview_dxf(&export.text);assert!(!a.proposal_has_pending());assert_eq!(a.doc.entities.len(),1);
    }
    #[test]
    fn r12_actual_solidcraft_request_must_not_export_fake_box_script(){
        let mut a=EngCraftDesktopApp::blank();a.doc.entities=vec![wall()];a.switch_module(ModuleId::Features);a.export_dir=test_directory();
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);use crate::compact_ui_tests::full_click;
        full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"导出");full_click(&mut a,&ctx,"SolidCraft 实体脚本（未验证）");
        assert!(!a.export_dir.join("solidcraft.sc.json").exists(),"unverified script replaced wall opening with box");assert_eq!(a.manager.report.as_ref().unwrap().0,"SolidCraft实体导出阻断");crate::compact_ui_tests::capture_context(&mut a,&ctx,"R12_zh_solidcraft_block");
    }
    #[test]
    fn r12_actual_dynamics_request_must_not_export_fake_physics(){
        let mut a=EngCraftDesktopApp::blank();a.doc.entities=vec![wall()];a.switch_module(ModuleId::Features);a.export_dir=test_directory();
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);use crate::compact_ui_tests::full_click;
        full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"导出");full_click(&mut a,&ctx,"MuJoCo 动力学（未验证）");
        assert!(!a.export_dir.join("dynamics_mujoco.xml").exists(),"unverified dynamics request exported all-box physics XML");assert_eq!(a.manager.report.as_ref().unwrap().0,"MuJoCo动力学导出阻断");a.ui_lang=UiLang::EnUs;crate::compact_ui_tests::capture_context(&mut a,&ctx,"R12_en_dynamics_block");
    }
    #[test]
    fn r12_actual_ecp_save_no_embedded_executable_fake_script(){
        let mut a=EngCraftDesktopApp::blank();a.doc.entities=vec![wall()];a.switch_module(ModuleId::Features);a.export_dir=test_directory();
        a.export_format("ecp");let bytes=std::fs::read(a.export_dir.join(&a.project_file)).unwrap();
        let old=b"geometry/solidcraft.sc.json";assert!(!bytes.windows(old.len()).any(|x|x==old),"ECP embedded unverified all-box script");
    }
    fn r12_menu(a:&mut EngCraftDesktopApp,ctx:&egui::Context,label:&str){
        use crate::compact_ui_tests::full_click;let(file,export)=if a.ui_lang==UiLang::EnUs{("File","Export")}else{("文件","导出")};full_click(a,ctx,file);full_click(a,ctx,export);full_click(a,ctx,label);
    }
    fn r12_sources()->Vec<EngineeringEntity>{
        let mut w=wall();w.name="Same name & <tag>".into();
        let mut pipe=wall();pipe.id=Uuid::from_u128(2);pipe.name=w.name.clone();pipe.category=EntityCategory::MepPipe;pipe.openings.clear();pipe.origin=FixedPoint3D::from_mm(1000,-1000,2000);pipe.dims=ExactDimension3D::from_mm(2000,200,200);
        pipe.cylinder=Some(eng_core::ExactCylinder{outer_diameter:FixedLength::from_mm(200),wall_thickness:FixedLength::from_mm(10),length:FixedLength::from_mm(2000)});
        let raw="0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nWALL_NORTH\n10\n0\n20\n0\n11\n8000\n21\n0\n0\nLINE\n8\nWALL_NORTH\n10\n8000\n20\n0\n11\n8000\n21\n250\n0\nTEXT\n8\nWALL_NORTH\n10\n0\n20\n0\n1\nNorth Wall H=3600mm\n0\nENDSEC\n0\nEOF\n";
        let refer=eng_ai::reconstruct_3d_from_dxf(raw,"EPC",dec!(3000),1).reconstructed.remove(0).entity;
        assert_eq!(eng_bim::reference_geometry_status(&refer),eng_bim::ReferenceGeometryStatus::ReferenceEnvelope);
        let mut legacy=wall();legacy.id=Uuid::from_u128(4);legacy.name="Legacy DXF".into();legacy.assembly_group="2D-DXF-Reconstructed".into();legacy.openings.clear();legacy.origin=FixedPoint3D::from_mm(-2000,500,700);legacy.dims=ExactDimension3D::from_mm(1200,600,400);
        vec![w,pipe,refer,legacy]
    }
    #[test]
    fn r12_actual_explicit_preview_json_mjcf_and_ecp_source(){
        let mut a=EngCraftDesktopApp::blank();a.doc.entities=r12_sources();a.recompute_all();a.switch_module(ModuleId::Features);a.export_dir=test_directory();
        let orig=serde_json::to_value(&a.doc).unwrap();let qty=a.qto.lines.clone();let cost=a.cost.grand_total_incl_tax;let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        r12_menu(&mut a,&ctx,"模型包络预览 JSON（非脚本）");assert_eq!(a.manager.report.as_ref().unwrap().0,"模型包络预览JSON导出");crate::compact_ui_tests::capture_context(&mut a,&ctx,"R12_zh_json_preview");a.manager.report=None;
        let json_path=a.export_dir.join("model_envelope_preview.json");let raw=std::fs::read(&json_path).unwrap();let j:serde_json::Value=serde_json::from_slice(&raw).unwrap();
        assert_eq!(j["executable"],false);assert_eq!(j["formal_quantities"],false);assert_eq!(j["geometry_verified"],false);assert_eq!(j["length_unit"],"mm");assert_eq!(j["envelopes"].as_array().unwrap().len(),4);
        assert_eq!(j["envelopes"][0]["source_kind"],"stored_native_openings");assert_eq!(j["envelopes"][1]["source_kind"],"stored_native_cylinder");assert_eq!(j["envelopes"][2]["reference"],true);assert_eq!(j["envelopes"][3]["source_kind"],"legacy_reference_suspect");
        a.ui_lang=UiLang::EnUs;r12_menu(&mut a,&ctx,"MuJoCo static visual envelopes (no collision)");assert_eq!(a.manager.report.as_ref().unwrap().0,"MuJoCo静态可视包络导出");crate::compact_ui_tests::capture_context(&mut a,&ctx,"R12_en_mjcf_preview");
        let xml_path=a.export_dir.join("mujoco_static_visual_envelopes.xml");let xml=std::fs::read_to_string(&xml_path).unwrap();assert_eq!(xml.matches("contype=\"0\" conaffinity=\"0\"").count(),4);assert!(xml.contains("pos=\"3 2.15 1.5\" size=\"2 0.15 1.5\""));assert!(!xml.contains("<body"));assert!(!xml.contains("<joint"));
        a.manager.report=None;r12_menu(&mut a,&ctx,"MuJoCo static visual envelopes (no collision)");assert_eq!(std::fs::read_to_string(&xml_path).unwrap(),xml);assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),3);
        a.manager.report=None;a.export_format("ecp");let path=a.export_dir.join(&a.project_file);let bytes=std::fs::read(&path).unwrap();let (m,d)=unpack_ecp_bundle(&bytes).unwrap();assert!(m.solidcraft_compat.contains("NOT_VERIFIED"));assert_eq!(serde_json::to_value(d).unwrap(),orig);assert_eq!(a.qto.lines,qty);assert_eq!(a.cost.grand_total_incl_tax,cost);assert_eq!(serde_json::to_value(&a.doc).unwrap(),orig);
        if let Some(output)=std::env::var_os("ENGOS_ENVELOPE_TEST_OUTPUT"){let dir=PathBuf::from(output);std::fs::create_dir_all(&dir).unwrap();std::fs::write(dir.join("R12_actual.json"),&raw).unwrap();std::fs::write(dir.join("R12_actual.xml"),&xml).unwrap();std::fs::write(dir.join("R12_actual.ecp"),&bytes).unwrap();std::fs::write(dir.join("R12_source.json"),serde_json::to_vec_pretty(&a.doc.entities).unwrap()).unwrap();}
        std::fs::remove_dir_all(&a.export_dir).unwrap();
    }
    #[test]
    fn r12_actual_preview_invalid_pending_and_legacy_file_preservation(){
        let mut a=EngCraftDesktopApp::blank();a.doc.entities=r12_sources();a.recompute_all();a.switch_module(ModuleId::Features);a.export_dir=test_directory();let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let old_json=a.export_dir.join("model_envelope_preview.json");let old_xml=a.export_dir.join("mujoco_static_visual_envelopes.xml");std::fs::write(&old_json,b"original JSON").unwrap();std::fs::write(&old_xml,b"original XML").unwrap();
        a.doc.entities[0].dims.length=FixedLength::ZERO;r12_menu(&mut a,&ctx,"模型包络预览 JSON（非脚本）");assert_eq!(a.manager.report.as_ref().unwrap().0,"模型包络预览阻断");assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),2);crate::compact_ui_tests::capture_context(&mut a,&ctx,"R12_zh_invalid_dims");a.manager.report=None;
        a.doc.entities[0].dims.length=FixedLength::from_mm(4000);a.doc.entities[0].property_overrides.insert("cad.feature_dependency_stale".into(),"true".into());a.export_format("mjcf-envelope");assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),2);a.doc.entities[0].property_overrides.clear();
        let id=a.doc.entities[1].id;a.doc.entities[1].id=a.doc.entities[0].id;a.export_format("mjcf-envelope");assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),2);a.doc.entities[1].id=id;
        let ref_marker=a.doc.entities[2].property_overrides[eng_bim::REFERENCE_ENVELOPE_KEY].clone();a.doc.entities[2].property_overrides.insert(eng_bim::REFERENCE_ENVELOPE_KEY.into(),"invalid".into());a.export_format("model-envelope");assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),2);a.doc.entities[2].property_overrides.insert(eng_bim::REFERENCE_ENVELOPE_KEY.into(),ref_marker);
        a.ai_prompt="建一个 5.5米 x 2.2米 x 2.4米 的钢结构模块化水泵撬块".into();a.ai_run_prompt();assert!(a.proposal_has_pending());a.export_format("mjcf-envelope");assert!(a.proposal_has_pending());assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),2);a.cancel_preview();a.manager.report=None;
        r12_menu(&mut a,&ctx,"模型包络预览 JSON（非脚本）");assert_eq!(std::fs::read(&old_json).unwrap(),b"original JSON");a.export_format("mjcf-envelope");assert_eq!(std::fs::read(&old_xml).unwrap(),b"original XML");assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),4);
        std::fs::remove_dir_all(&a.export_dir).unwrap();
    }
    #[test]
    fn r12_actual_empty_or_invalid_ecp_preserves_canonical_state_without_preview(){
        for entities in [vec![],{let mut e=wall();e.dims.length=FixedLength::ZERO;vec![e]}]{
            let mut a=EngCraftDesktopApp::blank();a.doc.entities=entities;a.export_dir=test_directory();let state=serde_json::to_value(&a.doc).unwrap();a.export_format("ecp");let bytes=std::fs::read(a.export_dir.join(&a.project_file)).unwrap();
            let needle=b"geometry/model_envelope_preview_status.json";assert!(bytes.windows(needle.len()).any(|x|x==needle));let (_,d)=unpack_ecp_bundle(&bytes).unwrap();assert_eq!(serde_json::to_value(d).unwrap(),state);
            std::fs::remove_dir_all(&a.export_dir).unwrap();
        }
    }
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

#[cfg(test)]
mod r14a_export_tests{
 use super::*;use crate::compact_ui_tests::{stable_dialog_click as click,capture};
 #[test]
 fn r14a_actual_ifc_dxf_menu_and_legacy_refusal(){
  let e=crate::box_girder::fixture();let mut a=EngCraftDesktopApp::blank();a.doc.entities=vec![e.clone()];a.recompute_all();a.switch_module(ModuleId::Features);a.selected_id=Some(e.id);a.export_dir=std::env::temp_dir().join(format!("engos-r14a-{}",Uuid::new_v4()));std::fs::create_dir_all(&a.export_dir).unwrap();
  let ctx=egui::Context::default();install_solidworks_theme(&ctx);click(&mut a,&ctx,"文件");click(&mut a,&ctx,"导出");click(&mut a,&ctx,"IFC 4.3 实体（本机）");assert_eq!(a.manager.report.as_ref().unwrap().0,"IFC 4.3 实体导出");let ifc=a.export_dir.join("model_ifc43.ifc");assert!(ifc.exists());capture(&mut a,"R14A_zh_ifc");a.manager.report=None;
  click(&mut a,&ctx,"文件");click(&mut a,&ctx,"导出");click(&mut a,&ctx,"模型水平截面 DXF（源坐标）");assert_eq!(a.manager.report.as_ref().unwrap().0,"模型水平截面DXF导出");let dxf=a.export_dir.join("model_horizontal_sections.dxf");assert!(dxf.exists());capture(&mut a,"R14A_zh_dxf");a.manager.report=None;
  let v=eng_interop::validate_solid_export(&[e.clone()]).unwrap();assert_eq!(v[0].net_volume_m3,dec!(25.76));assert_eq!(v[0].solid_items,4);
  let section=eng_interop::export_dxf_sections(&[e.clone()],&[]).unwrap();assert_eq!(section.evidence.len(),4);assert_eq!(section.evidence.iter().map(|s|s.area_mm2.unwrap()*(s.z_high_mm-s.z_low_mm)).sum::<Decimal>()/dec!(1000000000),dec!(25.76));
  assert_eq!(section.evidence[1].area_mm2,Some(dec!(2800000)));assert_eq!(section.evidence[2].area_mm2,Some(dec!(2800000)));assert!(section.evidence.iter().all(|s|s.source_id==e.id.to_string()));
  let bytes=std::fs::read(&ifc).unwrap();let mut old=e.clone();old.property_overrides.clear();old.name="Prestressed Box Girder #99".into();a.doc.entities=vec![old];a.recompute_all();a.export_format("ifc");assert_eq!(a.manager.report.as_ref().unwrap().0,"IFC 4.3 导出阻断");assert_eq!(std::fs::read(&ifc).unwrap(),bytes);assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),2);capture(&mut a,"R14A_zh_legacy_ifc_blocked");
  if let Some(dir)=std::env::var_os("ENGOS_R14A_OUTPUT"){let d=PathBuf::from(dir);std::fs::create_dir_all(&d).unwrap();std::fs::copy(ifc,d.join("box.ifc")).unwrap();std::fs::copy(dxf,d.join("box.dxf")).unwrap();std::fs::write(d.join("dxf-evidence.json"),serde_json::to_vec_pretty(&section.evidence).unwrap()).unwrap();}
  std::fs::remove_dir_all(&a.export_dir).unwrap();
 }
 #[test]
 #[ignore="requires explicit real CAD adapter interpreter"]
 fn r14a_real_step_adapter_only_verified_material_geometry(){
  let e=crate::box_girder::fixture();let python=PathBuf::from(std::env::var_os("ENGOS_TEST_CAD_PYTHON").expect("explicit CAD interpreter"));let dir=std::env::temp_dir().join(format!("engos-r14a-step-{}",Uuid::new_v4()));std::fs::create_dir_all(&dir).unwrap();let p=dir.join("box.step");execute_with_python("write_step",p.clone(),vec![e.clone()],0.,python.clone()).unwrap();let rows=execute_with_python("read_step",p.clone(),vec![],0.,python).unwrap();assert_eq!(rows.len(),4);let mut volumes=rows.iter().map(|e|e.property_overrides["cad.volume_m3"].parse::<f64>().unwrap()).collect::<Vec<_>>();volumes.sort_by(f64::total_cmp);let actual=volumes.iter().sum::<f64>();assert!((actual-25.76).abs()<1e-8,"{actual}");assert!((volumes[0]-3.92).abs()<1e-8&&(volumes[1]-3.92).abs()<1e-8&&(volumes[2]-8.96).abs()<1e-8&&(volumes[3]-8.96).abs()<1e-8,"{volumes:?}");assert!(rows.iter().all(|e|e.is_reference_geometry()));if let Some(d)=std::env::var_os("ENGOS_R14A_OUTPUT"){let d=PathBuf::from(d);std::fs::create_dir_all(&d).unwrap();std::fs::copy(&p,d.join("box.step")).unwrap();std::fs::write(d.join("step-readback.json"),serde_json::to_vec_pretty(&rows).unwrap()).unwrap();}std::fs::remove_dir_all(dir).unwrap();
 }
}
#[cfg(test)]
mod r14b_export_tests{
 use super::*;use crate::compact_ui_tests::{stable_dialog_click as click,capture};
 #[test]
 fn r14b_actual_ifc_dxf_menu_and_legacy_refusal(){
  let e=crate::vertical_tank::fixture();let s=eng_bim::VerticalTankSpec::from_entity(&e).unwrap();let m=s.measures().unwrap();let mut a=EngCraftDesktopApp::blank();a.doc.entities=vec![e.clone()];a.recompute_all();a.switch_module(ModuleId::Features);a.selected_id=Some(e.id);a.export_dir=std::env::temp_dir().join(format!("engos-r14b-{}",Uuid::new_v4()));std::fs::create_dir_all(&a.export_dir).unwrap();let ctx=egui::Context::default();install_solidworks_theme(&ctx);
  click(&mut a,&ctx,"文件");click(&mut a,&ctx,"导出");click(&mut a,&ctx,"IFC 4.3 实体（本机）");assert_eq!(a.manager.report.as_ref().unwrap().0,"IFC 4.3 实体导出");let ifc=a.export_dir.join("model_ifc43.ifc");assert!(ifc.exists());assert!(std::fs::read_to_string(&ifc).unwrap().contains("IFCTANK"));capture(&mut a,"R14B_zh_ifc");a.manager.report=None;
  click(&mut a,&ctx,"文件");click(&mut a,&ctx,"导出");click(&mut a,&ctx,"模型水平截面 DXF（源坐标）");assert_eq!(a.manager.report.as_ref().unwrap().0,"模型水平截面DXF导出");let dxf=a.export_dir.join("model_horizontal_sections.dxf");assert!(dxf.exists());capture(&mut a,"R14B_zh_dxf");a.manager.report=None;
  let ev=eng_interop::validate_solid_export(&[e.clone()]).unwrap();assert_eq!(ev[0].net_volume_m3,m.polygon_material_m3);assert_eq!(ev[0].solid_items,2);let section=eng_interop::export_dxf_sections(&[e.clone()],&[]).unwrap();assert_eq!(section.evidence.len(),2);assert_eq!(section.evidence[0].segments,256);assert_eq!(section.evidence[1].segments,512);assert!((section.evidence.iter().map(|s|s.area_mm2.unwrap()*(s.z_high_mm-s.z_low_mm)).sum::<Decimal>()/dec!(1000000000)-m.polygon_material_m3).abs()<dec!(0.00000000001));
  let bytes=std::fs::read(&ifc).unwrap();let mut old=e.clone();old.property_overrides.clear();old.name="Revolved Pressure Vessel Ø1400 #99".into();old.cylinder=Some(eng_core::ExactCylinder{outer_diameter:FixedLength::from_mm(1400),wall_thickness:FixedLength::from_mm(14),length:FixedLength::from_mm(2600)});a.doc.entities=vec![old];a.recompute_all();a.export_format("ifc");assert_eq!(a.manager.report.as_ref().unwrap().0,"IFC 4.3 导出阻断");assert_eq!(std::fs::read(&ifc).unwrap(),bytes);a.export_format("dxf-sections");assert_eq!(a.manager.report.as_ref().unwrap().0,"模型水平截面DXF阻断");assert_eq!(std::fs::read_dir(&a.export_dir).unwrap().count(),2);capture(&mut a,"R14B_zh_legacy_export_blocked");
  if let Some(dir)=std::env::var_os("ENGOS_R14B_OUTPUT"){let d=PathBuf::from(dir);std::fs::create_dir_all(&d).unwrap();std::fs::copy(ifc,d.join("tank.ifc")).unwrap();std::fs::copy(dxf,d.join("tank.dxf")).unwrap();std::fs::write(d.join("dxf-evidence.json"),serde_json::to_vec_pretty(&section.evidence).unwrap()).unwrap();std::fs::write(d.join("nominal-and-polygon.json"),serde_json::to_vec_pretty(&json!({"material_m3":m.polygon_material_m3,"capacity_m3":m.polygon_capacity_m3,"nominal_material_m3":m.nominal_material_m3,"nominal_capacity_m3":m.nominal_capacity_m3,"material_error_pct":m.material_error_pct,"capacity_error_pct":m.capacity_error_pct})).unwrap()).unwrap();}std::fs::remove_dir_all(&a.export_dir).unwrap();
 }
 #[test]
 #[ignore="requires explicit real CAD adapter interpreter"]
 fn r14b_real_step_adapter_two_polygon_solids(){let e=crate::vertical_tank::fixture();let m=eng_bim::VerticalTankSpec::from_entity(&e).unwrap().measures().unwrap();let python=PathBuf::from(std::env::var_os("ENGOS_TEST_CAD_PYTHON").expect("explicit CAD interpreter"));let dir=std::env::temp_dir().join(format!("engos-r14b-step-{}",Uuid::new_v4()));std::fs::create_dir_all(&dir).unwrap();let p=dir.join("tank.step");execute_with_python("write_step",p.clone(),vec![e.clone()],0.,python.clone()).unwrap();let rows=execute_with_python("read_step",p.clone(),vec![],0.,python).unwrap();assert_eq!(rows.len(),2);let actual=rows.iter().map(|e|e.property_overrides["cad.volume_m3"].parse::<f64>().unwrap()).sum::<f64>();let expected=m.polygon_material_m3.to_string().parse::<f64>().unwrap();assert!((actual-expected).abs()<1e-8,"{actual} vs {expected}");assert!(rows.iter().all(|e|e.is_reference_geometry()));if let Some(d)=std::env::var_os("ENGOS_R14B_OUTPUT"){let d=PathBuf::from(d);std::fs::create_dir_all(&d).unwrap();std::fs::copy(&p,d.join("tank.step")).unwrap();std::fs::write(d.join("step-readback.json"),serde_json::to_vec_pretty(&rows).unwrap()).unwrap();}std::fs::remove_dir_all(dir).unwrap();}
}
