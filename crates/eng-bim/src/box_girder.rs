//! Explicit, bounded X-axis open-ended uniform rectangular hollow section.
//! No inference of historical wall thickness, prestressing, webs, caps or diaphragms.
use super::*;
use serde_json::{json,Value};
pub const BOX_GIRDER_KEY:&str="engos.box_girder.v1";
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoxGirderSpec{pub version:u32,pub length_mm:i64,pub width_mm:i64,pub height_mm:i64,pub wall_mm:i64,pub axis:String,pub ends:String,pub evidence:String}
impl BoxGirderSpec{
 pub fn validate(&self)->Result<(),String>{
  if self.version!=1||self.axis!="X"||self.ends!="open_no_end_plates"||self.evidence.trim().is_empty()||self.evidence.chars().count()>500{return Err("箱梁需明确X轴、开口两端及1–500字来源 / Explicit X axis, open ends and 1–500 character basis required".into());}
  if ![self.length_mm,self.width_mm,self.height_mm,self.wall_mm].into_iter().all(|n|(1..=1_000_000).contains(&n))||2*self.wall_mm>=self.width_mm.min(self.height_mm){return Err("箱梁尺寸须为1–1000000mm整数，壁厚>0且小于宽高一半 / Integer mm dimensions; wall less than half both sides".into());}
  Ok(())
 }
 pub fn dims(&self)->ExactDimension3D{ExactDimension3D::from_mm(self.length_mm.into(),self.width_mm.into(),self.height_mm.into())}
 pub fn section_m2(&self)->Decimal{let [w,h,t]=[self.width_mm,self.height_mm,self.wall_mm].map(Decimal::from);(w*h-(w-dec!(2)*t)*(h-dec!(2)*t))/dec!(1000000)}
 pub fn volume_m3(&self)->Decimal{self.section_m2()*Decimal::from(self.length_mm)/dec!(1000)}
 pub fn footprint_m2(&self)->Decimal{Decimal::from(self.length_mm)*Decimal::from(self.width_mm)/dec!(1000000)}
 pub fn surface_m2(&self)->Decimal{let [l,w,h,t]=[self.length_mm,self.width_mm,self.height_mm,self.wall_mm].map(Decimal::from);(dec!(2)*l*(w+h+w+h-dec!(4)*t))/dec!(1000000)+dec!(2)*self.section_m2()}
 fn layers(&self)->Value{
  let (l,w,h,t)=(self.length_mm,self.width_mm,self.height_mm,self.wall_mm);
  let rect=|a:i64,b:i64|json!({"exterior":[{"x":0,"y":a},{"x":l,"y":a},{"x":l,"y":b},{"x":0,"y":b},{"x":0,"y":a}],"interiors":[]});
  json!([{"lo":0,"hi":t,"area":[rect(0,w)]},{"lo":t,"hi":h-t,"area":[rect(0,t),rect(w-t,w)]},{"lo":h-t,"hi":h,"area":[rect(0,w)]}])
 }
 pub fn apply_new(&self,e:&mut EngineeringEntity)->Result<(),String>{
  self.validate()?;
  if e.category!=EntityCategory::BimBeam||e.cylinder.is_some()||!e.openings.is_empty()||e.property_overrides.contains_key(BOX_GIRDER_KEY)||e.property_overrides.contains_key("engcraft.profile.v1"){return Err("只能为新建矩形箱梁生成专用层体".into());}
  e.dims=self.dims();e.property_overrides.insert(BOX_GIRDER_KEY.into(),serde_json::to_string(self).unwrap());
  e.property_overrides.insert("engcraft.profile.v1".into(),self.layers().to_string());
  for(k,v)in [("cad.volume_m3",self.volume_m3()),("cad.area_m2",self.footprint_m2()),("cad.surface_m2",self.surface_m2())]{e.property_overrides.insert(k.into(),v.normalize().to_string());}Ok(())
 }
 pub fn from_entity(e:&EngineeringEntity)->Result<Self,String>{
  let s:Self=serde_json::from_str(e.property_overrides.get(BOX_GIRDER_KEY).ok_or("箱梁实参缺失")?).map_err(|_|"箱梁实参格式无效")?;s.validate()?;
  if e.category!=EntityCategory::BimBeam||e.dims!=s.dims()||e.cylinder.is_some()||!e.openings.is_empty(){return Err("箱梁尺寸、类别或几何已变化，需重新复核 / Box girder source changed".into());}
  let layers=e.property_overrides.get("engcraft.profile.v1").and_then(|v|serde_json::from_str::<Value>(v).ok());if layers.as_ref()!=Some(&s.layers()){return Err("箱梁层体与壁厚依据不符 / Box girder layers do not match specification".into());}
  for(k,v)in [("cad.volume_m3",s.volume_m3()),("cad.area_m2",s.footprint_m2()),("cad.surface_m2",s.surface_m2())]{if e.property_overrides.get(k).and_then(|x|x.parse::<Decimal>().ok())!=Some(v){return Err("箱梁缓存量与截面不符 / Box girder cached quantity disagrees".into());}}Ok(s)
 }
}
/// A remaining legacy marker is suspicion, not proof: never assign guessed thickness.
pub fn legacy_box_girder(e:&EngineeringEntity)->bool{
 !e.property_overrides.contains_key(BOX_GIRDER_KEY)&&e.category==EntityCategory::BimBeam&&(e.name.starts_with("Prestressed Box Girder")||e.assembly_group=="Bridge-Super")
}
