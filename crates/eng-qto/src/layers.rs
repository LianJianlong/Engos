//! Reconcile CAD's numerical horizontal layers against cached measurements.
//! This is an independently validated numerical calculator, not an exact
//! NURBS/B-rep solver. Decimal quantities downstream retain source precision.
#![allow(clippy::float_arithmetic)]
use eng_bim::EngineeringEntity;
use geo::{Area,BooleanOps,BoundingRect,MultiPolygon,Validation};
use rust_decimal::Decimal;
use serde::Deserialize;

#[derive(Deserialize)]
struct Layer{lo:f64,hi:f64,area:MultiPolygon<f64>}
const MAX:f64=10_000_000.;
const TOL:f64=0.002;

pub(crate) fn verify(e:&EngineeringEntity)->Result<(),String>{
    let s=e.property_overrides.get("engcraft.profile.v1").ok_or("原始CAD层体缺失")?;
    if s.len()>8_000_000{return Err("CAD层体超过8MB".into())}
    let layers:Vec<Layer>=serde_json::from_str(s).map_err(|_|"CAD层体无法解析")?;
    if layers.is_empty()||layers.len()>128{return Err("CAD层体为空或超128层".into())}
    let mut previous=0.;let mut xmin=f64::INFINITY;let mut ymin=xmin;let mut xmax=f64::NEG_INFINITY;let mut ymax=xmax;
    let mut vertices=0usize;let mut volume=0.;
    let mut lateral=0.;
    for l in &layers{
        if !l.lo.is_finite()||!l.hi.is_finite()||l.lo<0.||l.hi<=l.lo||l.hi>MAX||l.lo<previous-1e-6{return Err("CAD层高非有限、重叠或越界".into())}
        let b=l.area.bounding_rect().ok_or("CAD层体无截面")?;
        if l.area.0.is_empty()||!l.area.unsigned_area().is_finite()||l.area.unsigned_area()<=0.{return Err("CAD层体截面无效".into())}
        for p in &l.area.0{for ring in std::iter::once(p.exterior()).chain(p.interiors()){
            vertices+=ring.0.len();if vertices>50_000||ring.0.len()<4||ring.0.first()!=ring.0.last()||ring.0.iter().any(|q|!q.x.is_finite()||!q.y.is_finite()||q.x.abs()>MAX||q.y.abs()>MAX){return Err("CAD截面闭合、坐标或点数不合法".into())}
            lateral+=ring.0.windows(2).map(|w|(w[1].x-w[0].x).hypot(w[1].y-w[0].y)).sum::<f64>()*(l.hi-l.lo);
        }}
        if !l.area.is_valid(){return Err("CAD层体截面自交/拓扑无效".into())}
        volume+=l.area.unsigned_area()*(l.hi-l.lo);previous=l.hi;
        xmin=xmin.min(b.min().x);ymin=ymin.min(b.min().y);xmax=xmax.max(b.max().x);ymax=ymax.max(b.max().y);
    }
    let dims=[e.dims.length,e.dims.width,e.dims.height].map(|d|d.as_nm() as f64/1e6);
    if xmin.abs()>TOL||ymin.abs()>TOL||(xmax-dims[0]).abs()>TOL||(ymax-dims[1]).abs()>TOL||(previous-dims[2]).abs()>TOL||layers[0].lo.abs()>TOL{return Err("CAD原轮廓与实体尺寸不一致".into())}
    let calculated=std::panic::catch_unwind(||{
        let mut footprint=MultiPolygon(vec![]);let mut surface=lateral;
        for (i,l) in layers.iter().enumerate(){
            footprint=footprint.union(&l.area);
            for j in [i.checked_sub(1),Some(i+1)]{
                surface+=match j.and_then(|k|layers.get(k)){Some(adj) if adj.hi==l.lo||adj.lo==l.hi=>l.area.difference(&adj.area).unsigned_area(),_=>l.area.unsigned_area()};
            }
        }
        [volume/1e9,footprint.unsigned_area()/1e6,surface/1e6]
    }).map_err(|_|"CAD数值布尔验核失败")?;
    for (i,k) in ["cad.volume_m3","cad.area_m2","cad.surface_m2"].into_iter().enumerate(){
        let cached=e.property_overrides.get(k).and_then(|v|v.parse::<Decimal>().ok()).filter(|v|*v>Decimal::ZERO).ok_or("CAD派生量缺失或无效")?;
        let n=cached.to_string().parse::<f64>().map_err(|_|"缓存量超界")?;
        if !calculated[i].is_finite()||calculated[i]<=0.||(n-calculated[i]).abs()>1e-12_f64.max(calculated[i].abs()*1e-8){return Err(format!("CAD原始轮廓与 {k} 缓存数量不一致"))}
    }
    Ok(())
}

pub(crate) fn verify_rectangular_prism(e:&EngineeringEntity)->Result<(),String>{
    verify(e)?;let layers:Vec<Layer>=serde_json::from_str(e.property_overrides.get("engcraft.profile.v1").ok_or("CAD层体缺失")?).map_err(|_|"CAD层体无法解析")?;
    if layers.len()!=1||layers[0].area.0.len()!=1{return Err("NRM2首批CAD仅支持单层矩形实心棱柱".into());}
    let l=&layers[0];let poly=&l.area.0[0];let ring=&poly.exterior().0;
    if !poly.interiors().is_empty()||ring.len()!=5||l.lo.abs()>TOL{return Err("NRM2首批CAD仅支持单层矩形实心棱柱".into());}
    let w=e.dims.length.as_nm() as f64/1e6;let h=e.dims.width.as_nm() as f64/1e6;let z=e.dims.height.as_nm() as f64/1e6;
    if (l.hi-z).abs()>TOL{return Err("CAD矩形高度不一致".into());}
    let corners=[(0.,0.),(w,0.),(w,h),(0.,h)];if corners.iter().any(|(x,y)|!ring[..4].iter().any(|p|(p.x-x).abs()<=TOL&&(p.y-y).abs()<=TOL)){return Err("CAD真实轮廓不是世界轴向矩形".into());}Ok(())
}
