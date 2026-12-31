//! Z-axis open-top cylindrical tank, uniform shell and flat bottom.
//! Material quantities follow exact-nm 256-sided inscribed polygon geometry;
//! ideal circular dimensions are independently reported, not substituted.
use super::*;
use serde_json::{json,Value};
pub const VERTICAL_TANK_KEY:&str="engos.vertical_tank.v1";
pub const FACETS:usize=256;
// Fixed deterministic direction table (quarter-circle, 1e12 scale).
const QUARTER:[(i128,i128);65]=[
 (1000000000000,0),
 (999698818696,24541228523),
 (998795456205,49067674327),
 (997290456679,73564563600),
 (995184726672,98017140330),
 (992479534599,122410675199),
 (989176509965,146730474455),
 (985277642389,170961888760),
 (980785280403,195090322016),
 (975702130039,219101240157),
 (970031253195,242980179903),
 (963776065795,266712757475),
 (956940335732,290284677254),
 (949528180593,313681740399),
 (941544065183,336889853392),
 (932992798835,359895036535),
 (923879532511,382683432365),
 (914209755704,405241314005),
 (903989293123,427555093430),
 (893224301196,449611329655),
 (881921264348,471396736826),
 (870086991109,492898192230),
 (857728610000,514102744193),
 (844853565250,534997619887),
 (831469612303,555570233020),
 (817584813152,575808191418),
 (803207531481,595699304492),
 (788346427627,615231590581),
 (773010453363,634393284164),
 (757208846506,653172842954),
 (740951125355,671558954847),
 (724247082951,689540544737),
 (707106781187,707106781187),
 (689540544737,724247082951),
 (671558954847,740951125355),
 (653172842954,757208846506),
 (634393284164,773010453363),
 (615231590581,788346427627),
 (595699304492,803207531481),
 (575808191418,817584813152),
 (555570233020,831469612303),
 (534997619887,844853565250),
 (514102744193,857728610000),
 (492898192230,870086991109),
 (471396736826,881921264348),
 (449611329655,893224301196),
 (427555093430,903989293123),
 (405241314005,914209755704),
 (382683432365,923879532511),
 (359895036535,932992798835),
 (336889853392,941544065183),
 (313681740399,949528180593),
 (290284677254,956940335732),
 (266712757475,963776065795),
 (242980179903,970031253195),
 (219101240157,975702130039),
 (195090322016,980785280403),
 (170961888760,985277642389),
 (146730474455,989176509965),
 (122410675199,992479534599),
 (98017140330,995184726672),
 (73564563600,997290456679),
 (49067674327,998795456205),
 (24541228523,999698818696),
 (0,1000000000000),
];
const SCALE:i128=1_000_000_000_000;
type Point=[i128;2];
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerticalTankSpec{pub version:u32,pub diameter_mm:i64,pub height_mm:i64,pub wall_mm:i64,pub bottom_mm:i64,pub axis:String,pub ends:String,pub facets:u32,pub evidence:String}
#[derive(Debug,Clone,PartialEq)]
pub struct TankMeasures{pub polygon_material_m3:Decimal,pub polygon_capacity_m3:Decimal,pub nominal_material_m3:Decimal,pub nominal_capacity_m3:Decimal,pub material_error_pct:Decimal,pub capacity_error_pct:Decimal,pub footprint_m2:Decimal,pub surface_m2:Decimal}
fn rounded_scaled(r:i128,v:i128)->i128{let n=r*v;if n>=0{(n+SCALE/2)/SCALE}else{(n-SCALE/2)/SCALE}}
fn ring(center:i128,r:i128)->Vec<Point>{
 let mut pts=Vec::with_capacity(FACETS+1);
 for i in 0..FACETS{let (x,y)=QUARTER[i%64];let (x,y)=match i/64{0=>(x,y),1=>(-y,x),2=>(-x,-y),_=>(y,-x)};pts.push([center+rounded_scaled(r,x),center+rounded_scaled(r,y)]);}
 pts.push(pts[0]);pts
}
fn area_m2(p:&[Point])->Decimal{Decimal::from_i128_with_scale(p.windows(2).map(|w|w[0][0]*w[1][1]-w[1][0]*w[0][1]).sum::<i128>().abs(),18)/dec!(2)}
// Perimeter of stored straight segments, numerically evaluated; not circular surface.
#[allow(clippy::float_arithmetic)]
fn perimeter_m(p:&[Point])->Decimal{Decimal::from_f64(p.windows(2).map(|w|((w[1][0]-w[0][0]) as f64).hypot((w[1][1]-w[0][1]) as f64)/1e9).sum::<f64>()).unwrap_or_default().round_dp(12)}
fn point_json(p:Point)->Value{let mm=|n:i128|serde_json::from_str::<Value>(&Decimal::from_i128_with_scale(n,6).normalize().to_string()).unwrap();json!({"x":mm(p[0]),"y":mm(p[1])})}
impl VerticalTankSpec{
 pub fn validate(&self)->Result<(),String>{
  if self.version!=1||self.axis!="Z"||self.ends!="flat_bottom_open_top_no_roof"||self.facets!=FACETS as u32||self.evidence.trim().is_empty()||self.evidence.chars().count()>500{return Err("立罐需明确Z轴、平底开顶、256边及1–500字来源 / Explicit Z axis, flat bottom/open top, 256 facets and basis required".into());}
  if !(100..=100_000).contains(&self.diameter_mm)||!(100..=100_000).contains(&self.height_mm)||self.wall_mm<1||self.wall_mm>=self.diameter_mm/2+self.diameter_mm%2||self.bottom_mm<1||self.bottom_mm>=self.height_mm{return Err("外径/高100–100000mm整数；0<壁厚<半径，0<底厚<总高 / Integer mm; positive wall less than radius and bottom less than height".into());}
  Ok(())
 }
 pub fn dims(&self)->ExactDimension3D{ExactDimension3D::from_mm(self.diameter_mm.into(),self.diameter_mm.into(),self.height_mm.into())}
 fn rings(&self)->(Vec<Point>,Vec<Point>){let r=i128::from(self.diameter_mm)*500_000;(ring(r,r),ring(r,r-i128::from(self.wall_mm)*1_000_000))}
 pub fn measures(&self)->Result<TankMeasures,String>{
  self.validate()?;let (outer,inner)=self.rings();let oa=area_m2(&outer);let ia=area_m2(&inner);let h=Decimal::from(self.height_mm)/dec!(1000);let b=Decimal::from(self.bottom_mm)/dec!(1000);let r=Decimal::from(self.diameter_mm)/dec!(2000);let ri=r-Decimal::from(self.wall_mm)/dec!(1000);
  let nominal_capacity=eng_core::EXACT_PI*ri*ri*(h-b);let nominal_material=eng_core::EXACT_PI*r*r*h-nominal_capacity;
  let cap=ia*(h-b);let material=oa*h-cap;
  let error=|a:Decimal,b:Decimal|(a-b).abs()/b*dec!(100);
  let me=error(material,nominal_material);let ce=error(cap,nominal_capacity);if material<=Decimal::ZERO||cap<=Decimal::ZERO||me>dec!(0.02)||ce>dec!(0.02){return Err("256边近似误差超0.02%，拒绝计量 / Polygon approximation error exceeds 0.02%".into());}
  Ok(TankMeasures{polygon_material_m3:material,polygon_capacity_m3:cap,nominal_material_m3:nominal_material,nominal_capacity_m3:nominal_capacity,material_error_pct:me,capacity_error_pct:ce,footprint_m2:oa,surface_m2:perimeter_m(&outer)*h+perimeter_m(&inner)*(h-b)+dec!(2)*oa})
 }
 fn layers(&self)->Value{let (outer,mut inner)=self.rings();inner.reverse();let outer=outer.into_iter().map(point_json).collect::<Vec<_>>();let inner=inner.into_iter().map(point_json).collect::<Vec<_>>();json!([{"lo":0,"hi":self.bottom_mm,"area":[{"exterior":outer,"interiors":[]}]},{"lo":self.bottom_mm,"hi":self.height_mm,"area":[{"exterior":outer,"interiors":[inner]}]}])}
 pub fn apply_new(&self,e:&mut EngineeringEntity)->Result<(),String>{
  let m=self.measures()?;if e.category!=EntityCategory::MepEquipment||e.cylinder.is_some()||!e.openings.is_empty()||e.property_overrides.contains_key(VERTICAL_TANK_KEY)||e.property_overrides.contains_key("engcraft.profile.v1"){return Err("仅为新立罐生成专用层体".into());}
  e.dims=self.dims();e.property_overrides.insert(VERTICAL_TANK_KEY.into(),serde_json::to_string(self).unwrap());e.property_overrides.insert("engcraft.profile.v1".into(),self.layers().to_string());for(k,v)in [("cad.volume_m3",m.polygon_material_m3),("cad.area_m2",m.footprint_m2),("cad.surface_m2",m.surface_m2)]{e.property_overrides.insert(k.into(),v.normalize().to_string());}Ok(())
 }
 pub fn from_entity(e:&EngineeringEntity)->Result<Self,String>{
  let s:Self=serde_json::from_str(e.property_overrides.get(VERTICAL_TANK_KEY).ok_or("立罐实参缺失")?).map_err(|_|"立罐实参格式无效")?;let m=s.measures()?;
  if e.category!=EntityCategory::MepEquipment||e.dims!=s.dims()||e.cylinder.is_some()||!e.openings.is_empty(){return Err("立罐尺寸、类别或几何已变化，需重新复核 / Tank source changed".into());}
  let layers=e.property_overrides.get("engcraft.profile.v1").and_then(|v|serde_json::from_str::<Value>(v).ok());if layers.as_ref()!=Some(&s.layers()){return Err("立罐层体与明确实参不符 / Tank layers disagree".into());}
  for(k,v)in [("cad.volume_m3",m.polygon_material_m3),("cad.area_m2",m.footprint_m2),("cad.surface_m2",m.surface_m2)]{if e.property_overrides.get(k).and_then(|x|x.parse::<Decimal>().ok())!=Some(v){return Err("立罐缓存量与几何不符 / Tank cached quantity disagrees".into());}}Ok(s)
 }
}
/// Legacy name or inconsistent equipment cylinder axes: suspicion, not proof.
pub fn legacy_vertical_tank(e:&EngineeringEntity)->bool{
 !e.property_overrides.contains_key(VERTICAL_TANK_KEY)&&(e.name.starts_with("Revolved Pressure Vessel")||(e.category==EntityCategory::MepEquipment&&e.cylinder.as_ref().is_some_and(|c|e.dims.length!=c.length||e.dims.width!=c.outer_diameter||e.dims.height!=c.outer_diameter)))
}
