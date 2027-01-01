//! Verified-runtime BRep evidence for explicitly representable native geometry.
//! A shape digest is not itself a geometry validator: creation and live kernel
//! readback are required by the desktop adapter before this record is committed.
use super::EngineeringEntity;
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use uuid::Uuid;
pub const KERNEL_BREP_KEY:&str="engos.freecad.brep.v1";
fn hash(bytes:&[u8])->String{format!("{:x}",Sha256::digest(bytes))}
fn sha(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())}
/// Stable fingerprint of the exact native representation only, independent of
/// names, tags, prices, locks and external artifact bytes.
pub fn kernel_native_geometry_sha(e:&EngineeringEntity)->String{
 let keys=["engcraft.profile.v1","cad.volume_m3","cad.area_m2","cad.surface_m2"];
 let profile=keys.map(|k|(k,e.property_overrides.get(k)));
 // New orthogonal-profile provenance participates in the fingerprint. Preserve
 // the byte-identical historical XY digest for all prior published entities.
 if e.property_overrides.contains_key("cad.source_sketch_plane")||e.property_overrides.contains_key("cad.source_sketch_plane_offset_mm"){
 let source=["cad.source_sketch_plane","cad.source_sketch_plane_offset_mm","cad.source_sketch_xy_frame"].map(|k|(k,e.property_overrides.get(k)));
 hash(&serde_json::to_vec(&(&e.origin,&e.dims,&e.cylinder,&e.openings,profile,source)).expect("native geometry and plane serializable"))
 }else{hash(&serde_json::to_vec(&(&e.origin,&e.dims,&e.cylinder,&e.openings,profile)).expect("native geometry serializable"))}
}
/// Actual tessellation of the persisted, reopened BRep; display only. All
/// coordinates use decimal strings to preserve exact JSON roundtrip identity.
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub struct KernelDisplayMesh{pub schema:u32,pub deflection_mm:String,pub points_mm:Vec<[String;3]>,pub triangles:Vec<[usize;3]>,pub approx_volume_mm3:String,pub sha256:String}
impl KernelDisplayMesh{
 pub fn verified_points(&self,e:&EngineeringEntity,exact_volume:f64)->Result<Vec<[f64;3]>,String>{
  if self.schema!=1||self.points_mm.len()<4||self.points_mm.len()>12000||self.triangles.len()<4||self.triangles.len()>24000||!sha(&self.sha256)||hash(&serde_json::to_vec(&(&self.deflection_mm,&self.points_mm,&self.triangles,&self.approx_volume_mm3)).map_err(|e|e.to_string())?)!=self.sha256{return Err("BRep display mesh identity or digest invalid".into());}
  let tol=self.deflection_mm.parse::<f64>().map_err(|_|"invalid deflection")?;let approximate=self.approx_volume_mm3.parse::<f64>().map_err(|_|"invalid display volume")?;if !tol.is_finite()||tol<=0.||tol>0.05||!approximate.is_finite()||approximate<=0.{return Err("BRep display mesh tolerance/volume invalid".into());}
  let dims=[e.dims.length,e.dims.width,e.dims.height].map(|v|v.as_nm()as f64/1e6);let mut points=Vec::with_capacity(self.points_mm.len());
  for p in &self.points_mm{let q=[p[0].parse::<f64>().map_err(|_|"invalid vertex")?,p[1].parse::<f64>().map_err(|_|"invalid vertex")?,p[2].parse::<f64>().map_err(|_|"invalid vertex")?];if q.iter().zip(dims).any(|(v,d)|!v.is_finite()||*v < -0.00001||*v>d+0.00001){return Err("BRep display vertices outside verified source bounds".into());}points.push(q);}
  let mut v=0.;for t in &self.triangles{if t.iter().any(|i|*i>=points.len())||t[0]==t[1]||t[1]==t[2]||t[0]==t[2]{return Err("BRep display face connectivity invalid".into());}let [a,b,c]=t.map(|i|points[i]);let u=[b[0]-a[0],b[1]-a[1],b[2]-a[2]];let w=[c[0]-a[0],c[1]-a[1],c[2]-a[2]];let area=[u[1]*w[2]-u[2]*w[1],u[2]*w[0]-u[0]*w[2],u[0]*w[1]-u[1]*w[0]];if area.iter().map(|x|x*x).sum::<f64>()<=1e-22{return Err("BRep display face degenerate".into());}v+=(a[0]*(b[1]*c[2]-b[2]*c[1])+a[1]*(b[2]*c[0]-b[0]*c[2])+a[2]*(b[0]*c[1]-b[1]*c[0]))/6.;}
  let v=v.abs();if !v.is_finite()||(v-approximate).abs()>1e-6_f64.max(v*1e-8)||(v-exact_volume).abs()>1e-6_f64.max(exact_volume*0.005){return Err("BRep display mesh approximate volume mismatch".into());}Ok(points)
 }
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub struct KernelBrepEvidence{
 pub schema:u32,pub operation:String,pub backend_version:String,pub occt_version:String,pub source_sketch_uuid:Uuid,pub source_sketch_version:u64,pub source_sha256:String,pub native_geometry_sha256:String,pub request_id:Uuid,
 pub brep:String,pub brep_sha256:String,pub solid_count:usize,pub valid:bool,pub profile_area_mm2:f64,pub volume_mm3:f64,pub surface_mm2:f64,pub bounds_mm:[f64;6],pub brep_readback_mm3:f64,
 #[serde(default,skip_serializing_if="Option::is_none")]pub display_mesh:Option<KernelDisplayMesh>,
}
impl KernelBrepEvidence{
 pub fn from_entity(e:&EngineeringEntity)->Result<Option<Self>,String>{let Some(raw)=e.property_overrides.get(KERNEL_BREP_KEY)else{return Ok(None)};if raw.len()>2*1024*1024{return Err("BRep evidence exceeds storage limit".into());}let v:Self=serde_json::from_str(raw).map_err(|_|"invalid FreeCAD BRep evidence")?;v.validate(e)?;Ok(Some(v))}
 pub fn validate(&self,e:&EngineeringEntity)->Result<(),String>{
  if self.schema!=1||!matches!(self.operation.as_str(),"part_extrude"|"part_revolve_x")||self.backend_version.is_empty()||self.backend_version.len()>64||self.occt_version.is_empty()||self.occt_version.len()>64||self.source_sketch_uuid.is_nil()||self.source_sketch_version==0||self.request_id.is_nil()||!sha(&self.source_sha256)||self.native_geometry_sha256!=kernel_native_geometry_sha(e)||!sha(&self.brep_sha256)||self.brep.is_empty()||self.brep.len()>1024*1024||hash(self.brep.as_bytes())!=self.brep_sha256||self.solid_count!=1||!self.valid{return Err("FreeCAD BRep evidence identity, digest or geometry changed".into());}
  if e.property_overrides.get("cad.source_sketch_id").and_then(|v|Uuid::parse_str(v).ok())!=Some(self.source_sketch_uuid)||e.property_overrides.get("cad.source_sketch_version").and_then(|v|v.parse::<u64>().ok())!=Some(self.source_sketch_version){return Err("FreeCAD BRep source sketch identity/version mismatch".into());}
  if let Some(plane)=e.property_overrides.get("cad.source_sketch_plane"){if !matches!(plane.as_str(),"XZ"|"YZ")||self.operation!="part_extrude"||e.property_overrides.get("cad.source_sketch_plane_offset_mm").and_then(|v|v.parse::<f64>().ok()).is_none_or(|v|!v.is_finite()||v.abs()>1e7){return Err("FreeCAD BRep orthogonal sketch plane evidence invalid".into());}}
  if self.operation=="part_extrude"&&(e.cylinder.is_some()||!e.openings.is_empty()||!e.property_overrides.contains_key("engcraft.profile.v1"))||self.operation=="part_revolve_x"&&(e.cylinder.is_none()||!e.openings.is_empty()||e.property_overrides.contains_key("engcraft.profile.v1")){return Err("FreeCAD BRep does not match supported native representation".into());}
  if [self.profile_area_mm2,self.volume_mm3,self.surface_mm2,self.brep_readback_mm3].iter().any(|v|!v.is_finite()||*v<=0.)||self.bounds_mm.iter().any(|v|!v.is_finite())||(self.brep_readback_mm3-self.volume_mm3).abs()>1e-6_f64.max(self.volume_mm3*1e-8){return Err("FreeCAD BRep physical evidence invalid".into());}
  let mm=|x:eng_core::FixedLength|x.as_nm()as f64/1e6;let [x,y,z]=[e.origin.x,e.origin.y,e.origin.z].map(mm);let [l,w,h]=[e.dims.length,e.dims.width,e.dims.height].map(mm);let expected=[x,y,z,x+l,y+w,z+h];if self.bounds_mm.iter().zip(expected).any(|(a,b)|(*a-b).abs()>0.00001_f64.max(b.abs()*1e-10)){return Err("FreeCAD BRep bounds differ from native source".into());}
  let canonical=if let Some(c)=&e.cylinder{let r=mm(c.outer_diameter)/2.;let t=mm(c.wall_thickness);if t<0.||t>r||c.length!=e.dims.length||c.outer_diameter!=e.dims.width||c.outer_diameter!=e.dims.height{return Err("FreeCAD BRep cylinder dimensions mismatch".into());}let inner=if t==0.{0.}else{r-t};std::f64::consts::PI*(r*r-inner*inner)*mm(c.length)}else{e.property_overrides.get("cad.volume_m3").and_then(|v|v.parse::<f64>().ok()).ok_or("FreeCAD BRep missing native layer quantity")?*1e9};
  if !canonical.is_finite()||(canonical-self.volume_mm3).abs()>0.001_f64.max(canonical*1e-8){return Err("FreeCAD BRep native material volume differs".into());}Ok(())
 }
}
