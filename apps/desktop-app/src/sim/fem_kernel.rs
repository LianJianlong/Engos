//! Actual FreeCAD FemMesh and mechanical result objects, real optional
//! scikit-fem/SciPy 3D continuum solver, bounded axial-displacement screening.
//! Neither legacy analytical results nor a fabricated solver fallback are used.
use super::*;
use crate::kernel_runtime::Runtime;
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use std::{sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}},thread,time::Duration};
const WORKER:&str=include_str!("../../cad/fem_kernel.py");
// Preserve each solver binary64 value exactly across ECP JSON parse/reopen.
// External numeric JSON is accepted once; stored canonical decimal strings
// round-trip through Rust from_str without the generic JSON f64 parser drift.
fn is_zero(v:&f64)->bool{*v==0.}
mod exact_float {
    use serde::{Deserialize,Serialize,Serializer,Deserializer,de::Error};
    #[derive(Deserialize)]#[serde(untagged)]enum Either{Text(String),Number(f64)}
    fn val<E:Error>(x:Either)->Result<f64,E>{match x{Either::Text(s)=>s.parse::<f64>().map_err(E::custom),Either::Number(v)=>Ok(v)}}
    pub fn serialize<S:Serializer>(x:&f64,s:S)->Result<S::Ok,S::Error>{s.serialize_str(&x.to_string())}
    pub fn deserialize<'de,D:Deserializer<'de>>(d:D)->Result<f64,D::Error>{val(Either::deserialize(d)?)}
    pub mod triple{use super::*;pub fn serialize<S:Serializer>(x:&[f64;3],s:S)->Result<S::Ok,S::Error>{x.map(|v|v.to_string()).serialize(s)}pub fn deserialize<'de,D:Deserializer<'de>>(d:D)->Result<[f64;3],D::Error>{let [a,b,c]=<[Either;3]>::deserialize(d)?;Ok([val(a)?,val(b)?,val(c)?])}}
    pub mod numbers{use super::*;pub fn serialize<S:Serializer>(x:&Vec<f64>,s:S)->Result<S::Ok,S::Error>{x.iter().map(|v|v.to_string()).collect::<Vec<_>>().serialize(s)}pub fn deserialize<'de,D:Deserializer<'de>>(d:D)->Result<Vec<f64>,D::Error>{Vec::<Either>::deserialize(d)?.into_iter().map(val).collect()}}
    pub mod six{use super::*;pub fn serialize<S:Serializer>(x:&Vec<[f64;6]>,s:S)->Result<S::Ok,S::Error>{x.iter().map(|v|v.map(|n|n.to_string())).collect::<Vec<_>>().serialize(s)}pub fn deserialize<'de,D:Deserializer<'de>>(d:D)->Result<Vec<[f64;6]>,D::Error>{Vec::<[Either;6]>::deserialize(d)?.into_iter().map(|[a,b,c,e,f,g]|Ok([val(a)?,val(b)?,val(c)?,val(e)?,val(f)?,val(g)?])).collect()}}
    pub mod rows{use super::*;pub fn serialize<S:Serializer>(x:&Vec<[f64;3]>,s:S)->Result<S::Ok,S::Error>{x.iter().map(|p|p.map(|v|v.to_string())).collect::<Vec<_>>().serialize(s)}pub fn deserialize<'de,D:Deserializer<'de>>(d:D)->Result<Vec<[f64;3]>,D::Error>{Vec::<[Either;3]>::deserialize(d)?.into_iter().map(|[a,b,c]|Ok([val(a)?,val(b)?,val(c)?])).collect()}}
}
fn hash<T:Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).unwrap()).unwrap())}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
enum LoadBasis{#[default] Pressure,Force}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
struct FaceLoad{axis:usize,side:usize,fixed:bool,basis:LoadBasis,#[serde(with="exact_float")]value:f64}
impl Default for FaceLoad{fn default()->Self{Self{axis:0,side:0,fixed:true,basis:LoadBasis::Pressure,value:0.}}}
impl FaceLoad{
 fn conversion(&self,d:[f64;3],young:f64)->Result<(f64,f64,[f64;3]),String>{
  if self.axis>2||self.side>1||!self.fixed||!self.value.is_finite()||self.value==0.||self.value.abs()>1e12{return Err("Select a full fixed face and nonzero signed normal load; free support is singular / 须整面固定，非零有符号法向荷载；无约束体系奇异".into())}
  let area=(0..3).filter(|k|*k!=self.axis).map(|k|d[k]).product::<f64>();let pressure=if self.basis==LoadBasis::Force{self.value/area}else{self.value};
  if !area.is_finite()||area<=0.||!pressure.is_finite()||pressure.abs()>1e7||pressure==0.||pressure.abs()/young>=0.005{return Err("Invalid face load conversion or small-strain scope / 面荷载换算或小应变范围无效".into())}
  let mut vector=[0.;3];vector[self.axis]=if self.side==0{pressure}else{-pressure};Ok((area,pressure,vector))
 }
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
struct FaceEvidence{axis:usize,side:usize,#[serde(with="exact_float")]area_mm2:f64,#[serde(with="exact_float")]signed_pressure_mpa:f64,#[serde(with="exact_float::triple")]traction_vector_mpa:[f64;3],#[serde(with="exact_float::triple")]load_face_mean_mm:[f64;3]}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
struct Inputs{#[serde(with="exact_float")]young_mpa:f64,#[serde(with="exact_float")]poisson:f64,#[serde(with="exact_float")]traction_mpa:f64,#[serde(with="exact_float")]limit_mm:f64,#[serde(default,skip_serializing_if="is_zero",with="exact_float")]stress_limit_mpa:f64,mesh:[usize;3],material_basis:String,#[serde(default,skip_serializing_if="Option::is_none")]face:Option<FaceLoad>,#[serde(default,skip_serializing_if="String::is_empty")]case_name:String}
impl Default for Inputs{fn default()->Self{Self{young_mpa:0.,poisson:-1.,traction_mpa:0.,limit_mm:0.,stress_limit_mpa:0.,mesh:[10,2,2],material_basis:String::new(),face:None,case_name:String::new()}}}
impl Inputs{fn valid(&self)->bool{[self.young_mpa,self.limit_mm].iter().all(|v|v.is_finite()&&*v>0.&&*v<=1e7)&&self.stress_limit_mpa.is_finite()&&(0.0..=1e7).contains(&self.stress_limit_mpa)&&self.poisson.is_finite()&&(0.0..0.49).contains(&self.poisson)&&(if let Some(f)=&self.face{f.axis<=2&&f.side<=1&&f.fixed&&f.value.is_finite()&&f.value!=0.&&f.value.abs()<=1e12}else{self.traction_mpa.is_finite()&&self.traction_mpa>0.&&self.traction_mpa<=1e7&&self.traction_mpa/self.young_mpa<0.005})&&(2..=32).contains(&self.mesh[0])&&self.mesh[1..].iter().all(|v|(1..=8).contains(v))&&!self.material_basis.trim().is_empty()&&self.material_basis.len()<=500&&self.case_name.chars().count()<=80&&!self.case_name.chars().any(|c|c.is_control())}}
#[derive(Clone,Debug)]
struct Job{out:Arc<Mutex<Option<Result<Value,String>>>>,cancel:Arc<AtomicBool>}
#[derive(Clone,Debug)]
pub(super) struct Draft{source:Option<Uuid>,inputs:Inputs,runtime:Runtime,ext_dir:String,fem_dir:String,solver_dir:String,job:Option<Job>,preview:Option<Record>,error:Option<String>}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
struct ElementEvidence{
 #[serde(with="exact_float::six")]element_stress_mpa:Vec<[f64;6]>,
 #[serde(with="exact_float::numbers")]element_von_mises_mpa:Vec<f64>,
 #[serde(with="exact_float::numbers")]element_quality:Vec<f64>,
 #[serde(with="exact_float")]max_von_mises_mpa:f64,
 #[serde(with="exact_float")]min_quality:f64,
 #[serde(with="exact_float")]stress_limit_mpa:f64,
 passed:Option<bool>,
}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
struct ResultData{schema:u32,operation:String,units:String,request_id:Uuid,source_uuid:Uuid,source_sha256:String,source_revision:u32,freecad_version:String,solver_version:String,scipy_version:String,result_type:String,solver:String,#[serde(with="exact_float::rows")]nodes:Vec<[f64;3]>,tetrahedra:Vec<[usize;4]>,#[serde(with="exact_float::rows")]displacements_mm:Vec<[f64;3]>,fixed_node_ids:Vec<usize>,load_node_ids:Vec<usize>,#[serde(with="exact_float")]material_volume_mm3:f64,#[serde(with="exact_float::triple")]force_n:[f64;3],#[serde(with="exact_float::triple")]reaction_n:[f64;3],#[serde(with="exact_float")]free_residual_n:f64,#[serde(with="exact_float")]end_mean_x_mm:f64,#[serde(with="exact_float")]max_displacement_mm:f64,#[serde(with="exact_float")]displacement_limit_mm:f64,passed:bool,#[serde(default,skip_serializing_if="Option::is_none")]element_evidence:Option<ElementEvidence>,#[serde(default,skip_serializing_if="Option::is_none")]face_evidence:Option<FaceEvidence>}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
struct Record{id:Uuid,source_uuid:Uuid,source_sha256:String,source_revision:u32,source_name:String,#[serde(with="exact_float::triple")]source_origin_mm:[f64;3],material_id:Option<String>,#[serde(with="exact_float::triple")]dims_mm:[f64;3],input:Inputs,result:ResultData,result_sha256:String,created_at:chrono::DateTime<Utc>}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind")]
enum Event{Run{record:Record},Retired{record_id:Uuid,source_uuid:Uuid,reason:String,at:chrono::DateTime<Utc>},MeshReview{review:MeshReview}}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
struct MeshReview{id:Uuid,source_uuid:Uuid,case_key:String,source_sha256:String,coarse_id:Uuid,fine_id:Uuid,coarse_sha256:String,fine_sha256:String,coarse_mesh:[usize;3],fine_mesh:[usize;3],#[serde(with="exact_float")]tolerance_pct:f64,#[serde(with="exact_float")]displacement_delta_pct:f64,#[serde(with="exact_float")]stress_delta_pct:f64,passed:bool,created_at:chrono::DateTime<Utc>}
#[derive(Clone,Debug,Default)]
pub(super) struct MeshReviewState{coarse:Option<Uuid>,fine:Option<Uuid>,tolerance_pct:f64,candidate:Option<(MeshReview,String,u32)>,error:Option<String>}
fn key(r:&Record)->(Uuid,String){(r.source_uuid,r.input.case_name.trim().to_lowercase())}
fn mesh_metrics(a:&Record,b:&Record,tol:f64)->Result<(f64,f64,bool),String>{
 if !tol.is_finite()||tol<=0.||tol>100.||a.id==b.id||key(a)!=key(b)||a.source_sha256!=b.source_sha256||a.dims_mm!=b.dims_mm{return Err("Same source/case and positive explicit tolerance required / 须同源同工况及正的明确误差限值".into())}
 let mut ai=a.input.clone();let bi=b.input.clone();if (0..3).any(|k|bi.mesh[k]<=ai.mesh[k]){return Err("Fine mesh must refine all three axes / 细网格三轴均须细化".into())}ai.mesh=bi.mesh;ai.case_name=bi.case_name.clone();if ai!=bi{return Err("Both runs must use the same material, boundary, load and screening inputs / 两算例材料、边界、荷载和筛查输入须一致".into())}
 let av=a.result.element_evidence.as_ref().ok_or("Coarse element stress missing")?.max_von_mises_mpa;let bv=b.result.element_evidence.as_ref().ok_or("Fine element stress missing")?.max_von_mises_mpa;
 let au=a.result.max_displacement_mm;let bu=b.result.max_displacement_mm;if bu.abs()<1e-14||bv.abs()<1e-12{return Err("Fine result near zero; relative comparison not meaningful / 细网格结果接近零，不作相对差判断".into())}
 let du=(au-bu).abs()/bu.abs()*100.;let ds=(av-bv).abs()/bv.abs()*100.;if !du.is_finite()||!ds.is_finite(){return Err("Nonfinite mesh comparison".into())}Ok((du,ds,du<=tol&&ds<=tol))
}
impl MeshReview{
 fn create(a:&Record,b:&Record,tol:f64)->Result<Self,String>{let(du,ds,passed)=mesh_metrics(a,b,tol)?;Ok(Self{id:Uuid::new_v4(),source_uuid:b.source_uuid,case_key:key(b).1,source_sha256:b.source_sha256.clone(),coarse_id:a.id,fine_id:b.id,coarse_sha256:a.result_sha256.clone(),fine_sha256:b.result_sha256.clone(),coarse_mesh:a.input.mesh,fine_mesh:b.input.mesh,tolerance_pct:tol,displacement_delta_pct:du,stress_delta_pct:ds,passed,created_at:Utc::now()})}
 fn verify(&self,a:&Record,b:&Record)->Result<(),String>{let(du,ds,passed)=mesh_metrics(a,b,self.tolerance_pct)?;if self.id.is_nil()||self.source_uuid!=b.source_uuid||self.case_key!=key(b).1||self.source_sha256!=b.source_sha256||self.coarse_id!=a.id||self.fine_id!=b.id||self.coarse_sha256!=a.result_sha256||self.fine_sha256!=b.result_sha256||self.coarse_mesh!=a.input.mesh||self.fine_mesh!=b.input.mesh||!close(self.displacement_delta_pct,du,1e-9)||!close(self.stress_delta_pct,ds,1e-9)||self.passed!=passed{return Err("Mesh review evidence mismatch / 网格复核证据不一致".into())}Ok(())}
}
type CaseKey=(Uuid,String);
struct Ledger{current:std::collections::BTreeMap<CaseKey,Arc<Record>>,runs:std::collections::BTreeMap<Uuid,Arc<Record>>,reviews:std::collections::BTreeMap<CaseKey,MeshReview>}

fn dims(e:&EngineeringEntity)->Result<[f64;3],String>{
 if [ "cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|e.property_overrides.get(*k).is_some_and(|v|v=="true"))||e.is_reference_geometry(){return Err("模型几何来源待核".into());}
 let d=[e.dims.length,e.dims.width,e.dims.height].map(|v|v.as_nm()as f64/1e6);if d.iter().any(|v|!v.is_finite()||*v<0.01||*v>1e7){return Err("FEM实体尺寸无效".into());}
 if !eng_constraints::is_plain_solid_box(e){let ev=eng_bim::KernelBrepEvidence::from_entity(e)?.ok_or("FEM本批仅完整真实矩形实体")?;let v=d.iter().product::<f64>();if ev.operation!="part_extrude"||(ev.volume_mm3-v).abs()>1e-5_f64.max(v*1e-9){return Err("FEM本批不支持非完整矩形、圆管或有孔实体".into());}}
 Ok(d)
}
fn source(doc:&ProjectDocument,id:Uuid)->Result<(&EngineeringEntity,String,[f64;3]),String>{
 let e=doc.entities.iter().find(|e|e.id==id).ok_or("FEM对象不存在")?;let d=dims(e)?;let mat=e.property_id.as_ref().and_then(|id|doc.property_library.get(id));let h=hash(&(&e.id,eng_bundle::model_geometry_sha256(e),&e.property_id,mat));Ok((e,h,d))
}
fn material_inputs_ok(doc:&ProjectDocument,e:&EngineeringEntity,i:&Inputs)->Result<(),String>{if let Some(id)=&e.property_id{let m=doc.property_library.get(id).ok_or("FEM绑定材料库记录缺失")?;let e=m.physical.youngs_modulus_mpa.to_string().parse::<f64>().map_err(|_|"材料E无效")?;let nu=m.physical.poisson_ratio.to_string().parse::<f64>().map_err(|_|"材料泊松比无效")?;if e<=0.||!(0.0..0.49).contains(&nu)||!close(i.young_mpa,e,1e-8)||!close(i.poisson,nu,1e-10){return Err("FEM输入弹性参数与绑定材料库不一致；先采用及复核实际材料参数".into());}}Ok(())}
fn close(a:f64,b:f64,tol:f64)->bool{a.is_finite()&&b.is_finite()&&(a-b).abs()<=tol.max(b.abs()*1e-8)}
fn det(a:[f64;3],b:[f64;3],c:[f64;3])->f64{a[0]*(b[1]*c[2]-b[2]*c[1])-a[1]*(b[0]*c[2]-b[2]*c[0])+a[2]*(b[0]*c[1]-b[1]*c[0])}
fn sub(a:[f64;3],b:[f64;3])->[f64;3]{[a[0]-b[0],a[1]-b[1],a[2]-b[2]]}
fn dot(a:[f64;3],b:[f64;3])->f64{(0..3).map(|k|a[k]*b[k]).sum()}
fn cross(a:[f64;3],b:[f64;3])->[f64;3]{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn element_calc(p:[[f64;3];4],u:[[f64;3];4],young:f64,nu:f64)->Result<([f64;6],f64,f64),String>{
 let a=sub(p[1],p[0]);let b=sub(p[2],p[0]);let c=sub(p[3],p[0]);let determinant=det(a,b,c);if !determinant.is_finite()||determinant==0.{return Err("Degenerate stress tetrahedron".into());}
 let [g1,g2,g3]=[cross(b,c),cross(c,a),cross(a,b)].map(|v|v.map(|x|x/determinant));
 let g0=[0,1,2].map(|k|-(g1[k]+g2[k]+g3[k]));let g=[g0,g1,g2,g3];
 let grad:[[_;3];3]=[0,1,2].map(|i|[0,1,2].map(|j|(0..4).map(|n|u[n][i]*g[n][j]).sum::<f64>()));
 let mu=young/(2.*(1.+nu));let lam=young*nu/((1.+nu)*(1.-2.*nu));let trace=grad[0][0]+grad[1][1]+grad[2][2];
 let s=[2.*mu*grad[0][0]+lam*trace,2.*mu*grad[1][1]+lam*trace,2.*mu*grad[2][2]+lam*trace,mu*(grad[0][1]+grad[1][0]),mu*(grad[1][2]+grad[2][1]),mu*(grad[2][0]+grad[0][2])];
 let vm=(0.5*((s[0]-s[1]).powi(2)+(s[1]-s[2]).powi(2)+(s[2]-s[0]).powi(2))+3.*(s[3].powi(2)+s[4].powi(2)+s[5].powi(2))).sqrt();
 let mut edges=0.;for x in 0..4{for y in x+1..4{let v=sub(p[x],p[y]);edges+=dot(v,v);}}
 let q=12.*(determinant.abs()/2.).powf(2./3.)/edges;if !vm.is_finite()||s.iter().any(|v|!v.is_finite())||!q.is_finite()||q<=0.||q>1.+1e-10{return Err("Invalid stress or shape quality".into());}Ok((s,vm,q))
}
impl Record{
 fn verify(&self)->Result<(),String>{
  let r=&self.result;let i=&self.input;let d=self.dims_mm;if !i.valid(){return Err("FEM输入无效".into());}let n=(i.mesh[0]+1)*(i.mesh[1]+1)*(i.mesh[2]+1);let nt=6*i.mesh.iter().product::<usize>();if !i.valid()||self.id.is_nil()||r.schema!=1||r.operation!=if i.face.is_some(){"fem_face_normal_linear_tet4"}else{"fem_axial_linear_tet4"}||r.units!="N-mm-MPa"||r.source_uuid!=self.source_uuid||r.source_sha256!=self.source_sha256||r.source_revision!=self.source_revision||r.request_id.is_nil()||r.result_type!="Fem::FemResultObjectPython"||r.solver!="scikit-fem linear elasticity / SciPy sparse direct"||r.freecad_version.is_empty()||r.solver_version.is_empty()||r.scipy_version.is_empty()||self.result_sha256!=hash(r)||r.nodes.len()!=n||r.displacements_mm.len()!=n||r.tetrahedra.len()!=nt||d.iter().any(|v|!v.is_finite()||*v<=0.){return Err("FEM记录身份、网格或摘要无效".into());}
  let mut node_keys=std::collections::BTreeSet::new();let mut node_cells=vec![];for p in &r.nodes{let mut key=[0usize;3];for k in 0..3{let ix=(p[k]/d[k]*i.mesh[k]as f64).round();if !ix.is_finite()||ix<0.||ix>i.mesh[k]as f64||!close(p[k],d[k]*ix/i.mesh[k]as f64,1e-7){return Err("FEM节点与独立规则网格不一致".into());}key[k]=ix as usize;}if !node_keys.insert(key){return Err("FEM节点重复".into());}node_cells.push(key);}
  let mut tets=std::collections::BTreeSet::new();let mut cells=std::collections::BTreeMap::<[usize;3],(usize,f64)>::new();let mut volume=0.;for t in &r.tetrahedra{let mut t=*t;t.sort();if t[3]>=n||t.windows(2).any(|p|p[0]==p[1])||!tets.insert(t){return Err("FEM四面体连接无效/重复".into());}let [a,b,c,e]=t.map(|x|r.nodes[x]);let v=det(sub(b,a),sub(c,a),sub(e,a)).abs()/6.;if !v.is_finite()||v<=0.{return Err("FEM四面体退化".into());}let keys=t.map(|k|node_cells[k]);let lo=[0,1,2].map(|k|keys.iter().map(|p|p[k]).min().unwrap());let hi=[0,1,2].map(|k|keys.iter().map(|p|p[k]).max().unwrap());if (0..3).any(|k|hi[k]!=lo[k]+1){return Err("FEM四面体跨越规则网格单元".into());}let cell=cells.entry(lo).or_default();cell.0+=1;cell.1+=v;volume+=v;}
  let cell_volume=d.iter().product::<f64>()/i.mesh.iter().product::<usize>() as f64;if cells.len()!=i.mesh.iter().product::<usize>()||cells.values().any(|(n,v)|*n!=6||!close(*v,cell_volume,1e-7)){return Err("FEM规则网格单元材料量不一致".into());}
  if !close(volume,d.iter().product(),1e-5)||!close(volume,r.material_volume_mm3,1e-5){return Err("FEM材料体积与实际源不一致".into());}
  let (axis,side,area,pressure,traction)=if let Some(f)=&i.face{let(a,p,v)=f.conversion(d,i.young_mpa)?;(f.axis,f.side,a,p,v)}else{(0,0,d[1]*d[2],i.traction_mpa,[i.traction_mpa,0.,0.])};
  let support=if side==0{0.}else{d[axis]};let loaded=d[axis]-support;
  let fixed:Vec<_>=r.nodes.iter().enumerate().filter(|(_,p)|(p[axis]-support).abs()<1e-8).map(|(i,_)|i+1).collect();let load:Vec<_>=r.nodes.iter().enumerate().filter(|(_,p)|(p[axis]-loaded).abs()<1e-8).map(|(i,_)|i+1).collect();if fixed!=r.fixed_node_ids||load!=r.load_node_ids||fixed.is_empty()||load.is_empty()||r.displacements_mm.iter().flatten().any(|v|!v.is_finite())||fixed.iter().any(|id|r.displacements_mm[id-1].iter().any(|v|v.abs()>1e-10)){return Err("FEM实际位移或固定/加载节点无效".into());}
  let max=r.displacements_mm.iter().map(|u|u[0].hypot(u[1]).hypot(u[2])).fold(0.,f64::max);let mean=load.iter().map(|id|r.displacements_mm[id-1][0]).sum::<f64>()/load.len()as f64;let f=traction.map(|v|v*area);let tol=1e-6_f64.max(f.iter().map(|x|x.abs()).fold(0.,f64::max)*1e-7);if (0..3).any(|k|!close(r.force_n[k],f[k],tol))||(0..3).any(|k|!close(r.reaction_n[k],-r.force_n[k],tol))||!r.free_residual_n.is_finite()||r.free_residual_n<0.||r.free_residual_n>tol||!close(r.max_displacement_mm,max,1e-10)||!close(r.end_mean_x_mm,mean,1e-10)||r.displacement_limit_mm!=i.limit_mm||r.passed!=(max<=i.limit_mm){return Err("FEM实际荷载反力/自由残差或位移筛查不一致".into());}
  if i.face.is_some(){
   let ev=r.face_evidence.as_ref().ok_or("Missing face load evidence")?;let means=[0,1,2].map(|k|load.iter().map(|id|r.displacements_mm[id-1][k]).sum::<f64>()/load.len()as f64);
   if ev.axis!=axis||ev.side!=side||!close(ev.area_mm2,area,1e-7)||!close(ev.signed_pressure_mpa,pressure,1e-10)||(0..3).any(|k|!close(ev.traction_vector_mpa[k],traction[k],1e-10)||!close(ev.load_face_mean_mm[k],means[k],1e-10))||max>0.005*d[axis]{return Err("Independent face load area, result or deformation mismatch".into())}
  }else if r.face_evidence.is_some(){return Err("Unexpected face load on legacy result".into())}
  if let Some(ev)=&r.element_evidence{
   if ev.element_stress_mpa.len()!=nt||ev.element_von_mises_mpa.len()!=nt||ev.element_quality.len()!=nt||ev.stress_limit_mpa!=i.stress_limit_mpa{return Err("FEM element evidence count or limit differs".into());}
   let mut max:f64=0.;let mut min:f64=1.;for (k,t) in r.tetrahedra.iter().enumerate(){let (s,v,q)=element_calc(t.map(|n|r.nodes[n]),t.map(|n|r.displacements_mm[n]),i.young_mpa,i.poisson)?;if (0..6).any(|j|!close(s[j],ev.element_stress_mpa[k][j],1e-7))||!close(v,ev.element_von_mises_mpa[k],1e-7)||!close(q,ev.element_quality[k],1e-10){return Err("FEM independent element stress or mesh quality mismatch".into())}if i.face.is_some(){let tr=s[0]+s[1]+s[2];let normal=[0,1,2].map(|j|((1.+i.poisson)*s[j]-i.poisson*tr)/i.young_mpa);let shear=[3,4,5].map(|j|(1.+i.poisson)*s[j]/i.young_mpa);let strain=(normal.iter().map(|x|x*x).sum::<f64>()+2.*shear.iter().map(|x|x*x).sum::<f64>()).sqrt();if !strain.is_finite()||strain>0.005+1e-10{return Err("Actual element strain exceeds small-strain scope".into());}}max=max.max(v);min=min.min(q);}
   if !close(max,ev.max_von_mises_mpa,1e-7)||!close(min,ev.min_quality,1e-10)||ev.passed!=(if i.stress_limit_mpa==0.{None}else{Some(ev.max_von_mises_mpa+1e-7_f64.max(ev.max_von_mises_mpa*1e-8)<=i.stress_limit_mpa)}){return Err("FEM element result summary differs".into());}
  }else if i.stress_limit_mpa!=0.||i.face.is_some(){return Err("FEM stress or face evidence missing".into());}
  Ok(())
 }
 fn passed(&self)->bool{self.result.passed&&self.result.element_evidence.as_ref().and_then(|e|e.passed)!=Some(false)}
}
fn ledger(doc:&ProjectDocument)->Result<Ledger,String>{
 let mut l=Ledger{current:Default::default(),runs:Default::default(),reviews:Default::default()};let mut seen=std::collections::BTreeSet::new();if doc.fem_records.len()>64{return Err("FEM记录超过64条".into());}
 for v in &doc.fem_records{let e:Event=serde_json::from_value(v.clone()).map_err(|_|"FEM历史记录无法解析")?;match e{
 Event::Run{record:r}=>{r.verify()?;if !seen.insert(r.id){return Err("FEM历史ID重复".into());}let r=Arc::new(r);l.runs.insert(r.id,r.clone());l.current.insert(key(&r),r);},
 Event::Retired{record_id,source_uuid,reason,..}=>{if reason.trim().is_empty()||reason.len()>500{return Err("FEM归档原因无效".into());}let k=l.current.iter().find(|(_,r)|r.id==record_id&&r.source_uuid==source_uuid).map(|(k,_)|k.clone()).ok_or("FEM归档记录不匹配")?;l.current.remove(&k);},
 Event::MeshReview{review:r}=>{if !seen.insert(r.id){return Err("FEM网格复核ID重复".into());}let a=l.runs.get(&r.coarse_id).ok_or("Missing coarse run")?;let b=l.runs.get(&r.fine_id).ok_or("Missing fine run")?;r.verify(a,b)?;let k=key(b);if l.current.get(&k).is_none_or(|x|x.id!=b.id){return Err("Mesh review was not current at confirmation".into())}l.reviews.insert(k,r);}
 }}Ok(l)
}
fn active(doc:&ProjectDocument)->Result<Vec<Record>,String>{Ok(ledger(doc)?.current.into_values().map(|r|(*r).clone()).collect())}
fn actual_mesh(ui:&mut Ui,r:&Record){
 let (rect,_)=ui.allocate_exact_size(egui::vec2((ui.clip_rect().right()-ui.cursor().left()-4.).min(ui.available_width()).max(120.),145.),egui::Sense::hover());let p=ui.painter_at(rect);p.rect_filled(rect,egui::Rounding::same(3.),Color32::from_rgb(240,246,250));let m=r.result.displacements_mm.iter().map(|u|u[0].hypot(u[1]).hypot(u[2])).fold(1e-20,f64::max);let pos=|n:[f64;3]|egui::pos2(rect.left()+12.+(rect.width()-24.)*(n[0]/r.dims_mm[0])as f32,rect.bottom()-12.-(rect.height()-24.)*(n[1]/r.dims_mm[1])as f32);
 let top=|i:usize|(r.result.nodes[i][2]-r.dims_mm[2]).abs()<1e-8;
 let mut edges=std::collections::BTreeSet::new();for t in &r.result.tetrahedra{for a in 0..4{for b in a+1..4{if top(t[a])&&top(t[b]){edges.insert((t[a].min(t[b]),t[a].max(t[b])));}}}}
 for(a,b)in edges{let color=|k:usize|{let v=(r.result.displacements_mm[k][0].hypot(r.result.displacements_mm[k][1]).hypot(r.result.displacements_mm[k][2])/m).clamp(0.,1.);Color32::from_rgb((v*220.)as u8,70, (220.*(1.-v))as u8)};p.line_segment([pos(r.result.nodes[a]),pos(r.result.nodes[b])],Stroke::new(1.1_f32,color(a)));}ui.small(format!("{} · |u| 0 → {:.6} mm",crate::localize::tr(ui.ctx(),"实际顶面网格"),m));
}
fn actual_stress_mesh(ui:&mut Ui,r:&Record){
 let Some(e)=&r.result.element_evidence else{return;};let(rect,_)=ui.allocate_exact_size(egui::vec2((ui.clip_rect().right()-ui.cursor().left()-4.).min(ui.available_width()).max(120.),145.),egui::Sense::hover());let p=ui.painter_at(rect);p.rect_filled(rect,egui::Rounding::same(3.),Color32::from_rgb(240,246,250));let m=e.max_von_mises_mpa.max(1e-20);
 let pos=|n:[f64;3]|egui::pos2(rect.left()+12.+(rect.width()-24.)*(n[0]/r.dims_mm[0])as f32,rect.bottom()-12.-(rect.height()-24.)*(n[1]/r.dims_mm[1])as f32);
 for(k,t)in r.result.tetrahedra.iter().enumerate(){let top=t.iter().filter(|n|(r.result.nodes[**n][2]-r.dims_mm[2]).abs()<1e-8).copied().collect::<Vec<_>>();if top.len()==3{let v=(e.element_von_mises_mpa[k]/m).clamp(0.,1.);let color=Color32::from_rgb((v*220.)as u8,70,(220.*(1.-v))as u8);p.add(egui::Shape::convex_polygon(top.iter().map(|n|pos(r.result.nodes[*n])).collect(),color,Stroke::new(0.7_f32,Color32::DARK_GRAY)));}}
 ui.small(format!("{} · 0 → {:.6} MPa",crate::localize::tr(ui.ctx(),"实际顶面单元等效应力（无节点平均）"),m));
}
impl EngCraftDesktopApp{
 pub(crate) fn fem_pending(&self)->bool{self.sim_state.fem.is_some()||self.sim_state.fem_retire.is_some()||self.sim_state.fem_mesh_review.candidate.is_some()}
 pub(super) fn begin_fem(&mut self){if self.fem_pending(){return;}if !self.collaboration_pending().is_empty(){self.notify("请先确认或取消其他工作候选",true);return;}self.sim_state.fem_view=true;self.sim_state.fem=Some(Draft{source:self.selected_id,inputs:Inputs::default(),runtime:Runtime::default_local(),ext_dir:std::env::var("ENGOS_FREECAD_EXT_DIR").unwrap_or_else(|_|if cfg!(target_os="linux"){"/usr/share/freecad/Ext".into()}else{String::new()}),fem_dir:std::env::var("ENGOS_FREECAD_FEM_DIR").unwrap_or_else(|_|if cfg!(target_os="linux"){"/usr/share/freecad/Mod/Fem".into()}else{String::new()}),solver_dir:std::env::var("ENGOS_FEM_SOLVER_DIR").unwrap_or_default(),job:None,preview:None,error:None});self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;}
 fn fem_request(&self)->Result<Value,String>{let d=self.sim_state.fem.as_ref().ok_or("无FEM候选")?;let id=d.source.ok_or("请选择真实矩形实体")?;let (e,h,dims)=source(&self.doc,id)?;if e.locked_by.is_some(){return Err("FEM源构件被锁定".into());}if !d.inputs.valid(){return Err("请设置明确材料依据、有效非零荷载、完整固定面、弹性模量、位移限值及网格；无固定面会奇异，仅小应变 / Valid material, nonzero load, full support and mesh required; free rigid body is singular".into());}material_inputs_ok(&self.doc,e,&d.inputs)?;let traction=if let Some(f)=&d.inputs.face{f.conversion(dims,d.inputs.young_mpa)?.1.abs()}else{d.inputs.traction_mpa};Ok(json!({"schema":1,"operation":if d.inputs.face.is_some(){"fem_face_normal_linear_tet4"}else{"fem_axial_linear_tet4"},"units":"N-mm-MPa","request_id":Uuid::new_v4(),"source_uuid":id,"source_sha256":h,"source_revision":self.doc.revision,"dims_mm":dims,"young_mpa":d.inputs.young_mpa,"poisson":d.inputs.poisson,"traction_mpa":traction,"face":d.inputs.face,"displacement_limit_mm":d.inputs.limit_mm,"stress_limit_mpa":d.inputs.stress_limit_mpa,"mesh_divisions":d.inputs.mesh,"ext_dir":d.ext_dir,"fem_dir":d.fem_dir,"solver_dir":d.solver_dir}))}
 fn candidate_fem(&self,v:Value)->Result<Record,String>{let d=self.sim_state.fem.as_ref().ok_or("无FEM候选")?;let id=d.source.ok_or("无FEM源")?;let(e,h,di)=source(&self.doc,id)?;let result:ResultData=serde_json::from_value(v).map_err(|x|x.to_string())?;if result.element_evidence.is_none(){return Err("New FEM run must include element evidence".into());}if result.source_revision!=self.doc.revision||result.source_sha256!=h||result.source_uuid!=id||e.locked_by.is_some(){return Err("FEM来源、锁定或修订变化；重新求解".into());}let r=Record{id:Uuid::new_v4(),source_uuid:id,source_sha256:h,source_revision:self.doc.revision,source_name:e.name.clone(),source_origin_mm:[e.origin.x,e.origin.y,e.origin.z].map(|v|v.as_nm()as f64/1e6),material_id:e.property_id.clone(),dims_mm:di,input:d.inputs.clone(),result_sha256:hash(&result),result,created_at:Utc::now()};r.verify()?;Ok(r)}
 fn confirm_fem(&mut self)->Result<(),String>{let d=self.sim_state.fem.as_ref().ok_or("无FEM候选")?;let r=d.preview.clone().ok_or("须真实求解FEM")?;let(e,h,_)=source(&self.doc,r.source_uuid)?;if d.source!=Some(r.source_uuid)||d.inputs!=r.input||r.source_revision!=self.doc.revision||h!=r.source_sha256||e.locked_by.is_some(){return Err("FEM来源或参数变化；须重新求解".into());}r.verify()?;material_inputs_ok(&self.doc,e,&r.input)?;active(&self.doc)?;if self.doc.fem_records.len()>=64{return Err("FEM历史已满；原历史保留".into());}if self.collaboration_pending().iter().any(|r|*r!="FEM算例候选"){return Err("请先确认或取消其他工作候选".into());}self.doc.fem_records.push(serde_json::to_value(Event::Run{record:r}).unwrap());self.doc.updated_at=Utc::now();self.sim_state.fem=None;self.mark_analysis_review();Ok(())}
 pub(super) fn fem_evidence(&self)->(&'static str,Value){if self.fem_pending(){return ("REVIEW",json!({"state":"PENDING","scope":"Actual FEM candidate not confirmed"}));}let l=match ledger(&self.doc){Ok(r)=>r,Err(e)=>return("REVIEW",json!({"state":"INVALID","reason":e}))};let rows=l.current.values().collect::<Vec<_>>();if rows.is_empty(){return("NOT_CHECKED",json!({"state":"NOT_CHECKED","history":self.doc.fem_records.len()}));}let mut failed=false;let ev:Vec<_>=rows.iter().map(|r|{let current=source(&self.doc,r.source_uuid).is_ok_and(|(_,h,d)|h==r.source_sha256&&d==r.dims_mm);let mesh_review=l.reviews.get(&key(r));let mesh_current=mesh_review.is_some_and(|m|current&&m.fine_id==r.id);let mesh_ok=mesh_review.is_none()||mesh_current&&mesh_review.unwrap().passed;let passed=current&&r.passed()&&mesh_ok;failed|=!passed;json!({"id":r.id,"case_name":r.input.case_name,"mesh_review":mesh_review.map(|m|json!({"id":m.id,"current":mesh_current,"passed":mesh_current&&m.passed,"tolerance_pct":m.tolerance_pct.to_string(),"displacement_delta_pct":m.displacement_delta_pct.to_string(),"stress_delta_pct":m.stress_delta_pct.to_string()})),"source_uuid":r.source_uuid,"source_sha256":r.source_sha256,"result_sha256":r.result_sha256,"current":current,"passed":passed,"max_displacement_mm":r.result.max_displacement_mm.to_string(),"limit_mm":r.input.limit_mm.to_string(),"element_evidence":r.result.element_evidence.as_ref().map(|e|json!({"max_von_mises_mpa":e.max_von_mises_mpa.to_string(),"min_quality":e.min_quality.to_string(),"stress_limit_mpa":e.stress_limit_mpa.to_string(),"stress_passed":e.passed})),"face_evidence":r.result.face_evidence,"backend":r.result.solver,"freecad":r.result.freecad_version,"force_n":r.result.force_n.map(|v|v.to_string()),"reaction_n":r.result.reaction_n.map(|v|v.to_string())})}).collect();(if failed{"REVIEW"}else{"PASS"},json!({"state":if failed{"REVIEW"}else{"CURRENT_PASS"},"scope":"Actual native FreeCAD Fem mesh/mechanical result, scikit-fem 3D linear elastic Tet4 full-face opposite normal loading, displacement and optional elemental von Mises screening; historical axial displacement-only scope preserved; not general FEM certification","cases":ev}))}
 fn cancel_fem(&mut self){if let Some(d)=self.sim_state.fem.take(){if let Some(j)=d.job{j.cancel.store(true,Ordering::Relaxed);}}}
 pub(super) fn fem_panel(&mut self,ui:&mut Ui){
 ui.strong(crate::localize::tr(ui.ctx(),"FreeCAD FEM真实有限元"));ui.small(crate::localize::tr(ui.ctx(),"真实FreeCAD网格与机械结果对象；scikit-fem/SciPy三维线弹性Tet4。矩形实体整面固定、对面法向拉压、位移及可选单元应力筛查，非认证。"));
 if self.sim_state.fem.is_none(){self.fem_history_panel(ui);return;}
 let done=self.sim_state.fem.as_ref().and_then(|d|d.job.as_ref()).and_then(|j|j.out.lock().ok()?.take());if let Some(out)=done{self.sim_state.fem.as_mut().unwrap().job=None;match out.and_then(|v|self.candidate_fem(v)){Ok(r)=>self.sim_state.fem.as_mut().unwrap().preview=Some(r),Err(e)=>self.sim_state.fem.as_mut().unwrap().error=Some(e)}}
 let d=self.sim_state.fem.as_mut().unwrap();let busy=d.job.is_some();let old=(d.source,d.inputs.clone(),d.runtime.clone(),d.ext_dir.clone(),d.fem_dir.clone(),d.solver_dir.clone());ui.add_enabled_ui(!busy,|ui|{
  egui::ComboBox::from_id_salt("fem_source").selected_text(self.doc.entities.iter().find(|e|Some(e.id)==d.source).map(|e|e.name.chars().take(28).collect::<String>()).unwrap_or("—".into())).show_ui(ui,|ui|for e in &self.doc.entities{ui.selectable_value(&mut d.source,Some(e.id),format!("{} · {}",e.name,&e.id.to_string()[..8]));});
  if let Some(e)=self.doc.entities.iter().find(|e|Some(e.id)==d.source){ui.label(format!("{} × {} × {} mm",e.dims.length.to_decimal_mm(),e.dims.width.to_decimal_mm(),e.dims.height.to_decimal_mm()));if let Some(m)=e.property_id.as_ref().and_then(|id|self.doc.property_library.get(id)){ui.small(format!("{} · E={} MPa · ν={}",m.name,m.physical.youngs_modulus_mpa,m.physical.poisson_ratio));if crate::icons::action_button(ui,SwIcon::Chain,"采用实际材料弹性参数",true,false).clicked(){d.inputs.young_mpa=m.physical.youngs_modulus_mpa.to_string().parse().unwrap_or(0.);d.inputs.poisson=m.physical.poisson_ratio.to_string().parse().unwrap_or(-1.);d.inputs.material_basis=format!("Project material profile {} — applicability to be reviewed",m.id);}}}
  ui.label(crate::localize::tr(ui.ctx(),"FEM工况名称（空=兼容单算例）"));ui.text_edit_singleline(&mut d.inputs.case_name);ui.label(crate::localize::tr(ui.ctx(),"材料数据依据"));ui.text_edit_multiline(&mut d.inputs.material_basis);
  let mut face_mode=d.inputs.face.is_some();ui.horizontal_wrapped(|ui|{ui.selectable_value(&mut face_mode,false,crate::localize::tr(ui.ctx(),"旧X轴拉力"));ui.selectable_value(&mut face_mode,true,crate::localize::tr(ui.ctx(),"整面法向荷载"));});if face_mode&&d.inputs.face.is_none(){d.inputs.face=Some(FaceLoad::default());}else if !face_mode{d.inputs.face=None;}
  if let Some(f)=&mut d.inputs.face{ui.label(crate::localize::tr(ui.ctx(),"固定整面及对面均布荷载"));ui.horizontal(|ui|{for(k,label)in ["X","Y","Z"].iter().enumerate(){ui.selectable_value(&mut f.axis,k,*label);}ui.selectable_value(&mut f.side,0,"min");ui.selectable_value(&mut f.side,1,"max");});ui.checkbox(&mut f.fixed,crate::localize::tr(ui.ctx(),"整面所有位移固定"));ui.horizontal(|ui|{ui.selectable_value(&mut f.basis,LoadBasis::Pressure,"MPa");ui.selectable_value(&mut f.basis,LoadBasis::Force,"N");});ui.label(crate::localize::tr(ui.ctx(),"拉正压负（对面外法向）"));ui.add(egui::DragValue::new(&mut f.value).speed(0.001));if let Some(e)=self.doc.entities.iter().find(|e|Some(e.id)==d.source){if let Ok(di)=dims(e){if let Ok((area,p,_))=f.conversion(di,d.inputs.young_mpa){ui.small(format!("A={:.5} mm² · {:.8} MPa",area,p));ui.small(format!("F={:.5} N",p*area));}}}}else{ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"轴向拉力 MPa"));ui.add(egui::DragValue::new(&mut d.inputs.traction_mpa).speed(0.001));});}
  for(label,value)in [("E MPa",&mut d.inputs.young_mpa),("泊松比 ν",&mut d.inputs.poisson),("位移限值 mm",&mut d.inputs.limit_mm),("VM限值 MPa (0=不判定)",&mut d.inputs.stress_limit_mpa)]{ui.horizontal_wrapped(|ui|{ui.label(crate::localize::tr(ui.ctx(),label));ui.add(egui::DragValue::new(value).speed(0.001));});}ui.label("Tet4 X / Y / Z");ui.horizontal(|ui|for n in &mut d.inputs.mesh{ui.add(egui::DragValue::new(n));});
  egui::CollapsingHeader::new(crate::localize::tr(ui.ctx(),"本机FreeCAD运行时")).show(ui,|ui|{for(label,value)in [("Python",&mut d.runtime.python),("FreeCAD modules",&mut d.runtime.module_dir),("Ext",&mut d.ext_dir),("Fem modules",&mut d.fem_dir),("scikit-fem modules",&mut d.solver_dir)]{ui.label(label);ui.text_edit_singleline(value);}});
 });if old!=(d.source,d.inputs.clone(),d.runtime.clone(),d.ext_dir.clone(),d.fem_dir.clone(),d.solver_dir.clone()){d.preview=None;d.error=None;}
 if busy{ui.spinner();ui.ctx().request_repaint_after(Duration::from_millis(50));}if let Some(e)=&d.error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));}
 let (compute,confirm,cancel)=ui.horizontal(|ui|(crate::icons::action_button(ui,SwIcon::ProbeSensor,"计算FEM候选",!busy,false).clicked(),crate::icons::action_button(ui,SwIcon::CheckOk,"确认FEM候选",!busy&&d.preview.is_some(),false).clicked(),crate::icons::action_button(ui,SwIcon::ClearX,"取消FEM候选",true,false).clicked())).inner;
 if let Some(r)=&d.preview{fem_result_ui(ui,r);}
 if cancel{self.cancel_fem();return;}if compute{self.sim_state.fem.as_mut().unwrap().preview=None;match self.fem_request(){Ok(req)=>{let d=self.sim_state.fem.as_mut().unwrap();let runtime=d.runtime.clone();let out=Arc::new(Mutex::new(None));let c=Arc::new(AtomicBool::new(false));let o=out.clone();let c2=c.clone();thread::spawn(move||{let res=(||{let raw=crate::kernel_runtime::execute(runtime,WORKER,&req,c2,"FEM")?;let v=serde_json::from_slice(&raw).map_err(|e|e.to_string())?;crate::kernel_runtime::verify_envelope(&req,&v)?;Ok(v)})();if let Ok(mut lock)=o.lock(){*lock=Some(res);}});d.job=Some(Job{out,cancel:c});d.error=None;},Err(e)=>self.sim_state.fem.as_mut().unwrap().error=Some(e)}}if confirm{if let Err(e)=self.confirm_fem(){self.sim_state.fem.as_mut().unwrap().error=Some(e);}}
 }
 fn mesh_review_preview(&mut self)->Result<(),String>{
  if self.fem_pending()||!self.collaboration_pending().is_empty(){return Err("Resolve pending work first / 先处理其他候选".into())}
  let l=ledger(&self.doc)?;let s=&self.sim_state.fem_mesh_review;
  let a=s.coarse.and_then(|id|l.runs.get(&id)).ok_or("Select coarse run / 选择粗网格记录")?;let b=s.fine.and_then(|id|l.runs.get(&id)).ok_or("Select fine run / 选择细网格记录")?;
  if l.current.get(&key(b)).is_none_or(|r|r.id!=b.id){return Err("Select current fine case / 选择当前细网格工况".into())}let(e,h,_)=source(&self.doc,b.source_uuid)?;if h!=b.source_sha256||e.locked_by.is_some(){return Err("Source stale or locked / 来源过期或锁定".into())}
  let review=MeshReview::create(a,b,s.tolerance_pct)?;self.sim_state.fem_mesh_review.candidate=Some((review,hash(&self.doc.fem_records),self.doc.revision));Ok(())
 }
 fn mesh_review_confirm(&mut self)->Result<(),String>{
  let(r,before,rev)=self.sim_state.fem_mesh_review.candidate.clone().ok_or("Preview first / 请先预览")?;
  if rev!=self.doc.revision||before!=hash(&self.doc.fem_records)||self.doc.fem_records.len()>=64||self.collaboration_pending().iter().any(|x|*x!="FEM算例候选"){return Err("Mesh review stale or capacity / 网格复核过期或容量上限".into())}
  let l=ledger(&self.doc)?;let a=l.runs.get(&r.coarse_id).ok_or("Missing coarse run")?;let b=l.runs.get(&r.fine_id).ok_or("Missing fine run")?;
  r.verify(a,b)?;let(e,h,_)=source(&self.doc,b.source_uuid)?;if e.locked_by.is_some()||h!=r.source_sha256||l.current.get(&key(b)).is_none_or(|x|x.id!=b.id){return Err("Mesh review source changed".into())}
  self.doc.fem_records.push(serde_json::to_value(Event::MeshReview{review:r}).unwrap());self.doc.updated_at=Utc::now();self.sim_state.fem_mesh_review.candidate=None;self.mark_analysis_review();Ok(())
 }
 fn save_mesh_review(&mut self,r:&MeshReview){
  use std::io::Write;
  let result=(||->Result<std::path::PathBuf,String>{
   let bytes=serde_json::to_vec_pretty(r).map_err(|e|e.to_string())?;
   std::fs::create_dir_all(&self.export_dir).map_err(|e|e.to_string())?;
   let path=self.export_dir.join(format!("fem-mesh-review-{}.json",r.id));
   match std::fs::OpenOptions::new().create_new(true).write(true).open(&path){
    Ok(mut f)=>f.write_all(&bytes).map_err(|e|e.to_string())?,
    Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{if std::fs::read(&path).map_err(|e|e.to_string())?!=bytes{return Err("Existing report differs; not overwritten / 现有报告不同，拒绝覆盖".into());}},
    Err(e)=>return Err(e.to_string()),
   }Ok(path)
  })();match result{Ok(p)=>self.notify(p.display().to_string(),false),Err(e)=>self.notify(e,true)}
 }
 fn mesh_review_panel(&mut self,ui:&mut Ui,l:&Ledger){
  let en=crate::localize::english(ui.ctx());
  let mut export=None;let mut preview=false;let mut confirm=false;let mut cancel=false;
  egui::CollapsingHeader::new(if en{"Two-mesh sensitivity review"}else{"双网格敏感性复核"}).id_salt("fem_mesh_review").show(ui,|ui|{
   ui.label(if en{"Same source, case, input; all axes refined. Relative difference, not convergence proof."}else{"同源同工况同输入、三轴细化；相对差，不是收敛证明。"});
   let s=&mut self.sim_state.fem_mesh_review;let pending=s.candidate.is_some();
   ui.add_enabled_ui(!pending,|ui|{
    for (label,id) in [(if en{"Coarse run"}else{"粗网格记录"},&mut s.coarse),(if en{"Fine current run"}else{"当前细网格记录"},&mut s.fine)]{
     ui.label(label);egui::ComboBox::from_id_salt(label).width(ui.available_width().min(250.)).selected_text(id.and_then(|id|l.runs.get(&id)).map(|r|format!("{:?} · {}",r.input.mesh,&r.id.to_string()[..8])).unwrap_or("—".into())).show_ui(ui,|ui|for (rid,r) in &l.runs{ui.selectable_value(id,Some(*rid),format!("{} · {} · {:?} · {}",r.source_name,r.input.case_name,r.input.mesh,&rid.to_string()[..8]));});
    }
    ui.label(if en{"Explicit difference tolerance %"}else{"明确相对差限值 %"});ui.add(egui::DragValue::new(&mut s.tolerance_pct).speed(0.1));
   });
   ui.horizontal(|ui|{
    preview=crate::icons::action_button(ui,SwIcon::SearchGlass,"预览网格复核",!pending,false).clicked();
    confirm=crate::icons::action_button(ui,SwIcon::CheckOk,"确认网格复核",pending,false).clicked();
    cancel=crate::icons::action_button(ui,SwIcon::ClearX,"取消网格复核",pending,false).clicked();
   });
   if let Some(e)=&s.error{ui.colored_label(SW_ERR,e);}if let Some((r,_,_))=&s.candidate{mesh_review_summary(ui,r,true);}
   for (k,r) in &l.reviews{let current=l.current.get(k).is_some_and(|x|x.id==r.fine_id&&source(&self.doc,x.source_uuid).is_ok_and(|(_,h,_)|h==x.source_sha256));mesh_review_summary(ui,r,current);if crate::icons::action_button_target(ui,SwIcon::ExportArrow,"导出网格复核报告",&r.id.to_string(),"",true,false).clicked(){export=Some(r.clone());}}
  });
  if preview{self.sim_state.fem_mesh_review.error=self.mesh_review_preview().err();}
  if confirm{self.sim_state.fem_mesh_review.error=self.mesh_review_confirm().err();}
  if cancel{self.sim_state.fem_mesh_review.candidate=None;self.sim_state.fem_mesh_review.error=None;}
  if let Some(r)=export{self.save_mesh_review(&r);}
 }
 fn fem_history_panel(&mut self,ui:&mut Ui){if let Some((id,reason,prior))=self.sim_state.fem_retire.clone(){ui.label(format!("{} · {}",id,reason));let current=prior==hash(&self.doc.fem_records);if crate::icons::action_button(ui,SwIcon::CheckOk,"确认归档FEM算例",current&&self.doc.fem_records.len()<64,false).clicked(){if let Ok(rows)=active(&self.doc){if let Some(r)=rows.iter().find(|r|r.id==id){self.doc.fem_records.push(serde_json::to_value(Event::Retired{record_id:id,source_uuid:r.source_uuid,reason,at:Utc::now()}).unwrap());self.doc.updated_at=Utc::now();self.mark_analysis_review();self.sim_state.fem_retire=None;}}}if crate::icons::action_button(ui,SwIcon::ClearX,"取消FEM归档",true,false).clicked(){self.sim_state.fem_retire=None;}return;}
 let verified=match ledger(&self.doc){Ok(l)=>l,Err(e)=>{ui.colored_label(SW_ERR,e);return;}};self.mesh_review_panel(ui,&verified);
 {let rows=verified.current.values().collect::<Vec<_>>();ui.label(format!("{} · {} active / {} history",crate::localize::tr(ui.ctx(),"FEM算例"),rows.len(),self.doc.fem_records.len()));for r in rows{ui.collapsing(if r.input.case_name.trim().is_empty(){format!("{} · {}",r.source_name,&r.id.to_string()[..8])}else{format!("{} · {}",r.input.case_name.chars().take(20).collect::<String>(),&r.id.to_string()[..8])},|ui|{let current=source(&self.doc,r.source_uuid).is_ok_and(|(_,h,_)|h==r.source_sha256);ui.label(crate::localize::tr(ui.ctx(),if current{"当前来源"}else{"来源过期 · 待复核"}));if !r.input.case_name.is_empty(){ui.label(&r.source_name);}fem_result_ui(ui,&r);if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出FEM原始结果",true,false).clicked(){self.save_export_file(&format!("fem-{}.json",r.id),&serde_json::to_vec_pretty(r.as_ref()).unwrap());}ui.label(crate::localize::tr(ui.ctx(),"归档原因"));ui.text_edit_singleline(&mut self.sim_state.fem_retire_reason);if crate::icons::action_button(ui,SwIcon::Trash,"预览归档FEM算例",!self.sim_state.fem_mesh_review.candidate.is_some()&&!self.sim_state.fem_retire_reason.trim().is_empty()&&self.sim_state.fem_retire_reason.len()<=500,false).clicked(){self.sim_state.fem_retire=Some((r.id,self.sim_state.fem_retire_reason.trim().into(),hash(&self.doc.fem_records)));}});}}
 egui::CollapsingHeader::new(crate::localize::tr(ui.ctx(),"FEM冻结历史")).show(ui,|ui|{let events=self.doc.fem_records.clone();for (i,v) in events.iter().enumerate().rev(){if let Ok(event)=serde_json::from_value::<Event>(v.clone()){match event{Event::Run{record:r}=>{ui.label(format!("{} · {} · {} · {}",i+1,r.source_name,r.result_sha256.chars().take(12).collect::<String>(),r.created_at));if crate::icons::action_button_target(ui,SwIcon::ExportArrow,"导出FEM冻结历史",&r.id.to_string(),"",true,false).clicked(){self.save_export_file(&format!("fem-history-{}.json",r.id),&serde_json::to_vec_pretty(&r).unwrap());}},Event::Retired{record_id,reason,..}=>{ui.small(format!("{} · {}: {}",i+1,record_id,reason));},Event::MeshReview{review:r}=>{ui.small(format!("{} · Mesh review · {}",i+1,r.id));if crate::icons::action_button_target(ui,SwIcon::ExportArrow,"导出网格复核报告",&r.id.to_string(),"",true,false).clicked(){self.save_mesh_review(&r);}}}}}});
 if crate::icons::action_button(ui,SwIcon::NewDoc,"新建FEM算例",true,false).clicked(){self.begin_fem();}
 }
}
fn mesh_review_summary(ui:&mut Ui,r:&MeshReview,current:bool){
 let en=crate::localize::english(ui.ctx());ui.label(&r.case_key);ui.label(format!("{:?} → {:?}",r.coarse_mesh,r.fine_mesh));
 ui.label(format!("{} {:.4}%",if en{"Displacement"}else{"位移差"},r.displacement_delta_pct));ui.label(format!("{} {:.4}%",if en{"Stress"}else{"应力差"},r.stress_delta_pct));ui.label(format!("{} {:.4}%",if en{"Limit"}else{"限值"},r.tolerance_pct));
 ui.colored_label(if current&&r.passed{SW_OK}else{SW_ERR},if !current{if en{"Stale; review again"}else{"过期，须重新复核"}}else if r.passed{if en{"Within stated limit"}else{"差值符合限值"}}else{if en{"Difference over limit; review"}else{"相对差超限，待复核"}});ui.small(if en{"Not convergence proof"}else{"不是收敛证明"});
}
fn fem_result_ui(ui:&mut Ui,r:&Record){let x=&r.result;ui.label(format!("FreeCAD {} · scikit-fem {} / SciPy {}",x.freecad_version,x.solver_version,x.scipy_version));ui.label(format!("{} nodes / {} Tet4 · {:.3} mm³",x.nodes.len(),x.tetrahedra.len(),x.material_volume_mm3));ui.label(format!("F=[{:.5},{:.5},{:.5}] N",x.force_n[0],x.force_n[1],x.force_n[2]));ui.label(format!("R=[{:.5},{:.5},{:.5}] N",x.reaction_n[0],x.reaction_n[1],x.reaction_n[2]));if let Some(f)=&x.face_evidence{ui.label(format!("{}{} · A={:.5} mm²",["X","Y","Z"][f.axis],if f.side==0{"min"}else{"max"},f.area_mm2));ui.label(format!("p={:.7} MPa",f.signed_pressure_mpa));ui.label(format!("Mean u [mm]: [{:.7}, {:.7}, {:.7}]",f.load_face_mean_mm[0],f.load_face_mean_mm[1],f.load_face_mean_mm[2]));}ui.label(format!("Free residual {:.3e} N",x.free_residual_n));ui.colored_label(if x.passed{SW_OK}else{SW_ERR},format!("Max |u| {:.9} / {:.9} mm · {}",x.max_displacement_mm,x.displacement_limit_mm,crate::localize::tr(ui.ctx(),if x.passed{"位移筛查通过"}else{"位移超限待复核"})));if let Some(e)=&x.element_evidence{ui.label(format!("{} {:.7} MPa",crate::localize::tr(ui.ctx(),"最大单元von Mises"),e.max_von_mises_mpa));ui.label(format!("{} {:.6}",crate::localize::tr(ui.ctx(),"最小形状质量"),e.min_quality));ui.colored_label(match e.passed{Some(true)=>SW_OK,Some(false)=>SW_ERR,None=>SW_MUTED},format!("{}: {}",crate::localize::tr(ui.ctx(),"应力筛查"),match e.passed{Some(true)=>crate::localize::tr(ui.ctx(),"通过"),Some(false)=>crate::localize::tr(ui.ctx(),"超限待复核"),None=>crate::localize::tr(ui.ctx(),"未设限值 · 不判定")}));}actual_mesh(ui,r);if x.element_evidence.is_some(){egui::CollapsingHeader::new(crate::localize::tr(ui.ctx(),"单元应力云图")).id_salt(("fem_element_plot",r.id)).show(ui,|ui|actual_stress_mesh(ui,r));}}
#[cfg(test)]
mod tests{
use super::*;
use crate::compact_ui_tests::{full_click,capture_context,full_frame};
fn fixture()->(EngCraftDesktopApp,egui::Context){let mut a=EngCraftDesktopApp::blank();let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::new_v4();e.name="FEM rectangular tensile coupon".into();e.category=EntityCategory::BimBeam;e.origin=FixedPoint3D::from_mm(100,200,300);e.dims=ExactDimension3D::from_mm(1000,100,100);e.cylinder=None;e.openings.clear();e.property_overrides.clear();e.param_bindings=Default::default();e.locked_by=None;e.property_id=None;e.classification=TagClassification::Draft;a.selected_id=Some(e.id);a.doc.entities.push(e);a.recompute_all();a.switch_module(ModuleId::Simulation);let ctx=egui::Context::default();install_solidworks_theme(&ctx);(a,ctx)}
fn begin(a:&mut EngCraftDesktopApp,ctx:&egui::Context,limit:f64){full_click(a,ctx,"FreeCAD FEM真实有限元");let d=a.sim_state.fem.as_mut().expect("actual FEM draft");d.inputs=Inputs{young_mpa:200000.,poisson:0.,traction_mpa:0.1,limit_mm:limit,stress_limit_mpa:0.,mesh:[10,2,2],material_basis:"Synthetic uniaxial verification: E=200000 MPa, ν=0, no product certification".into(),face:None,case_name:String::new()};}
fn compute(a:&mut EngCraftDesktopApp,ctx:&egui::Context,name:&str){full_click(a,ctx,"计算FEM候选");let end=std::time::Instant::now()+Duration::from_secs(40);while a.sim_state.fem.as_ref().and_then(|d|d.job.as_ref()).is_some(){assert!(std::time::Instant::now()<end);thread::sleep(Duration::from_millis(25));let _=full_frame(a,ctx,vec![]);}capture_context(a,ctx,name);}
#[test]
fn r19d_actual_fem_missing_runtime_invalid_and_cancel(){let(mut a,ctx)=fixture();let prior=a.doc.fem_records.clone();begin(&mut a,&ctx,0.001);a.sim_state.fem.as_mut().unwrap().inputs.young_mpa=0.;compute(&mut a,&ctx,"R19D_invalid");assert!(a.sim_state.fem.as_ref().unwrap().error.is_some());assert_eq!(a.analysis_evidence().0,"REVIEW");a.sim_state.fem.as_mut().unwrap().inputs.young_mpa=200000.;a.doc.entities[0].property_id=Some("mat-concrete-c35".into());compute(&mut a,&ctx,"R19D_material_mismatch");assert!(a.sim_state.fem.as_ref().unwrap().error.as_ref().unwrap().contains("材料库不一致"));full_click(&mut a,&ctx,"采用实际材料弹性参数");let m=a.doc.property_library.get("mat-concrete-c35").unwrap();assert_eq!(a.sim_state.fem.as_ref().unwrap().inputs.young_mpa,m.physical.youngs_modulus_mpa.to_string().parse::<f64>().unwrap());a.doc.entities[0].property_id=None;let d=a.sim_state.fem.as_mut().unwrap();d.inputs.young_mpa=200000.;d.inputs.poisson=0.;d.inputs.material_basis="Synthetic uniaxial verification".into();
 a.doc.entities[0].cylinder=Some(eng_core::ExactCylinder{outer_diameter:FixedLength::from_mm(100),wall_thickness:FixedLength::from_mm(10),length:FixedLength::from_mm(1000)});compute(&mut a,&ctx,"R19D_unsupported_geometry");assert!(a.sim_state.fem.as_ref().unwrap().error.as_ref().unwrap().contains("完整真实矩形实体"));a.doc.entities[0].cylinder=None;
 a.sim_state.fem.as_mut().unwrap().runtime.python="/no-freecad/python".into();compute(&mut a,&ctx,"R19D_missing_runtime");assert!(a.sim_state.fem.as_ref().unwrap().preview.is_none());a.switch_module(ModuleId::Props);assert_eq!(a.active_module,ModuleId::Simulation);full_click(&mut a,&ctx,"取消FEM候选");assert_eq!(a.doc.fem_records,prior);assert_eq!(a.analysis_evidence().0,"NOT_CHECKED");}
#[test]
#[ignore="requires actual local FreeCAD Fem, Ext, scikit-fem and SciPy modules"]
fn r19d_actual_fem_native_mesh_real_solver_screening_stale_archive_ecp(){
 let(mut a,ctx)=fixture();let source_id=a.doc.entities[0].id;let original=a.doc.entities.clone();begin(&mut a,&ctx,0.001);compute(&mut a,&ctx,"R19D_zh_actual_preview");let r=a.sim_state.fem.as_ref().unwrap().preview.clone().unwrap_or_else(||panic!("{:?}",a.sim_state.fem.as_ref().unwrap().error));assert_eq!(r.result.nodes.len(),99);assert_eq!(r.result.tetrahedra.len(),240);assert!(close(r.result.force_n[0],1000.,1e-6));assert!(close(r.result.reaction_n[0],-1000.,1e-6));assert!(close(r.result.end_mean_x_mm,0.0005,1e-10));assert!(r.result.passed);assert!(a.doc.fem_records.is_empty());assert_eq!(a.analysis_evidence().0,"REVIEW");a.ui_lang=UiLang::EnUs;capture_context(&mut a,&ctx,"R19D_en_actual_preview");a.ui_lang=UiLang::ZhCn;full_click(&mut a,&ctx,"确认FEM候选");assert_eq!(a.doc.entities,original);assert_eq!(a.doc.fem_records.len(),1);assert_eq!(a.analysis_evidence().0,"PASS");assert!(a.analysis_completion_check().is_ok());assert_eq!(a.audit_payload()["findings"].as_array().unwrap().iter().find(|f|f["code"]=="analysis").unwrap()["status"],"PASS");let b=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,doc)=unpack_ecp_bundle(&b).unwrap();let mut reopened=EngCraftDesktopApp::blank();reopened.replace_document(doc);assert_eq!(reopened.doc.fem_records,a.doc.fem_records);assert_eq!(reopened.analysis_evidence().0,"PASS");assert_eq!(active(&reopened.doc).unwrap()[0],r);
 if let Ok(dir)=std::env::var("ENGOS_ACCEPTANCE_CAPTURE"){std::fs::write(std::path::Path::new(&dir).join("R19D_actual.ecp"),b).unwrap();std::fs::write(std::path::Path::new(&dir).join("R19D_actual_result.json"),serde_json::to_vec_pretty(&r).unwrap()).unwrap();}
 // Recompute actual second run with a stricter screening limit: keep valid numerical evidence but not PASS.
 begin(&mut a,&ctx,0.0004);compute(&mut a,&ctx,"R19D_limit_review");assert!(!a.sim_state.fem.as_ref().unwrap().preview.as_ref().unwrap().result.passed);full_click(&mut a,&ctx,"确认FEM候选");assert_eq!(a.doc.fem_records.len(),2);assert_eq!(a.analysis_evidence().0,"REVIEW");assert!(a.analysis_completion_check().is_err());assert_eq!(a.audit_payload()["findings"].as_array().unwrap().iter().find(|f|f["code"]=="analysis").unwrap()["status"],"REVIEW");
 // A changed source invalidates the true run without overwriting original evidence.
 let frozen=a.doc.fem_records.clone();a.doc.entities[0].dims.length=FixedLength::from_mm(1100);a.recompute_all();assert_eq!(a.analysis_evidence().0,"REVIEW");assert_eq!(a.doc.fem_records,frozen);assert_eq!(active(&a.doc).unwrap()[0].source_uuid,source_id);
 // A new stale candidate cannot overwrite historically committed evidence.
 begin(&mut a,&ctx,0.001);compute(&mut a,&ctx,"R19D_source_changed_pending");assert!(a.sim_state.fem.as_ref().unwrap().preview.is_some());a.doc.entities[0].dims.length=FixedLength::from_mm(1200);a.recompute_all();full_click(&mut a,&ctx,"确认FEM候选");assert!(a.sim_state.fem.as_ref().unwrap().error.is_some());assert_eq!(a.doc.fem_records,frozen);full_click(&mut a,&ctx,"取消FEM候选");
 let last=active(&a.doc).unwrap()[0].clone();let label=format!("{} · {}",last.source_name,&last.id.to_string()[..8]);full_click(&mut a,&ctx,&label);let dir=std::env::temp_dir().join(format!("engos-fem-export-{}",Uuid::new_v4()));a.export_dir=dir.clone();full_click(&mut a,&ctx,"导出FEM原始结果");let file=dir.join(format!("fem-{}.json",last.id));let exported:Record=serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();assert_eq!(exported,last);std::fs::remove_dir_all(dir).unwrap();
 a.sim_state.fem_retire_reason="Synthetic source changed; retire former analysis explicitly".into();full_click(&mut a,&ctx,"预览归档FEM算例");assert!(a.fem_pending());full_click(&mut a,&ctx,"取消FEM归档");assert_eq!(a.doc.fem_records,frozen);full_click(&mut a,&ctx,"预览归档FEM算例");full_click(&mut a,&ctx,"确认归档FEM算例");assert_eq!(a.doc.fem_records.len(),3);assert_eq!(&a.doc.fem_records[..2],&frozen[..]);assert!(active(&a.doc).unwrap().is_empty());assert_eq!(a.analysis_evidence().0,"NOT_CHECKED");
}
#[test]
fn r21a_independent_regular_tet_stress_and_degenerate_refusal(){
 let p=[[0.,0.,0.],[1.,0.,0.],[0.5,3_f64.sqrt()/2.,0.],[0.5,3_f64.sqrt()/6.,(2_f64/3.).sqrt()]];
 let u=p.map(|q|[q[0]*0.001,0.,0.]);let (s,v,q)=element_calc(p,u,200000.,0.).unwrap();
 assert!(close(s[0],200.,1e-10)&&s[1..].iter().all(|v|v.abs()<1e-10));assert!(close(v,200.,1e-10));assert!(close(q,1.,1e-10));
 let mut flat=p;flat[3]=[0.5,0.2,0.];assert!(element_calc(flat,u,200000.,0.).is_err());
}
#[test]
fn r21_compact_actual_stress_limit_input_visible_and_editable(){
 for en in [false,true]{
  let(mut a,ctx)=fixture();a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};begin(&mut a,&ctx,0.001);a.sim_state.fem.as_mut().unwrap().inputs.stress_limit_mpa=0.11;
  for _ in 0..12{let _=full_frame(&mut a,&ctx,vec![]);}let o=full_frame(&mut a,&ctx,vec![]);
  let p=o.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t)if t.galley.text()=="0.110"&&s.clip_rect.contains(t.pos+t.galley.size()*0.5)=>Some(t.pos+t.galley.size()*0.5),_=>None}).expect("actual stress limit field must be visible in compact sidebar");
  let _=full_frame(&mut a,&ctx,vec![egui::Event::PointerMoved(p)]);for pressed in [true,false]{let _=full_frame(&mut a,&ctx,vec![egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
  let modifiers=egui::Modifiers{command:true,ctrl:true,..Default::default()};let _=full_frame(&mut a,&ctx,vec![egui::Event::Key{key:egui::Key::A,physical_key:Some(egui::Key::A),pressed:true,repeat:false,modifiers},egui::Event::Text("0.12".into()),egui::Event::Key{key:egui::Key::Enter,physical_key:Some(egui::Key::Enter),pressed:true,repeat:false,modifiers:Default::default()}]);
  assert!(close(a.sim_state.fem.as_ref().unwrap().inputs.stress_limit_mpa,0.12,1e-10));
  capture_context(&mut a,&ctx,if en{"R21_compact_en_limit_input"}else{"R21_compact_zh_limit_input"});
 }
}
#[test]
#[ignore="requires actual local FreeCAD Fem, Ext, scikit-fem and SciPy modules"]
fn r21a_actual_stress_quality_limits_and_legacy_evidence(){
 let(mut a,ctx)=fixture();begin(&mut a,&ctx,0.001);a.sim_state.fem.as_mut().unwrap().inputs.stress_limit_mpa=0.11;compute(&mut a,&ctx,"R21A_zh_stress_preview");
 let r=a.sim_state.fem.as_ref().unwrap().preview.clone().unwrap_or_else(||panic!("{:?}",a.sim_state.fem.as_ref().unwrap().error));let ev=r.result.element_evidence.as_ref().unwrap();
 assert!(close(ev.max_von_mises_mpa,0.1,1e-7));assert_eq!(ev.element_stress_mpa.len(),240);assert!(ev.element_stress_mpa.iter().all(|s|close(s[0],0.1,1e-7)&&s[1..].iter().all(|v|v.abs()<1e-7)));assert!(ev.min_quality>0.&&ev.min_quality<=1.);assert_eq!(ev.passed,Some(true));
 let mut corrupt=r.clone();corrupt.result.element_evidence.as_mut().unwrap().element_stress_mpa[0][0]+=0.01;corrupt.result_sha256=hash(&corrupt.result);assert!(corrupt.verify().is_err());
 let mut legacy=r.clone();legacy.input.stress_limit_mpa=0.;legacy.result.element_evidence=None;legacy.result_sha256=hash(&legacy.result);assert!(legacy.verify().is_ok());assert!(serde_json::to_value(&legacy).unwrap()["result"].get("element_evidence").is_none());
 full_click(&mut a,&ctx,"单元应力云图");capture_context(&mut a,&ctx,"R21A_zh_element_plot");a.ui_lang=UiLang::EnUs;capture_context(&mut a,&ctx,"R21A_en_stress_preview");a.ui_lang=UiLang::ZhCn;let _=full_frame(&mut a,&ctx,vec![egui::Event::PointerMoved(egui::pos2(150.,300.)),egui::Event::MouseWheel{unit:egui::MouseWheelUnit::Point,delta:egui::vec2(0.,900.),modifiers:Default::default()}]);for _ in 0..15{let _=full_frame(&mut a,&ctx,vec![]);}full_click(&mut a,&ctx,"确认FEM候选");assert_eq!(a.analysis_evidence().0,"PASS");
 begin(&mut a,&ctx,0.001);a.sim_state.fem.as_mut().unwrap().inputs.stress_limit_mpa=0.09;compute(&mut a,&ctx,"R21A_stress_review");let r2=a.sim_state.fem.as_ref().unwrap().preview.clone().unwrap();assert!(r2.result.passed);assert_eq!(r2.result.element_evidence.as_ref().unwrap().passed,Some(false));full_click(&mut a,&ctx,"确认FEM候选");assert_eq!(a.analysis_evidence().0,"REVIEW");assert!(a.analysis_completion_check().is_err());
 let b=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,doc)=unpack_ecp_bundle(&b).unwrap();let mut reopened=EngCraftDesktopApp::blank();reopened.replace_document(doc);assert_eq!(reopened.doc.fem_records,a.doc.fem_records);assert_eq!(reopened.analysis_evidence().0,"REVIEW");
 if let Ok(dir)=std::env::var("ENGOS_ACCEPTANCE_CAPTURE"){std::fs::write(std::path::Path::new(&dir).join("R21A_actual.ecp"),b).unwrap();std::fs::write(std::path::Path::new(&dir).join("R21A_actual_result.json"),serde_json::to_vec_pretty(&r).unwrap()).unwrap();}
}

#[test]
#[ignore="requires actual local FreeCAD Fem, Ext, scikit-fem and SciPy modules"]
fn r21b_actual_signed_normal_face_pressure_force_and_singular_refusal(){
 let(mut a,ctx)=fixture();let prior=a.doc.entities.clone();begin(&mut a,&ctx,0.001);
 full_click(&mut a,&ctx,"整面法向荷载");assert!(a.sim_state.fem.as_ref().unwrap().inputs.face.is_some());
 let f=a.sim_state.fem.as_mut().unwrap().inputs.face.as_mut().unwrap();f.axis=1;f.side=0;f.basis=LoadBasis::Pressure;f.value=0.2;f.fixed=false;
 compute(&mut a,&ctx,"R21B_singular_support_refused");assert!(a.sim_state.fem.as_ref().unwrap().preview.is_none());assert!(a.sim_state.fem.as_ref().unwrap().error.as_ref().unwrap().contains("singular"));assert!(a.doc.fem_records.is_empty());
 a.sim_state.fem.as_mut().unwrap().inputs.face.as_mut().unwrap().fixed=true;a.sim_state.fem.as_mut().unwrap().inputs.stress_limit_mpa=0.3;
 compute(&mut a,&ctx,"R21B_zh_y_tension");let y=a.sim_state.fem.as_ref().unwrap().preview.clone().unwrap_or_else(||panic!("{:?}",a.sim_state.fem.as_ref().unwrap().error));let f=y.result.face_evidence.as_ref().unwrap();assert_eq!(f.axis,1);assert_eq!(f.side,0);assert!(close(f.area_mm2,100000.,1e-8)&&close(f.signed_pressure_mpa,0.2,1e-10));assert!(close(y.result.force_n[1],20000.,1e-6)&&close(y.result.reaction_n[1],-20000.,1e-6)&&close(f.load_face_mean_mm[1],0.0001,1e-10));assert!(close(y.result.element_evidence.as_ref().unwrap().max_von_mises_mpa,0.2,1e-7));assert!(y.result.element_evidence.as_ref().unwrap().element_stress_mpa.iter().all(|s|close(s[1],0.2,1e-7)));
 a.ui_lang=UiLang::EnUs;capture_context(&mut a,&ctx,"R21B_en_y_tension");a.ui_lang=UiLang::ZhCn;full_click(&mut a,&ctx,"确认FEM候选");assert_eq!(a.analysis_evidence().0,"PASS");
 begin(&mut a,&ctx,0.001);full_click(&mut a,&ctx,"整面法向荷载");let f=a.sim_state.fem.as_mut().unwrap().inputs.face.as_mut().unwrap();f.axis=2;f.side=1;f.basis=LoadBasis::Force;f.value=-20000.;f.fixed=true;
 compute(&mut a,&ctx,"R21B_zh_z_compression");let z=a.sim_state.fem.as_ref().unwrap().preview.clone().unwrap_or_else(||panic!("{:?}",a.sim_state.fem.as_ref().unwrap().error));let f=z.result.face_evidence.as_ref().unwrap();assert_eq!(f.axis,2);assert_eq!(f.side,1);assert!(close(f.area_mm2,100000.,1e-8)&&close(f.signed_pressure_mpa,-0.2,1e-10));assert!(close(z.result.force_n[2],20000.,1e-6)&&close(z.result.reaction_n[2],-20000.,1e-6)&&close(f.load_face_mean_mm[2],0.0001,1e-10));assert!(z.result.element_evidence.as_ref().unwrap().element_stress_mpa.iter().all(|s|close(s[2],-0.2,1e-7)));
 let mut bad=z.clone();bad.result.face_evidence.as_mut().unwrap().area_mm2=200000.;bad.result_sha256=hash(&bad.result);assert!(bad.verify().is_err());full_click(&mut a,&ctx,"确认FEM候选");assert_eq!(a.doc.entities,prior);assert_eq!(a.doc.fem_records.len(),2);assert_eq!(a.analysis_evidence().0,"PASS");
 let b=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,doc)=unpack_ecp_bundle(&b).unwrap();let mut reopened=EngCraftDesktopApp::blank();reopened.replace_document(doc);assert_eq!(reopened.doc.fem_records,a.doc.fem_records);assert_eq!(reopened.analysis_evidence().0,"PASS");
 if let Ok(dir)=std::env::var("ENGOS_ACCEPTANCE_CAPTURE"){let p=std::path::Path::new(&dir);std::fs::write(p.join("R21B_actual.ecp"),b).unwrap();std::fs::write(p.join("R21B_y_actual.json"),serde_json::to_vec_pretty(&y).unwrap()).unwrap();std::fs::write(p.join("R21B_z_actual.json"),serde_json::to_vec_pretty(&z).unwrap()).unwrap();}
}

#[test]
#[ignore="requires actual local FreeCAD Fem, Ext, scikit-fem and SciPy modules"]
fn r21c_actual_named_cases_and_mesh_reviews_stale_report_reopen(){
 let(mut a,ctx)=fixture();
 let solve_named=|a:&mut EngCraftDesktopApp,ctx:&egui::Context,name:&str,mesh:[usize;3],nu:f64,stress:f64,capture:&str|{
  begin(a,ctx,0.001);let i=&mut a.sim_state.fem.as_mut().unwrap().inputs;i.case_name=name.into();i.mesh=mesh;i.poisson=nu;i.stress_limit_mpa=stress;i.material_basis=format!("Synthetic standard case; E200000 MPa, nu={nu}");compute(a,ctx,capture);let r=a.sim_state.fem.as_ref().unwrap().preview.clone().unwrap_or_else(||panic!("{:?}",a.sim_state.fem.as_ref().unwrap().error));full_click(a,ctx,"确认FEM候选");r
 };
 let coarse=solve_named(&mut a,&ctx,"AXIAL_NU03",[5,1,1],0.3,0.2,"R21C_coarse");let fine=solve_named(&mut a,&ctx,"AXIAL_NU03",[10,2,2],0.3,0.2,"R21C_fine");
 let other_fail=solve_named(&mut a,&ctx,"OTHER_LIMIT",[10,2,2],0.,0.05,"R21C_other_review");assert_eq!(active(&a.doc).unwrap().len(),2);assert!(!other_fail.passed());assert_eq!(a.analysis_evidence().0,"REVIEW");
 let other=solve_named(&mut a,&ctx,"OTHER_LIMIT",[10,2,2],0.,0.2,"R21C_other_pass");assert!(other.passed());assert_eq!(active(&a.doc).unwrap().len(),2);assert_eq!(a.analysis_evidence().0,"PASS");
 full_click(&mut a,&ctx,"双网格敏感性复核");let s=&mut a.sim_state.fem_mesh_review;s.coarse=Some(other.id);s.fine=Some(fine.id);s.tolerance_pct=2.;full_click(&mut a,&ctx,"预览网格复核");assert!(!a.fem_pending());
 a.sim_state.fem_mesh_review.coarse=Some(coarse.id);full_click(&mut a,&ctx,"预览网格复核");let r=a.sim_state.fem_mesh_review.candidate.as_ref().unwrap().0.clone();assert!(r.passed);assert!(close(r.displacement_delta_pct,1.025811887536,0.001));assert!(close(r.stress_delta_pct,1.700060157459,0.001));assert_eq!(a.analysis_evidence().0,"REVIEW");capture_context(&mut a,&ctx,"R21C_zh_mesh_review");a.ui_lang=UiLang::EnUs;capture_context(&mut a,&ctx,"R21C_en_mesh_review");let o=full_frame(&mut a,&ctx,vec![]);for label in ["Displacement 1.0258%","Stress 1.7001%","Limit 2.0000%"]{assert!(o.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)if t.galley.text()==label&&s.clip_rect.contains(t.pos+t.galley.size()*0.5))),"compact mesh review metric {label} must be visible");}a.ui_lang=UiLang::ZhCn;full_click(&mut a,&ctx,"取消网格复核");assert!(!a.fem_pending());assert_eq!(a.analysis_evidence().0,"PASS");
 full_click(&mut a,&ctx,"预览网格复核");full_click(&mut a,&ctx,"确认网格复核");assert_eq!(a.analysis_evidence().0,"PASS");assert_eq!(ledger(&a.doc).unwrap().reviews.len(),1);
 let finer=solve_named(&mut a,&ctx,"AXIAL_NU03",[20,4,4],0.3,0.2,"R21C_finer");assert_eq!(active(&a.doc).unwrap().len(),2);assert_eq!(a.analysis_evidence().0,"REVIEW");assert!(a.analysis_completion_check().is_err()); // previous review stale
 // The collapsible state survives in this context; if hidden reopen through actual header.
 for _ in 0..12{let _=full_frame(&mut a,&ctx,vec![]);}if crate::action_help::test_position(&ctx,"预览网格复核").is_none(){full_click(&mut a,&ctx,"双网格敏感性复核");}
 a.sim_state.fem_mesh_review.coarse=Some(fine.id);a.sim_state.fem_mesh_review.fine=Some(finer.id);a.sim_state.fem_mesh_review.tolerance_pct=2.;
 full_click(&mut a,&ctx,"预览网格复核");let r2=a.sim_state.fem_mesh_review.candidate.as_ref().unwrap().0.clone();assert!(!r2.passed);assert!(close(r2.displacement_delta_pct,1.8808438685855,0.001));assert!(close(r2.stress_delta_pct,2.363951236816,0.001));capture_context(&mut a,&ctx,"R21C_mesh_review_failed");
 a.doc.entities[0].locked_by=Some("reviewer".into());full_click(&mut a,&ctx,"确认网格复核");assert!(a.fem_pending());a.doc.entities[0].locked_by=None;full_click(&mut a,&ctx,"取消网格复核");full_click(&mut a,&ctx,"预览网格复核");
 full_click(&mut a,&ctx,"确认网格复核");assert_eq!(a.analysis_evidence().0,"REVIEW");assert!(a.analysis_completion_check().is_err());assert_eq!(a.audit_payload()["findings"].as_array().unwrap().iter().find(|f|f["code"]=="analysis").unwrap()["status"],"REVIEW");let l=ledger(&a.doc).unwrap();assert_eq!(l.current.len(),2);let frozen=l.reviews.get(&key(&finer)).unwrap().clone();
 let dir=std::env::temp_dir().join(format!("engos-fem-mesh-{}",Uuid::new_v4()));a.export_dir=dir.clone();full_click(&mut a,&ctx,"导出网格复核报告");let name=dir.join(format!("fem-mesh-review-{}.json",frozen.id));let raw=std::fs::read(&name).unwrap();let exported:MeshReview=serde_json::from_slice(&raw).unwrap();assert_eq!(exported,frozen);std::fs::write(&name,b"previous report bytes").unwrap();full_click(&mut a,&ctx,"导出网格复核报告");assert_eq!(std::fs::read(&name).unwrap(),b"previous report bytes");std::fs::remove_dir_all(dir).unwrap();
 let b=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,doc)=unpack_ecp_bundle(&b).unwrap();let mut reopened=EngCraftDesktopApp::blank();reopened.replace_document(doc);assert_eq!(reopened.doc.fem_records,a.doc.fem_records);assert_eq!(active(&reopened.doc).unwrap().len(),2);assert_eq!(reopened.analysis_evidence().0,"REVIEW");
 if let Ok(dir)=std::env::var("ENGOS_ACCEPTANCE_CAPTURE"){let p=std::path::Path::new(&dir);std::fs::write(p.join("R21C_actual.ecp"),b).unwrap();std::fs::write(p.join("R21C_mesh_review_actual.json"),raw).unwrap();}
}

}
