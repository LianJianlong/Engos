//! Opt-in, local FreeCAD TechDraw process and immutable source-bound paper projection.
//! No project file, macro, external service, or automatic runtime installation.
use super::*;
use std::{path::{Path,PathBuf},process::{Command,Stdio},sync::{Arc,atomic::{AtomicBool,Ordering}},thread::{self,JoinHandle},time::{Duration,Instant}};
const WORKER:&str=include_str!("../../cad/techdraw.py");
const MAX_RESULT:u64=16*1024*1024;
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub(super) struct KernelEdge{kind:String,#[serde(default)]points:Vec<[f64;2]>,#[serde(default)]center:Option<[f64;2]>,#[serde(default)]radius:Option<f64>,exact_vertices:Vec<[f64;2]>,basis:String}
impl KernelEdge{
    fn finite(p:[f64;2])->bool{p.iter().all(|v|v.is_finite()&&v.abs()<=1e9&&(*v-*v as f32 as f64).abs()<=0.02)}
    fn point(p:[f64;2])->Pos2{pos2(p[0] as f32,p[1] as f32)}
    fn valid(&self)->bool{
        if self.basis.is_empty()||self.basis.len()>200||!self.points.iter().chain(&self.exact_vertices).all(|p|Self::finite(*p))||self.center.is_some_and(|p|!Self::finite(p))||self.radius.is_some_and(|r|!r.is_finite()||r<=0.||r>1e9){return false;}
        match self.kind.as_str(){"line"=>self.points.len()==2&&self.points[0]!=self.points[1]&&self.exact_vertices==self.points&&self.center.is_none()&&self.radius.is_none(),"circle"=>self.center.is_some()&&self.radius.is_some()&&self.points.is_empty()&&self.exact_vertices.is_empty(),"arc"=>self.center.is_some()&&self.radius.is_some()&&self.points.len()==3&&self.exact_vertices==vec![self.points[0],self.points[2]]&&self.points.windows(2).all(|w|w[0]!=w[1])&&self.points.iter().all(|p|{let c=self.center.unwrap();((p[0]-c[0]).hypot(p[1]-c[1])-self.radius.unwrap()).abs()<0.01}),"sampled"=>(2..=10000).contains(&self.points.len())&&self.exact_vertices.is_empty()&&self.center.is_none()&&self.radius.is_none()&&self.points.windows(2).all(|w|w[0]!=w[1]),_=>false}
    }
}
impl KernelEdge{
    fn bounds_points(&self)->Vec<[f64;2]>{
        let mut points=self.points.clone();if let (Some(c),Some(r))=(self.center,self.radius){let tau=std::f64::consts::TAU;let sweep=if self.kind=="arc"{let angle=|p:[f64;2]|(p[1]-c[1]).atan2(p[0]-c[0]);let a=angle(self.points[0]);let m=angle(self.points[1]);let b=angle(self.points[2]);let pos=(b-a).rem_euclid(tau);Some((a,if (m-a).rem_euclid(tau)<=pos{pos}else{pos-tau}))}else{None};for j in 0..4{let t=j as f64*std::f64::consts::FRAC_PI_2;if sweep.is_none_or(|(a,s)|if s>0.{(t-a).rem_euclid(tau)<=s+1e-10}else{(a-t).rem_euclid(tau)<=-s+1e-10}){points.push([c[0]+r*t.cos(),c[1]+r*t.sin()]);}}}points
    }
}

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub(super) struct KernelView{view:View,coordinate_mm:Option<f64>,raw_groups:[usize;10],visible:Vec<KernelEdge>,hidden:Vec<KernelEdge>,section_area_mm2:Option<f64>,hatch_loops:Vec<Vec<[f64;2]>>}
impl KernelView{fn valid(&self)->bool{
    !matches!(self.view,View::Blank|View::Detail)&&self.visible.len()>0&&self.visible.len()<=20000&&self.hidden.len()<=20000&&self.raw_groups.iter().all(|n|*n<=40000)&&self.visible.iter().chain(&self.hidden).all(KernelEdge::valid)&&self.hatch_loops.iter().all(|r|(4..=10001).contains(&r.len())&&r.first()==r.last()&&r.iter().all(|p|KernelEdge::finite(*p)))&&if self.view.section(){self.coordinate_mm.is_some_and(|v|v.is_finite()&&v.abs()<=1e9)&&self.section_area_mm2.is_some_and(|v|v.is_finite()&&v>0.)&&!self.hatch_loops.is_empty()&&self.hidden.is_empty()}else{self.coordinate_mm.is_none()&&self.section_area_mm2.is_none()&&self.hatch_loops.is_empty()}
}}
impl KernelView{
    fn geometry_check(&self,e:&EngineeringEntity)->Result<(),String>{
        let b=bounds(e,self.view);let expect=[b.left()as f64,b.top()as f64,b.right()as f64,b.bottom()as f64];let tolerance=0.05;let mut measured=[f64::INFINITY,f64::INFINITY,f64::NEG_INFINITY,f64::NEG_INFINITY];
        for (is_visible,rows) in [(true,&self.visible),(false,&self.hidden)]{for edge in rows{for p in edge.bounds_points(){if p[0]<expect[0]-tolerance||p[1]<expect[1]-tolerance||p[0]>expect[2]+tolerance||p[1]>expect[3]+tolerance{return Err("TechDraw投影点超出已核实体范围".into());}if is_visible{measured[0]=measured[0].min(p[0]);measured[1]=measured[1].min(p[1]);measured[2]=measured[2].max(p[0]);measured[3]=measured[3].max(p[1]);}}}}
        if !self.view.section()&&measured.iter().zip(expect).any(|(a,b)|(*a-b).abs()>tolerance){return Err("TechDraw投影外界与已核源尺寸不一致".into());}
        if self.view.section(){let q=self.coordinate_mm.unwrap();let actual=self.section_area_mm2.unwrap();let expected=if let Some(c)=e.cylinder{let r=c.outer_diameter.as_nm()as f64/2e6;let t=c.wall_thickness.as_nm()as f64/1e6;let inner=if t>0.&&t<r{r-t}else{0.};let l=c.length.as_nm()as f64/1e6;if self.view==View::SectionX{std::f64::consts::PI*(r*r-inner*inner)}else{let center=if self.view==View::SectionY{e.origin.y.as_nm()as f64/1e6+r}else{e.origin.z.as_nm()as f64/1e6+r};let delta=q-center;2.*l*((r*r-delta*delta).max(0.).sqrt()-(inner*inner-delta*delta).max(0.).sqrt())}}else{let model=PaperModel::prepare(e)?;let trace=if self.view.vertical_section(){model.vertical_trace(self.view,q as f32)?}else{model.trace(self.view,q as f32)};trace.section_area_mm2.ok_or("原生源未验证此剖切位置材料截面")?};
            if expected<=0.||(actual-expected).abs()>0.01_f64.max(expected*1e-5){return Err("TechDraw真实截面积与独立源材料截面积不一致".into());}
        }
        Ok(())
    }
}

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub(super) struct KernelProjection{schema:u32,operation:String,units:String,request_id:Uuid,source_uuid:Uuid,source_sha256:String,source_revision:u32,backend_version:String,occt_version:String,volume_mm3:f64,views:Vec<KernelView>}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub(super) struct TechDrawSnapshot{pub(super) projection:KernelProjection,sha256:String}
fn hash<T:Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(v).expect("serialize kernel evidence"))}
impl TechDrawSnapshot{
    fn new(projection:KernelProjection)->Self{Self{sha256:hash(&projection),projection}}
    pub(super) fn verified(&self,e:&EngineeringEntity,rev:u32,s:&Sheet)->Result<(),String>{
        let p=&self.projection;if self.sha256!=hash(p)||p.schema!=1||p.operation!="techdraw"||p.units!="mm"||p.source_uuid!=e.id||p.source_sha256!=eng_bundle::model_geometry_sha256(e)||p.source_revision!=rev||p.request_id.is_nil()||p.backend_version.len()>64||p.occt_version.len()>64||p.backend_version.is_empty()||p.occt_version.is_empty(){return Err("TechDraw来源或快照校验失效；请重新计算，不自动使用旧图线".into());}
        let ev=eng_interop::validate_solid_export(std::slice::from_ref(e))?;let expected=ev[0].net_volume_m3.to_string().parse::<f64>().map_err(|_|"实体体积依据无效")?*1e9;
        if !p.volume_mm3.is_finite()||p.volume_mm3<=0.||(p.volume_mm3-expected).abs()>1000_f64.max(expected*1e-6)||p.views.is_empty()||p.views.len()>7||p.views.iter().any(|v|!v.valid()){return Err("TechDraw实体或投影数据未通过独立范围校验".into());}
        for v in &p.views{v.geometry_check(e)?;}
        let mut keys=std::collections::BTreeSet::new();if p.views.iter().any(|v|!keys.insert(v.view)){return Err("TechDraw视图重复".into());}
        if !s.views_inserted||s.extra==View::Detail||s.local{return Err("TechDraw本批仅支持单构件正投影及轴向真实剖切".into());}
        if ![View::Top,View::Front,View::Right,View::Bottom,View::Back,View::Left].iter().all(|v|keys.contains(v)){return Err("TechDraw缺少真实正投影结果".into());}
        if s.extra.section(){let coordinate=if s.extra==View::Section{Some(s.level as f64)}else{s.vertical_level.map(|x|x as f64)};if !p.views.iter().any(|v|v.view==s.extra&&v.coordinate_mm==coordinate){return Err("TechDraw剖切位置已变化；须重新计算实际剖面".into());}}
        Ok(())
    }
    pub(super) fn view(&self,v:View)->Option<&KernelView>{self.projection.views.iter().find(|p|p.view==v)}
    pub(super) fn label(&self)->String{format!("FreeCAD {} / OCCT {} · TechDraw HLR",self.projection.backend_version,self.projection.occt_version)}
    pub(super) fn evidence(&self,v:View)->Option<serde_json::Value>{let geom=self.view(v)?;let ev=serde_json::json!({"source_uuid":self.projection.source_uuid,"source_sha256":self.projection.source_sha256,"model_revision":self.projection.source_revision,"backend":self.label(),"snapshot_sha256":self.sha256,"view":v,"section_area_mm2":geom.section_area_mm2,"raw_groups":geom.raw_groups,"visible_count":geom.visible.len(),"hidden_count":geom.hidden.len(),"analytic_circles":geom.visible.iter().filter(|e|e.kind=="circle").count(),"analytic_arcs":geom.visible.iter().filter(|e|e.kind=="arc").count(),"sampled_curves":geom.visible.iter().chain(&geom.hidden).filter(|e|e.kind=="sampled").count(),"basis":"individual verified solid; includes hard/smooth/apparent-outline HLR groups; seam/iso excluded; coincident geometric curves and linear intervals suppressed; samples requested chord deflection 0.01 mm; no cross-entity occlusion"});Some(ev)}
}
#[derive(Clone,Debug,PartialEq)]
struct Runtime{python:String,module_dir:String}
impl Runtime{fn default_local()->Self{
    let python=std::env::var("ENGOS_FREECAD_PYTHON").ok().unwrap_or_else(||if cfg!(target_os="linux"){"/usr/bin/python3".into()}else{String::new()});let module_dir=std::env::var("ENGOS_FREECAD_MODULE_DIR").ok().unwrap_or_else(||if cfg!(target_os="linux"){"/usr/lib/freecad-python3/lib".into()}else{String::new()});Self{python,module_dir}
}}
struct LocalJob{task:Option<JoinHandle<Result<TechDrawSnapshot,String>>>,cancel:Arc<AtomicBool>}
impl Drop for LocalJob{fn drop(&mut self){self.cancel.store(true,Ordering::Relaxed);}}
struct TempJob(PathBuf);impl Drop for TempJob{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
fn run(runtime:Runtime,req:serde_json::Value,cancel:Arc<AtomicBool>)->Result<TechDrawSnapshot,String>{
    let python=Path::new(&runtime.python);let modules=Path::new(&runtime.module_dir);if !python.is_absolute()||!python.is_file()||!modules.is_absolute()||!modules.is_dir(){return Err("TechDraw需要可用本机FreeCAD Python及模块绝对路径；未生成替代图线".into());}
    let tmp=TempJob(std::env::temp_dir().join(format!("engos-techdraw-{}",Uuid::new_v4())));std::fs::create_dir(&tmp.0).map_err(|e|e.to_string())?;
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&tmp.0,std::fs::Permissions::from_mode(0o700)).map_err(|e|e.to_string())?;}
    let worker=tmp.0.join("worker.py");let input=tmp.0.join("request.json");let output=tmp.0.join("result.json");let errfile=tmp.0.join("stderr.txt");let stdout=tmp.0.join("stdout.txt");let raw=serde_json::to_vec(&req).map_err(|e|e.to_string())?;if raw.len()>8*1024*1024{return Err("TechDraw输入超过8MiB".into());}
    std::fs::write(&worker,WORKER).map_err(|e|e.to_string())?;std::fs::write(&input,raw).map_err(|e|e.to_string())?;
    let mut cmd=Command::new(python);cmd.arg("-I").arg(&worker).arg(&input).arg(&output).arg(modules).current_dir(&tmp.0).stdin(Stdio::null()).stdout(Stdio::from(std::fs::File::create(&stdout).map_err(|e|e.to_string())?)).stderr(Stdio::from(std::fs::File::create(&errfile).map_err(|e|e.to_string())?));
    if cfg!(target_os="linux"){let mut paths=vec![modules.to_path_buf()];if let Some(value)=std::env::var_os("LD_LIBRARY_PATH"){paths.extend(std::env::split_paths(&value));}cmd.env("LD_LIBRARY_PATH",std::env::join_paths(paths).map_err(|e|e.to_string())?);}
    #[cfg(windows)]{use std::os::windows::process::CommandExt;cmd.creation_flags(0x08000000);}
    let mut child=cmd.spawn().map_err(|e|format!("TechDraw本机进程不可用：{e}"))?;let start=Instant::now();let status=loop{
        let over=[&output,&errfile,&stdout].iter().any(|p|std::fs::metadata(p).is_ok_and(|m|m.len()>MAX_RESULT));if cancel.load(Ordering::Relaxed)||start.elapsed()>Duration::from_secs(30)||over{let _=child.kill();let _=child.wait();return Err("TechDraw已取消、超时或输出超过限制；原工作图不变".into());}
        match child.try_wait(){Ok(Some(s))=>break s,Ok(None)=>thread::sleep(Duration::from_millis(30)),Err(e)=>{let _=child.kill();let _=child.wait();return Err(e.to_string());}}
    };
    if !status.success(){let errmsg=std::fs::read_to_string(&errfile).unwrap_or_default();let msg=errmsg.lines().last().unwrap_or("FreeCAD TechDraw returned nonzero exit");return Err(format!("TechDraw计算失败：{}",short(msg,220)));}
    if std::fs::metadata(&output).map_err(|_|"TechDraw未生成实际结果")?.len()>MAX_RESULT{return Err("TechDraw输出超过限制".into());}
    let p:KernelProjection=serde_json::from_slice(&std::fs::read(&output).map_err(|e|e.to_string())?).map_err(|_|"TechDraw结果协议无效")?;
    for (key,value) in [("request_id",serde_json::json!(p.request_id)),("source_uuid",serde_json::json!(p.source_uuid)),("source_sha256",serde_json::json!(p.source_sha256)),("source_revision",serde_json::json!(p.source_revision))]{if req[key]!=value{return Err("TechDraw响应来源身份不匹配".into());}}
    Ok(TechDrawSnapshot::new(p))
}
fn request(e:&EngineeringEntity,rev:u32,section:View,coord:f32)->Result<serde_json::Value,String>{
    let ev=eng_interop::validate_solid_export(std::slice::from_ref(e))?;let mut geometry=crate::exchange::serialize(e)?;let o=geometry.as_object_mut().ok_or("构件输入无效")?;for k in ["name","kind","pbs","cbs"]{o.remove(k);}
    let volume=ev[0].net_volume_m3.to_string().parse::<f64>().map_err(|_|"构件实际体积依据无效")?*1e9;o.insert("expected_volume_mm3".into(),serde_json::json!(volume));
    let mut views=vec![View::Top,View::Front,View::Right,View::Left,View::Back,View::Bottom].into_iter().map(|view|serde_json::json!({"view":view})).collect::<Vec<_>>();if section.section(){if !coord.is_finite(){return Err("剖切坐标无效".into());}views.push(serde_json::json!({"view":section,"coordinate_mm":coord}));}
    Ok(serde_json::json!({"schema":1,"operation":"techdraw","units":"mm","request_id":Uuid::new_v4(),"source_uuid":e.id,"source_sha256":eng_bundle::model_geometry_sha256(e),"source_revision":rev,"geometry":geometry,"views":views}))
}
pub(super) struct TechDrawDraft{source:String,original:Sheet,runtime:Runtime,section:View,coordinate:f32,hidden:bool,job:Option<LocalJob>,preview:Option<Sheet>,error:Option<String>}
impl Drawing{
    pub(super) fn techdraw_preview(&self,doc:&ProjectDocument,hidden:&HashSet<Uuid>,limit:usize)->Option<Scene>{let d=self.techdraw_draft.as_ref()?;if self.sheet!=d.original||self.issue_source(doc,hidden,limit)!=d.source{return None;}d.preview.as_ref().map(|s|Scene::build(s,&self.list(doc,hidden,limit),&doc.project_code,doc.revision))}
}
impl EngCraftDesktopApp{
    pub(super) fn begin_techdraw(&mut self){
        if self.drawing.has_pending_edit()||self.proposal_has_pending(){self.notify("请先完成或取消图纸候选；原候选保留",true);return;}
        if self.drawing.issue_error.is_some(){self.notify("发图档案完整性异常，禁止覆盖原档案",true);return;}
        let list=self.drawing.list(&self.doc,&self.hidden_ids,self.rollback_limit);if list.len()!=1{self.notify("TechDraw本批请选择且仅选择一个已核真实构件；不声称跨构件遮挡求解",true);return;}
        let e=list[0];let coordinate=if self.drawing.sheet.extra==View::Section{self.drawing.sheet.level}else if self.drawing.sheet.extra.vertical_section(){self.drawing.sheet.vertical_level.unwrap_or(0.)}else{mm(e.origin.z)+mm(e.dims.height)*0.5};
        let section=if self.drawing.sheet.extra.section(){self.drawing.sheet.extra}else{View::Blank};let hidden=self.drawing.sheet.hidden;
        self.sheet_edit(0,Tool::Select);self.drawing.techdraw_draft=Some(TechDrawDraft{source:self.drawing.issue_source(&self.doc,&self.hidden_ids,self.rollback_limit),original:self.drawing.sheet.clone(),runtime:Runtime::default_local(),section,coordinate,hidden,job:None,preview:None,error:None});
    }
    fn techdraw_candidate(&self,d:&TechDrawDraft,p:TechDrawSnapshot)->Result<Sheet,String>{
        let list=self.drawing.list(&self.doc,&self.hidden_ids,self.rollback_limit);if self.drawing.sheet!=d.original||self.drawing.issue_source(&self.doc,&self.hidden_ids,self.rollback_limit)!=d.source||list.len()!=1{return Err("TechDraw候选来源变化；原图不变，请取消重试".into());}
        let e=list[0];let mut s=d.original.clone();s.views_inserted=true;s.scope=Some(e.id);s.extra=d.section;s.hidden=d.hidden;s.local=false;s.section_basis=None;s.vertical_basis=None;s.vertical_level=None;
        if d.section==View::Section{s.level=d.coordinate;s.section_basis=Some(SectionBasis{model_revision:self.doc.revision,world_z_mm:d.coordinate,sources:source_basis(&list)});}else if d.section.vertical_section(){s.vertical_level=Some(d.coordinate);s.vertical_basis=Some(VerticalSectionBasis{view:d.section,model_revision:self.doc.revision,world_coordinate_mm:d.coordinate,sources:source_basis(&list)});}
        s.techdraw=Some(p);s.techdraw.as_ref().unwrap().verified(e,self.doc.revision,&s)?;
        // Old annotation binding belongs to the old projection. Do not silently
        // replace it; user must review/reselect on the actual new projection.
        let sc=Scene::build(&s,&list,&self.doc.project_code,self.doc.revision);if !sc.geometry_issues.is_empty()||sc.hits.is_empty()||sc.cropped{return Err("TechDraw真实图线不能完整放入图框；调整范围/比例后重试".into());}
        Ok(s)
    }
    fn confirm_techdraw(&mut self)->Result<(),String>{let d=self.drawing.techdraw_draft.as_ref().ok_or("没有待确认的TechDraw候选")?;let p=d.preview.as_ref().and_then(|s|s.techdraw.clone()).ok_or("请先实际计算TechDraw候选")?;let s=self.techdraw_candidate(d,p)?;if d.preview.as_ref()!=Some(&s){return Err("TechDraw参数变化；请重新计算".into());}let old=self.drawing.sheet.clone();self.drawing.sheet=s;self.drawing.techdraw_draft=None;self.drawing.save_change(old,&mut self.doc);self.drawing.message="已确认真实TechDraw图线；旧关联须复核，原冻结版不变".into();Ok(())}
    pub(super) fn techdraw_panel(&mut self,ui:&mut Ui){
        let current_source=self.drawing.issue_source(&self.doc,&self.hidden_ids,self.rollback_limit);let current=self.drawing.techdraw_draft.as_ref().is_some_and(|d|d.source==current_source&&d.original==self.drawing.sheet);let mut finished=None;
        if let Some(d)=self.drawing.techdraw_draft.as_mut(){if d.job.as_ref().and_then(|j|j.task.as_ref()).is_some_and(|t|t.is_finished()){let mut j=d.job.take().unwrap();finished=Some(j.task.take().unwrap().join().unwrap_or_else(|_|Err("TechDraw任务异常".into())));}}
        if let Some(result)=finished{let result=result.and_then(|p|self.techdraw_candidate(self.drawing.techdraw_draft.as_ref().unwrap(),p));let d=self.drawing.techdraw_draft.as_mut().unwrap();match result{Ok(s)=>{d.preview=Some(s);d.error=None;},Err(e)=>{d.preview=None;d.error=Some(e);}}}
        let Some(d)=self.drawing.techdraw_draft.as_mut()else{return;};ui.strong(crate::localize::tr(ui.ctx(),"FreeCAD TechDraw真实投影"));ui.small(crate::localize::tr(ui.ctx(),"本机可选FreeCAD运行时，单一真实构件；不使用网络或自动安装。"));if !current{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"TechDraw候选来源变化；原图不变，请取消重试"));}
        let busy=d.job.is_some();let before=(d.runtime.clone(),d.section,d.coordinate,d.hidden);ui.add_enabled_ui(!busy,|ui|{ui.label("Python");ui.text_edit_singleline(&mut d.runtime.python);ui.label(crate::localize::tr(ui.ctx(),"FreeCAD模块目录"));ui.text_edit_singleline(&mut d.runtime.module_dir);
            ui.label(crate::localize::tr(ui.ctx(),"剖切位置"));for (v,label) in [(View::Blank,"不插入剖面"),(View::Section,"世界Z水平剖面"),(View::SectionX,"世界X竖向剖面"),(View::SectionY,"世界Y竖向剖面")]{ui.selectable_value(&mut d.section,v,crate::localize::tr(ui.ctx(),label));}
            if d.section.section(){ui.add(egui::DragValue::new(&mut d.coordinate).speed(1.).suffix(" mm"));}ui.checkbox(&mut d.hidden,crate::localize::tr(ui.ctx(),"显示TechDraw隐藏线"));});
        if before!=(d.runtime.clone(),d.section,d.coordinate,d.hidden){d.preview=None;d.error=None;}
        if busy{ui.spinner();ui.label(crate::localize::tr(ui.ctx(),"正在运行本机TechDraw"));ui.ctx().request_repaint_after(Duration::from_millis(50));}
        if let Some(err)=&d.error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),err));}if let Some(p)=d.preview.as_ref().and_then(|s|s.techdraw.as_ref()){ui.colored_label(SW_BLUE,p.label());ui.small(crate::localize::tr(ui.ctx(),"实际图线候选；确认前工作图不变"));}
        let start=crate::icons::action_button(ui,SwIcon::ProbeSensor,"计算TechDraw候选",!busy&&current,false).clicked();let confirm=crate::icons::action_button(ui,SwIcon::CheckOk,"确认TechDraw候选",!busy&&current&&d.preview.is_some(),false).clicked();let cancel=crate::icons::action_button(ui,SwIcon::ClearX,"取消TechDraw候选",true,false).clicked();
        if cancel{self.drawing.cancel_tool();return;}
        if start{let d=self.drawing.techdraw_draft.as_ref().unwrap();let list=self.drawing.list(&self.doc,&self.hidden_ids,self.rollback_limit);let req=list.first().ok_or("没有实际构件".into()).and_then(|e|request(e,self.doc.revision,d.section,d.coordinate));let d=self.drawing.techdraw_draft.as_mut().unwrap();match req{Ok(req)=>{let r=d.runtime.clone();let cancel=Arc::new(AtomicBool::new(false));let c=cancel.clone();d.job=Some(LocalJob{task:Some(thread::spawn(move||run(r,req,c))),cancel});d.preview=None;d.error=None;},Err(e)=>d.error=Some(e)}}
        if confirm{if let Err(e)=self.confirm_techdraw(){self.drawing.techdraw_draft.as_mut().unwrap().error=Some(e);}}
    }
}
fn arc_shape(center:Pos2,r:f32,p:&[Pos2])->Option<(f32,f32)>{if p.len()!=3||r<=0.{return None;}let a=(p[0]-center).angle();let m=(p[1]-center).angle();let b=(p[2]-center).angle();let tau=std::f32::consts::TAU;let positive=(b-a).rem_euclid(tau);let sweep=if (m-a).rem_euclid(tau)<=positive{positive}else{positive-tau};(sweep.abs()>0.00001).then_some((a,sweep))}
impl Scene{
    pub(super) fn techdraw_part(&mut self,frame:FrameView,e:&EngineeringEntity,td:&TechDrawSnapshot,s:&Sheet){
        let v=frame.kind;let win=frame.window;let Some(result)=td.view(v)else{self.geometry_issues.push("TechDraw缺少当前视图真实结果".into());return;};let before=self.items.len();let mut hit_lines=vec![];let mut points=vec![];
        if v.section(){let paths=result.hatch_loops.iter().map(|r|r.iter().map(|p|frame.paper(KernelEdge::point(*p))).collect::<Vec<_>>()).collect::<Vec<_>>();self.hatch(win,&paths);}
        for (hidden,rows) in [(false,&result.visible),(true,&result.hidden)]{if hidden&&!s.hidden{continue;}let layer=if hidden{HIDDEN}else if v.section(){CUT}else{PEN};
            for row in rows{let pts=row.points.iter().map(|p|frame.paper(KernelEdge::point(*p))).collect::<Vec<_>>();
                let mut line_path=pts.clone();if row.kind=="circle"||row.kind=="arc"{let c=frame.paper(KernelEdge::point(row.center.unwrap()));let r=row.radius.unwrap()as f32*frame.k;let (start,sweep)=if row.kind=="arc"{let Some(x)=arc_shape(c,r,&pts)else{self.geometry_issues.push("TechDraw圆弧参数异常".into());return;};x}else{(0.,std::f32::consts::TAU)};
                    // Full circle bounds are conservative for partial arcs. Do
                    // not publish a clipped analytic curve with altered geometry.
                    if !win.contains_rect(Rect::from_center_size(c,vec2(2.*r,2.*r))){self.cropped=true;continue;}
                    let n=((sweep.abs()*r/0.8).ceil()as usize).clamp(24,1024);line_path=(0..=n).map(|i|{let a=start+sweep*i as f32/n as f32;c+vec2(a.cos(),a.sin())*r}).collect();
                    if !hidden{if row.kind=="circle"{self.circle(layer,c,r);}else{self.items.push(Item{layer,ink:Ink::Arc(c,r,start,sweep)});}}
                }
                let mut dash_position=0.0_f32;
                for pair in line_path.windows(2){if !win.contains(pair[0])||!win.contains(pair[1]){self.cropped=true;continue;}if pair[0]==pair[1]{continue;}
                    if hidden{let a=pair[0];let b=pair[1];let n=a.distance(b);let u=(b-a)/n;let mut t=0.;while t<n{let phase=dash_position.rem_euclid(3.4);let piece=(if phase<2.2{2.2-phase}else{3.4-phase}).min(n-t);if piece<1e-5{dash_position+=1e-4;continue;}if phase<2.2{self.line(layer,a+u*t,a+u*(t+piece));}t+=piece;dash_position+=piece;}}else{if !matches!(row.kind.as_str(),"circle"|"arc"){self.line(layer,pair[0],pair[1]);}hit_lines.push([pair[0],pair[1]]);}
                }
                if !hidden{points.extend(row.exact_vertices.iter().copied());}
            }
        }
        if hit_lines.is_empty()||self.items.len()==before{return;}
        // Per-view digest excludes paper placement and hidden toggle. Any
        // geometry/backend result change invalidates prior bound vertices.
        let projection_sha=hash(&(td.projection.source_sha256.clone(),&td.projection.backend_version,&td.projection.occt_version,result));
        let exact=ExactHit::from_techdraw(e,frame,s,&points,projection_sha);self.hits.push(Hit{view:v,id:e.id,box_mm:bounds(e,v),lines:hit_lines,exact});
        self.evidence.push(PaperEvidence{source_uuid:e.id,source_sha256:eng_bundle::model_geometry_sha256(e),model_revision:self.source_revision,view:format!("{v:?}"),basis:td.label(),world_z_mm:(v==View::Section).then_some(s.level),world_x_mm:if v==View::SectionX{s.vertical_level}else{None},world_y_mm:if v==View::SectionY{s.vertical_level}else{None},uncropped_section_area_mm2:result.section_area_mm2,paper_scale_denominator:1./frame.k,paper_window_mm:[win.min.x,win.min.y,win.max.x,win.max.y],paper_center_mm:frame.window.center().into(),projected_center_world_mm:frame.mid.into(),local_crop:false});
        if let Some(mut evidence)=td.evidence(v){evidence["hidden_displayed"]=serde_json::json!(s.hidden);self.techdraw_evidence.push(evidence);}
        self.text(TEXT,pos2(win.center().x,win.top()+3.),2.1,"TechDraw · HLR");
    }
}
#[cfg(test)]
mod tests{
use super::*;
use crate::compact_ui_tests::{full_click,capture_context};
fn fixture(pipe:bool)->EngCraftDesktopApp{let mut a=EngCraftDesktopApp::blank();let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::from_u128(if pipe{122}else{121});e.name=if pipe{"Verified X-axis annular pipe".into()}else{"Verified slab through opening".into()};e.origin=FixedPoint3D::from_mm(1000,2000,300);e.dims=if pipe{ExactDimension3D::from_mm(2000,200,200)}else{ExactDimension3D::from_mm(4000,2500,1000)};e.category=if pipe{EntityCategory::MepPipe}else{EntityCategory::BimSlab};e.cylinder=pipe.then_some(eng_core::ExactCylinder{outer_diameter:FixedLength::from_mm(200),wall_thickness:FixedLength::from_mm(10),length:FixedLength::from_mm(2000)});e.openings=if pipe{vec![]}else{vec![eng_core::ExactOpening{id:"opening-through".into(),label:"Through slab".into(),orientation:Some(eng_core::OpeningOrientation::SlabXyThroughZ),width:FixedLength::from_mm(1000),height:FixedLength::from_mm(500),offset_x:FixedLength::from_mm(1250),sill_height:FixedLength::from_mm(750)}]};e.property_overrides.clear();e.param_bindings=Default::default();e.locked_by=None;a.doc.entities=vec![e];a.recompute_all();a.switch_module(ModuleId::Drawing2D);a}
fn current(a:&EngCraftDesktopApp)->Scene{a.drawing.scene(&a.doc,&a.hidden_ids,a.rollback_limit)}
fn wait(a:&mut EngCraftDesktopApp,ctx:&egui::Context,label:&str){let deadline=Instant::now()+Duration::from_secs(40);while a.drawing.techdraw_draft.as_ref().and_then(|d|d.job.as_ref()).and_then(|j|j.task.as_ref()).is_some_and(|t|!t.is_finished()) {assert!(Instant::now()<deadline);thread::sleep(Duration::from_millis(25));}capture_context(a,ctx,label);assert!(a.drawing.techdraw_draft.as_ref().unwrap().job.is_none());}
fn begin(a:&mut EngCraftDesktopApp,ctx:&egui::Context,section:&str,coordinate:f32){full_click(a,ctx,"FreeCAD TechDraw真实投影");assert!(a.drawing.techdraw_draft.is_some());full_click(a,ctx,section);a.drawing.techdraw_draft.as_mut().unwrap().coordinate=coordinate;full_click(a,ctx,"计算TechDraw候选");}
fn paper_pick(a:&mut EngCraftDesktopApp,paper:Pos2){let ctx=egui::Context::default();install_solidworks_theme(&ctx);let run=|a:&mut EngCraftDesktopApp,events|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(Pos2::ZERO,vec2(1100.,900.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.drawing_canvas(ui));});let _=run(a,vec![]);let out=run(a,vec![]);let page=out.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Rect(r) if r.fill==Color32::WHITE&&(r.rect.width()/r.rect.height()-420./297.).abs()<0.01=>Some(r.rect),_=>None}).max_by(|a,b|a.area().total_cmp(&b.area())).expect("actual drawing page");let pos=page.min+paper.to_vec2()*(page.width()/420.);let _=run(a,vec![egui::Event::PointerMoved(pos)]);for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}}
#[test]
fn r18l_missing_runtime_no_fake_output_and_no_mutation(){let mut a=fixture(false);let ctx=egui::Context::default();install_solidworks_theme(&ctx);let initial=a.doc.drawing.clone();assert!(a.drawing.is_blank_sheet());full_click(&mut a,&ctx,"FreeCAD TechDraw真实投影");a.drawing.techdraw_draft.as_mut().unwrap().runtime.python="/not-installed/engos-freecad/python".into();full_click(&mut a,&ctx,"计算TechDraw候选");wait(&mut a,&ctx,"R18L_zh_missing_runtime");let d=a.drawing.techdraw_draft.as_ref().unwrap();assert!(d.preview.is_none()&&d.error.as_ref().unwrap().contains("本机FreeCAD"));assert_eq!(a.doc.drawing,initial);full_click(&mut a,&ctx,"取消TechDraw候选");assert!(a.drawing.is_blank_sheet());assert!(a.drawing.sheet.techdraw.is_none());}
#[test]
#[ignore="requires actual locally installed FreeCAD/OCCT and Noto CJK runtime"]
fn r18l_actual_techdraw_slab_hidden_section_anchor_and_frozen_pdf(){
 let mut a=fixture(false);let ctx=egui::Context::default();install_solidworks_theme(&ctx);assert!(a.drawing.is_blank_sheet());let old=a.drawing.sheet.clone();a.drawing.sheet.number="TD-001".into();a.drawing.sheet.title="TechDraw实际板体".into();a.drawing.sheet.author="Reviewer".into();a.drawing.sheet.scale=50.;a.drawing.save_change(old,&mut a.doc);let prior=a.doc.drawing.clone();let orig_model=a.doc.entities.clone();
 begin(&mut a,&ctx,"世界Z水平剖面",5000.);wait(&mut a,&ctx,"R18L_zh_invalid_section");assert!(a.drawing.techdraw_draft.as_ref().unwrap().preview.is_none());assert_eq!(a.doc.drawing,prior);full_click(&mut a,&ctx,"取消TechDraw候选");
 begin(&mut a,&ctx,"世界Z水平剖面",800.);full_click(&mut a,&ctx,"取消TechDraw候选");assert_eq!(a.doc.drawing,prior);
 begin(&mut a,&ctx,"世界Z水平剖面",800.);wait(&mut a,&ctx,"R18L_zh_actual_preview");let d=a.drawing.techdraw_draft.as_ref().unwrap();assert!(d.preview.is_some(),"{:?}",d.error);assert_eq!(a.doc.drawing,prior);let td=d.preview.as_ref().unwrap().techdraw.as_ref().unwrap();let front=td.view(View::Front).unwrap();assert_eq!(front.visible.len(),4);assert_eq!(front.hidden.len(),2);let top=td.view(View::Top).unwrap();assert_eq!(top.visible.len(),8);assert_eq!(top.hidden.len(),0);let section=td.view(View::Section).unwrap();assert!((section.section_area_mm2.unwrap()-9_500_000.).abs()<0.01);assert_eq!(section.hatch_loops.len(),2);assert!((td.projection.volume_mm3-9_500_000_000.).abs()<0.1);full_click(&mut a,&ctx,"取消TechDraw候选");assert_eq!(a.doc.drawing,prior);
 begin(&mut a,&ctx,"世界Z水平剖面",800.);wait(&mut a,&ctx,"R18L_zh_actual_preview");full_click(&mut a,&ctx,"确认TechDraw候选");assert!(a.drawing.sheet.techdraw.is_some());assert_eq!(a.doc.entities,orig_model);assert!(a.sheet_issues().is_empty(),"{:?}",a.sheet_issues());let sc=current(&a);assert!(sc.items.iter().any(|i|i.layer==HIDDEN));assert!(sc.items.iter().any(|i|i.layer==HATCH));assert!(sc.svg().contains("engos-techdraw-source"));capture_context(&mut a,&ctx,"R18L_zh_actual_hlr_section");a.drawing.group=0;full_click(&mut a,&ctx,"显示TechDraw隐藏线");assert!(!a.drawing.sheet.hidden&&!current(&a).items.iter().any(|i|i.layer==HIDDEN));full_click(&mut a,&ctx,"显示TechDraw隐藏线");assert!(a.drawing.sheet.hidden&&current(&a).items.iter().any(|i|i.layer==HIDDEN));
 let f=sc.frame(View::Top).unwrap();let tip=f.paper(pos2(1000.,-4500.));a.drawing.note="Actual source corner".into();full_click(&mut a,&ctx,"关联引线");paper_pick(&mut a,tip);assert_eq!(a.drawing.anchors.len(),1,"{}",a.drawing.message);paper_pick(&mut a,tip+vec2(35.,-12.));assert_eq!(a.drawing.sheet.marks.len(),1,"{}",a.drawing.message);let m=a.drawing.sheet.marks[0].clone();assert!(!current(&a).stale_mark(&m));capture_context(&mut a,&ctx,"R18L_zh_actual_linked_vertex");
 a.drawing.group=4;a.drawing.issue_purpose="TechDraw test issue".into();full_click(&mut a,&ctx,"冻结时同时保存原始PDF");full_click(&mut a,&ctx,"预览发图快照");assert!(a.drawing.issue_preview.is_some(),"{}",a.drawing.message);full_click(&mut a,&ctx,"确认冻结快照");let frozen=a.drawing.issue_book.records[0].clone();assert!(frozen.svg.contains("engos-techdraw-source"));assert!(frozen.dxf.contains("ENGOS_TECHDRAW_SOURCE"));let pdf=frozen.pdf.as_ref().unwrap().bytes().unwrap();
 let pack=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,doc)=unpack_ecp_bundle(&pack).unwrap();let mut reopened=EngCraftDesktopApp::blank();reopened.replace_document(doc);assert_eq!(reopened.drawing.sheet.techdraw,a.drawing.sheet.techdraw);assert_eq!(reopened.drawing.issue_book.records[0],frozen);assert_eq!(reopened.drawing.sheet.marks[0],m);
 if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let d=PathBuf::from(dir);std::fs::write(d.join("R18L_slab.svg"),&frozen.svg).unwrap();std::fs::write(d.join("R18L_slab.dxf"),&frozen.dxf).unwrap();std::fs::write(d.join("R18L_slab.pdf"),pdf).unwrap();std::fs::write(d.join("R18L_slab.ecp"),pack).unwrap();}
 a.doc.entities[0].dims=ExactDimension3D::from_mm(4500,2500,1000);a.recompute_all();assert!(!a.sheet_issues().is_empty());let stale=current(&a);assert!(stale.hits.is_empty()&&stale.techdraw_evidence.is_empty());a.drawing.group=4;full_click(&mut a,&ctx,"预览发图快照");assert!(a.drawing.issue_preview.is_none());capture_context(&mut a,&ctx,"R18L_zh_source_stale_refused");assert_eq!(a.drawing.issue_book.records[0],frozen);
 begin(&mut a,&ctx,"世界Z水平剖面",800.);wait(&mut a,&ctx,"R18L_zh_recompute");assert!(a.drawing.techdraw_draft.as_ref().unwrap().preview.is_some());full_click(&mut a,&ctx,"确认TechDraw候选");assert!(current(&a).stale_mark(&m));assert_eq!(a.drawing.issue_book.records[0],frozen);a.drawing.group=2;a.drawing.selected=Some(0);full_click(&mut a,&ctx,"重新取点关联引线");let sc=current(&a);let f=sc.frame(View::Top).unwrap();let tip=f.paper(pos2(1000.,-4500.));paper_pick(&mut a,tip);paper_pick(&mut a,tip+vec2(35.,-12.));assert!(!current(&a).stale_mark(&a.drawing.sheet.marks[0]));assert_eq!(a.drawing.issue_book.records[0],frozen);a.ui_lang=UiLang::EnUs;let en=egui::Context::default();install_solidworks_theme(&en);capture_context(&mut a,&en,"R18L_en_recomputed");
 println!("Actual TechDraw 4m×2.5m×1m slab minus 1×.5m through hole: volume 9.5m³, Z section9.5m², top8 visible/0 hidden, front4 visible/2 hidden after coincident line exclusion; confirmed genuine source vertex, stale excluded, frozen PDFs/ECP and repick.");
}
#[test]
#[ignore="requires actual locally installed FreeCAD/OCCT and Noto CJK runtime"]
fn r18l_actual_techdraw_analytic_pipe_circles_and_vertical_section(){let mut a=fixture(true);let ctx=egui::Context::default();install_solidworks_theme(&ctx);let old=a.drawing.sheet.clone();a.drawing.sheet.number="TD-002".into();a.drawing.sheet.title="TechDraw真实管件".into();a.drawing.sheet.author="Reviewer".into();a.drawing.sheet.scale=25.;a.drawing.save_change(old,&mut a.doc);begin(&mut a,&ctx,"世界X竖向剖面",2000.);wait(&mut a,&ctx,"R18L_zh_circle_preview");assert!(a.drawing.techdraw_draft.as_ref().unwrap().preview.is_some(),"{:?}",a.drawing.techdraw_draft.as_ref().unwrap().error);full_click(&mut a,&ctx,"确认TechDraw候选");let td=a.drawing.sheet.techdraw.as_ref().unwrap();let section=td.view(View::SectionX).unwrap();assert!((section.section_area_mm2.unwrap()-std::f64::consts::PI*(10000.-8100.)).abs()<0.001);assert_eq!(section.visible.iter().filter(|e|e.kind=="circle").count(),2);assert_eq!(td.view(View::Right).unwrap().visible.iter().filter(|e|e.kind=="circle").count(),2);for v in [View::Top,View::Front]{let side=td.view(v).unwrap();assert_eq!(side.visible.iter().filter(|e|e.kind=="line"&&e.points.len()==2&&(e.points[0][0]-e.points[1][0]).abs()>1999.99).count(),2,"actual cylinder side silhouette must include two full longitudinal outline edges");assert_eq!(side.hidden.iter().filter(|e|e.kind=="line"&&e.points.len()==2&&(e.points[0][0]-e.points[1][0]).abs()>1999.99).count(),2,"actual concealed inner longitudinal edges");}let sc=current(&a);assert!(sc.items.iter().filter(|i|matches!(i.ink,Ink::Circle(_, _))&&(i.layer==PEN||i.layer==CUT)).count()>=4);assert!(!sc.cropped);assert!(a.sheet_issues().is_empty(),"{:?}",a.sheet_issues());capture_context(&mut a,&ctx,"R18L_zh_actual_analytic_pipe");if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let d=PathBuf::from(dir);std::fs::write(d.join("R18L_pipe.svg"),sc.svg()).unwrap();std::fs::write(d.join("R18L_pipe.dxf"),sc.dxf()).unwrap();let (pdf,_)=pdf::render_pdf(&[sc.svg()]).unwrap();std::fs::write(d.join("R18L_pipe.pdf"),pdf).unwrap();std::fs::write(d.join("R18L_pipe.ecp"),pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();}println!("Actual FreeCAD pipe X axis 200×180mm annulus, length2000, real two analytic circle end projection and section, section5969.026mm²; sampled HLR curve segments explicitly identified.");}
}
