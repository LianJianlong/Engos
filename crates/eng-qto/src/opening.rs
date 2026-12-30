//! Native through-rectangular opening measurement. No blanket standard claim.
//! CAD layer holes are already measured in the layer body and must never be subtracted again.
use eng_bim::{EngineeringEntity,EntityCategory};
use eng_core::{FixedLength,OpeningOrientation};
use serde::{Deserialize,Serialize};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::collections::BTreeSet;

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct OpeningTakeoff{
    pub opening_id:String,pub orientation:OpeningOrientation,pub orientation_basis:String,
    pub width_m:Decimal,pub face_height_or_width_m:Decimal,pub x_offset_m:Decimal,pub face_offset_m:Decimal,
    pub actual_depth_m:Decimal,pub area_m2:Decimal,pub actual_volume_m3:Decimal,
    pub commercial_area_m2:Decimal,pub commercial_volume_m3:Decimal,
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct OpeningRule{
    pub id:String,pub version:u32,pub name:String,pub source:String,pub threshold_m2:Decimal,pub confirmed:bool,
}
/// Compatibility assumption restricted to the legacy native wall. Slab uses
/// net-all-openings project assumption. Neither is asserted as NRM2.
pub fn rule_for(e:&EngineeringEntity)->Result<OpeningRule,String>{
    let choice=e.property_overrides.get("qto.opening_rule").map(String::as_str);
    let default=if e.category==EntityCategory::BimWall{"legacy-wall-0.50"}else{"net-all"};
    let evidence=e.property_overrides.get("qto.opening_rule_source").map(|v|v.trim()).filter(|v|!v.is_empty()&&v.chars().count()<=500);
    let confirmed=choice.is_some()&&evidence.is_some();let source=evidence.unwrap_or("未确认项目假设（兼容旧工程），不作NRM2规范合规声明");
    match choice.unwrap_or(default){
        "legacy-wall-0.50" if e.category==EntityCategory::BimWall=>Ok(OpeningRule{id:"legacy-wall-0.50".into(),version:1,name:"原生墙项目假设：面积≥0.50m²才商业扣减".into(),source:source.into(),threshold_m2:dec!(0.50),confirmed}),
        "net-all" if matches!(e.category,EntityCategory::BimWall|EntityCategory::BimSlab)=>Ok(OpeningRule{id:"net-all".into(),version:1,name:"项目假设：所有可证实贯通洞口扣减".into(),source:source.into(),threshold_m2:Decimal::ZERO,confirmed}),
        "custom-area" if matches!(e.category,EntityCategory::BimWall|EntityCategory::BimSlab)=>{
            let t=e.property_overrides.get("qto.opening_threshold_m2").and_then(|s|s.parse::<Decimal>().ok()).filter(|t|*t>=Decimal::ZERO&&*t<=dec!(1000000)).ok_or("自定义扣减阈值须为0–1000000m²")?;
            if !confirmed{return Err("自定义规则必须提供明确项目依据/复核说明".into())}
            Ok(OpeningRule{id:"custom-area".into(),version:1,name:"用户提供的项目面积阈值（不声明通用规范）".into(),source:source.into(),threshold_m2:t,confirmed})
        },
        _=>Err("洞口规则不适用于该构件类别或尚未验证".into()),
    }
}

/// Validate dimension, direction, stable identity, containment and pairwise
/// overlap. Touching edges are legal; intersecting holes are rejected, not
/// summed twice. Offset field 'sill_height' is Y offset only when explicitly
/// confirmed SlabXyThroughZ.
pub fn opening_measure(e:&EngineeringEntity)->Result<(OpeningRule,Vec<OpeningTakeoff>),String>{
    let rule=rule_for(e)?;
    if e.cylinder.is_some()||["engcraft.profile.v1","engos.reference.mesh","cad.volume_m3","cad.area_m2","cad.surface_m2"].iter().any(|k|e.property_overrides.contains_key(*k)){
        return Err("原生洞口与CAD/参照几何混合，净量可能已扣减，禁止重复扣减".into())
    }
    let (face_h,depth,expected) = match e.category{
        EntityCategory::BimWall=>(e.dims.height,e.dims.width,OpeningOrientation::WallXzThroughY),
        EntityCategory::BimSlab=>(e.dims.width,e.dims.height,OpeningOrientation::SlabXyThroughZ),
        _=>return Err("只支持可证实原生墙、楼板贯通矩形洞口".into())
    };
    if e.openings.len()>2048{return Err("洞口数量超出2048项".into())}
    let positive=|d:FixedLength|(1..=10_000_000_000_000).contains(&d.as_nm());
    if ![e.dims.length,face_h,depth].into_iter().all(positive){return Err("原生构件尺寸无效或超出可计量范围".into())}
    let mut ids=BTreeSet::new();let mut rects=Vec::<(i128,i128,i128,i128)>::new();let mut out=vec![];
    for op in &e.openings{
        if op.id.trim().is_empty()||op.id.chars().count()>128||!ids.insert(&op.id){return Err("洞口ID空值或重复".into())}
        let (orientation,basis)=match op.orientation{
            Some(v) if v==expected=>(v,"explicit native through orientation"),
            None if expected==OpeningOrientation::WallXzThroughY=>(expected,"legacy native wall X/Z opening, Y through thickness"),
            None=>return Err(format!("楼板洞口 {} 缺少明确 XY 贯通 Z 方向；不能将旧窗台高度自动当作Y偏移",op.id)),
            _=>return Err(format!("洞口 {} 方向与原生宿主类别不相符",op.id)),
        };
        let x=op.offset_x.as_nm();let y=op.sill_height.as_nm();
        if !positive(op.width)||!positive(op.height)||x<0||y<0{return Err(format!("洞口 {} 尺寸或偏移无效",op.id))}
        let u=x.checked_add(op.width.as_nm()).ok_or("洞口范围溢出")?;let v=y.checked_add(op.height.as_nm()).ok_or("洞口范围溢出")?;
        if u>e.dims.length.as_nm()||v>face_h.as_nm(){return Err(format!("洞口 {} 越界",op.id))}
        if rects.iter().any(|&(a,b,c,d)|x<c&&a<u&&y<d&&b<v){return Err(format!("洞口 {} 与既有洞口重叠，禁止重复扣减",op.id))}
        rects.push((x,y,u,v));
        // Work in explicit SI lengths; threshold comparison on unrounded Decimal.
        let w=op.width.to_decimal_m();let h=op.height.to_decimal_m();let t=depth.to_decimal_m();
        let a=w*h;let vol=a*t;let deduct=if a>=rule.threshold_m2{a}else{Decimal::ZERO};
        out.push(OpeningTakeoff{opening_id:op.id.clone(),orientation,orientation_basis:basis.into(),width_m:w,face_height_or_width_m:h,x_offset_m:op.offset_x.to_decimal_m(),face_offset_m:op.sill_height.to_decimal_m(),actual_depth_m:t,area_m2:a,actual_volume_m3:vol,commercial_area_m2:deduct,commercial_volume_m3:deduct*t});
    }
    if !out.is_empty()&&out.iter().map(|o|o.area_m2).sum::<Decimal>()>=e.dims.length.to_decimal_m()*face_h.to_decimal_m(){return Err("洞口完全移除了宿主截面，不能作为有材料的构件计量".into())}
    Ok((rule,out))
}
