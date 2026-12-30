//! Narrow phase for validated horizontal layered polygon solids.
//! Plain axis-aligned solid boxes use exact fixed integer intersections.
//! All other shapes remain conservative AABB candidates; no false exact label.
#![allow(clippy::float_arithmetic)]
use eng_bim::{EngineeringEntity,EntityCategory};
use eng_core::{ExactBBox3D,FixedLength};
use geo::{Area,BooleanOps,BoundingRect,MapCoords,MultiPolygon,Rect,Validation,Distance,Euclidean};
use rust_decimal::{Decimal,MathematicalOps,prelude::FromPrimitive};
use rust_decimal_macros::dec;
use serde::{Deserialize,Serialize};

#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize,Default)]
pub enum SpatialBasis { ExactSolidBoxes, LayeredPolygon, #[default] BoundsOnly }
impl SpatialBasis{
    pub fn label(self)->&'static str{match self{Self::ExactSolidBoxes=>"实心长方体精确i128",Self::LayeredPolygon=>"层体轮廓数值几何",Self::BoundsOnly=>"包围盒候选（未证实）"}}
}
#[derive(Debug,Clone,Serialize,Deserialize)]
pub struct SpatialPair {
    pub basis:SpatialBasis,
    /// true overlap if geometry evaluated; for BoundsOnly an upper bound.
    pub overlap_volume_m3:Decimal,
    /// Minimum geometric separation or conservative bounding-box LOWER bound.
    pub clearance_mm:Decimal,
    pub detail:String,
}
#[derive(Clone,Deserialize)]
struct Layer{lo:f64,hi:f64,area:MultiPolygon<f64>}
const TOL_MM:f64=0.002;
const MAX_MM:f64=10_000_000.;
fn mm(v:FixedLength)->f64{v.as_nm() as f64/1e6}
fn stale(e:&EngineeringEntity)->bool{
    ["cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|e.property_overrides.get(*k).is_some_and(|v|v=="true"))
}
/// Only explicitly representable rectangular solids (not outer equipment envelope).
pub fn is_plain_solid_box(e:&EngineeringEntity)->bool{
    matches!(e.category,EntityCategory::BimBeam|EntityCategory::BimColumn|EntityCategory::BimSlab|EntityCategory::BimWall|EntityCategory::SketchExtrusion)
    && !e.is_reference_geometry()&&!stale(e)&&e.cylinder.is_none()&&e.openings.is_empty()&&!["engcraft.profile.v1","engos.reference.mesh","cad.volume_m3","cad.area_m2","cad.surface_m2"].iter().any(|k|e.property_overrides.contains_key(*k))
    && [e.dims.length,e.dims.width,e.dims.height].iter().all(|d|(1..=10_000_000_000_000).contains(&d.as_nm()))
    && bounds(e).is_some()
}
fn box_gap(a:&ExactBBox3D,b:&ExactBBox3D)->Decimal{
    let (x,y,z)=a.axis_gap(b);
    // Decimal squared values, no integer multiplication overflow.
    let [x,y,z]=[x,y,z].map(|v|v.to_decimal_mm());(x*x+y*y+z*z).sqrt().unwrap_or(Decimal::ZERO)
}
fn bounds(e:&EngineeringEntity)->Option<ExactBBox3D>{
    if [e.dims.length,e.dims.width,e.dims.height].iter().any(|d|d.as_nm()<=0||d.as_nm()>10_000_000_000_000){return None;}
    let b=ExactBBox3D::from_origin_and_dims(e.origin,e.dims).ok()?;
    // Bound world coordinates before subtraction and Decimal squares.
    if [b.min.x,b.min.y,b.min.z,b.max.x,b.max.y,b.max.z].iter().any(|v|!(-10_000_000_000_000_000..=10_000_000_000_000_000).contains(&v.as_nm())){return None;}
    Some(b)
}
fn layers(e:&EngineeringEntity)->Result<Vec<Layer>,String>{
    if e.is_reference_geometry(){return Err("参照几何仅包围盒候选 / Reference geometry: bounds only".into());}
    let d=[e.dims.length,e.dims.width,e.dims.height].map(mm);
    if d.iter().any(|v|!v.is_finite()||*v<0.01||*v>MAX_MM)||stale(e)||e.cylinder.is_some()||!e.openings.is_empty()||e.property_overrides.contains_key("engos.reference.mesh"){return Err("几何陈旧、原生圆柱/洞口、网格或超出层体数值范围".into());}
    if is_plain_solid_box(e){return Ok(vec![Layer{lo:0.,hi:d[2],area:MultiPolygon(vec![Rect::new((0.,0.),(d[0],d[1])).to_polygon()])}]);}
    let raw=e.property_overrides.get("engcraft.profile.v1").ok_or("仅外包尺寸，无可核验实体轮廓")?;
    if raw.len()>8_000_000{return Err("轮廓过大，需独立几何内核".into());}
    let ls:Vec<Layer>=serde_json::from_str(raw).map_err(|_|"层体数据不可解析")?;
    if ls.is_empty()||ls.len()>128{return Err("无有效层体或层数超过128".into());}
    let mut prev=0.;let mut xmin=f64::INFINITY;let mut ymin=xmin;let mut xmax=f64::NEG_INFINITY;let mut ymax=xmax;
    let mut count=0usize;let mut volume=0.;
    for l in &ls{
        let r=l.area.bounding_rect().ok_or("层体无截面")?;
        if !l.lo.is_finite()||!l.hi.is_finite()||l.lo<0.||l.hi>MAX_MM||l.hi<=l.lo||l.lo<prev||!l.area.unsigned_area().is_finite()||l.area.unsigned_area()<=0.{return Err("层高或截面无效/重叠".into());}
        for p in &l.area.0{
            for ring in std::iter::once(p.exterior()).chain(p.interiors()){
                count+=ring.0.len();
                if count>50_000||ring.0.len()<4||ring.0.first()!=ring.0.last()||ring.0.iter().any(|q|!q.x.is_finite()||!q.y.is_finite()||q.x.abs()>MAX_MM||q.y.abs()>MAX_MM){return Err("截面点数、闭合或坐标不符合范围".into());}
            }
        }
        if !l.area.is_valid(){return Err("截面拓扑不合法".into());}
        prev=l.hi;xmin=xmin.min(r.min().x);xmax=xmax.max(r.max().x);ymin=ymin.min(r.min().y);ymax=ymax.max(r.max().y);
        volume+=l.area.unsigned_area()*(l.hi-l.lo);
    }
    if xmin.abs()>TOL_MM||ymin.abs()>TOL_MM||(xmax-d[0]).abs()>TOL_MM||(ymax-d[1]).abs()>TOL_MM||(prev-d[2]).abs()>TOL_MM||ls[0].lo.abs()>TOL_MM{return Err("轮廓外界与工程尺寸不一致".into());}
    if let Some(raw)=e.property_overrides.get("cad.volume_m3"){
        let stored=raw.parse::<f64>().map_err(|_|"净体积记录损坏")?;
        if !stored.is_finite()||(stored-volume/1e9).abs()>1e-8_f64.max(volume/1e9*1e-8){return Err("轮廓与净体积记录不一致".into());}
    }
    Ok(ls)
}
/// Separate spatial geometry from time status. Numerical layer comparison
/// operates in relative coordinates in mm; exact boxes use fixed i128.
pub fn pair(a:&EngineeringEntity,b:&EngineeringEntity)->SpatialPair{
    let Some(ba)=bounds(a)else{return SpatialPair{basis:SpatialBasis::BoundsOnly,overlap_volume_m3:Decimal::ZERO,clearance_mm:Decimal::ZERO,detail:"A外界无效，不能判定".into()};};
    let Some(bb)=bounds(b)else{return SpatialPair{basis:SpatialBasis::BoundsOnly,overlap_volume_m3:Decimal::ZERO,clearance_mm:Decimal::ZERO,detail:"B外界无效，不能判定".into()};};
    let v=ba.intersection(&bb).map(|p|p.volume_m3()).unwrap_or_default();
    let gap=box_gap(&ba,&bb);
    if is_plain_solid_box(a)&&is_plain_solid_box(b){return SpatialPair{basis:SpatialBasis::ExactSolidBoxes,overlap_volume_m3:v,clearance_mm:gap,detail:"实体为实心长方体；纳米整数边界，相交体积按固定尺寸；净距Decimal平方根，相切非体积干涉".into()};}
    let fallback=|reason:String|SpatialPair{basis:SpatialBasis::BoundsOnly,overlap_volume_m3:v,clearance_mm:gap,detail:reason};
    // For non-overlapping far boxes no need for expensive narrow phase for clash,
    // but clearance reports use true layers when supported.
    let (la,lb)=match (layers(a),layers(b)){(Ok(x),Ok(y))=>(x,y),(Err(e),_)|(_,Err(e))=>return fallback(e)};
    if la.len().saturating_mul(lb.len())>1024{return fallback("层体配对超过本阶段数值预算，保留包围盒候选".into());}
    let delta=[(b.origin.x,a.origin.x),(b.origin.y,a.origin.y),(b.origin.z,a.origin.z)].map(|(x,y)|x.checked_sub(y).ok().map(mm));
    let [Some(dx),Some(dy),Some(dz)]=delta else{return fallback("相对坐标溢出".into())};
    if [dx,dy,dz].iter().any(|v|v.abs()>MAX_MM){return fallback("相对坐标超出数值层体范围".into());}
    // Avoid unbounded pair operations. Invalid polygon algorithm failures stay unresolved.
    let res=std::panic::catch_unwind(||{
        let mut vol=0.;let mut near=f64::INFINITY;
        for aa in &la{for b in &lb{
            let lo=b.lo+dz;let hi=b.hi+dz;
            let zp=aa.hi.min(hi)-aa.lo.max(lo);
            let translated=b.area.map_coords(|c|geo::Coord{x:c.x+dx,y:c.y+dy});
            let xy=Euclidean.distance(&aa.area,&translated);
            near=near.min(xy.hypot((-zp).max(0.)));
            if zp>0.&&xy<=TOL_MM{
                vol+=aa.area.intersection(&translated).unsigned_area()*zp;
            }
        }}
        (vol,near)
    });
    let Ok((vol,near))=res else{return fallback("数值布尔运算失败，保留候选".into());};
    if !vol.is_finite()||!near.is_finite()||vol<0.||near<0.{return fallback("非有限几何结果".into());}
    // Near-coincident layer interfaces are unresolved rather than claiming exact
    // absence. A positive computed intersection remains a numerical result.
    if vol<=1e-3&&near<=TOL_MM&&v>Decimal::ZERO{return fallback("层体相切/微小重合在0.002mm数值容差内，需复核".into());}
    if vol/1e9>v.to_string().parse::<f64>().unwrap_or(0.)+1e-8{return fallback("层体相交量与包围盒上界矛盾".into());}
    let Some(volume)=Decimal::from_f64(vol/1e9)else{return fallback("数值相交体积超界".into());};
    let Some(clear)=Decimal::from_f64(near)else{return fallback("数值净距超界".into());};
    SpatialPair{basis:SpatialBasis::LayeredPolygon,overlap_volume_m3:volume.round_dp(12),clearance_mm:clear.round_dp(6),detail:"横向层体多边形交集×重叠高度；相对毫米坐标，0.002mm数值判据；非精确曲面/B-rep".into()}
}

pub fn valid_bounds(e:&EngineeringEntity)->bool{
    if bounds(e).is_none()||stale(e){return false;}
    if e.property_overrides.contains_key("engcraft.profile.v1"){return layers(e).is_ok();}
    // A cached CAD measurement with no underlying profile cannot independently
    // establish its geometry. Reference meshes remain conservative envelopes.
    !["cad.volume_m3","cad.area_m2","cad.surface_m2"].iter().any(|k|e.property_overrides.contains_key(*k))
}
pub(crate) fn aabb_candidate(a:&EngineeringEntity,b:&EngineeringEntity)->Option<ExactBBox3D>{
    bounds(a)?.intersection(&bounds(b)?)
}

/// Exact opposing bounding faces of verified solid rectangular components.
/// Match by entity UUID and fixed global axis; not arbitrary topology or a
/// general rigid-body solver. Require positive projected overlap on both other axes.
pub fn axis_mate_check(a:&EngineeringEntity,b:&EngineeringEntity,m:&eng_bim::AxisMate)->Result<Decimal,String>{
    if a.id==b.id||m.face>5||m.gap_mm<Decimal::ZERO||m.gap_mm>dec!(1000000000){return Err("轴向配合参数或引用不合法".into());}
    if !is_plain_solid_box(a)||!is_plain_solid_box(b){return Err("轴向面配合仅适用已验证实心长方体；轮廓/圆管/设备需独立面引用".into());}
    let ba=a.bbox();let bb=b.bbox();
    let ax=m.face as usize/2;
    let low=|p:ExactBBox3D|[p.min.x,p.min.y,p.min.z];
    let high=|p:ExactBBox3D|[p.max.x,p.max.y,p.max.z];
    for i in 0..3{if i!=ax&&high(ba)[i].min(high(bb)[i])<=low(ba)[i].max(low(bb)[i]){return Err("两配合面在其他两轴没有正投影重叠".into());}}
    let actual=if m.face%2==0{low(ba)[ax].checked_sub(high(bb)[ax])}else{low(bb)[ax].checked_sub(high(ba)[ax])}.map_err(|e|e.to_string())?;
    let target=FixedLength::from_decimal_mm(m.gap_mm).map_err(|e|e.to_string())?;
    if target.to_decimal_mm()!=m.gap_mm{return Err("偏移精度必须为整数纳米".into());}
    if actual!=target{return Err(format!("实际轴向间隔 {} mm，要求 {} mm；配合待复核",actual.to_decimal_mm(),m.gap_mm));}
    Ok(actual.to_decimal_mm())
}
