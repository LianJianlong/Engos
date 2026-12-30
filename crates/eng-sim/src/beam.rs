//! Euler–Bernoulli single-span screening. No mesh/FEA, code compliance or design approval.
use super::*;
use rust_decimal::MathematicalOps;
use eng_bim::EntityCategory;
use eng_props::PropertyProfile;
use std::fmt::Write as _;
use std::collections::BTreeSet;

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
pub enum StructuralLoadKind{#[default] PressureKnm2,LineKnm}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct BeamStation{
    pub x_m:Decimal,pub signed_moment_nm:Decimal,pub shear_left_n:Decimal,pub shear_right_n:Decimal,pub bending_stress_mpa:Decimal,pub downward_deflection_mm:Decimal,
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct StructuralTrace{
    pub method_version:String,pub support:Support,pub geometry_basis:String,pub material_id:String,pub material_source:String,
    pub length_m:Decimal,pub width_m:Decimal,pub depth_m:Decimal,pub area_m2:Decimal,pub second_moment_m4:Decimal,pub section_modulus_m3:Decimal,
    pub youngs_mpa:Decimal,pub density_kg_m3:Decimal,pub yield_mpa:Decimal,
    pub applied_line_n_m:Decimal,pub self_weight_n_m:Decimal,pub total_line_n_m:Decimal,pub point_load_n:Decimal,pub point_x_m:Decimal,
    pub vertical_reaction_left_n:Decimal,pub vertical_reaction_right_n:Decimal,pub peak_abs_moment_nm:Decimal,pub peak_shear_n:Decimal,
    pub peak_bending_mpa:Decimal,pub allowable_bending_mpa:Decimal,pub peak_shear_mpa:Decimal,pub allowable_shear_mpa:Decimal,
    pub peak_deflection_mm:Decimal,pub allowable_deflection_mm:Decimal,pub required_screen_factor:Decimal,pub bending_factor:Option<Decimal>,pub shear_factor:Option<Decimal>,
    pub slenderness:Decimal,pub small_deflection:bool,pub response_elastic:bool,pub bending_ok:bool,pub shear_ok:bool,pub deflection_ok:bool,
    pub stations:Vec<BeamStation>,pub assumptions:Vec<String>,
}
fn number(v:&serde_json::Value)->Result<Decimal,String>{
    let s=v.as_number().ok_or("轮廓坐标缺失")?.to_string();
    s.parse::<Decimal>().map_err(|_|"轮廓坐标无法精确解析".into())
}
/// Verify native layer data, not merely its bounding box. Conservatively allow
/// only closed rectangular full sections with exact matching bounds.
pub(super) fn solid_rectangle_basis(entity:&EngineeringEntity)->Result<String,String>{
    if entity.is_reference_geometry(){return Err("参照几何不能用于实心体解析 / Reference geometry is not a solid".into());}
    if entity.cylinder.is_some()||!entity.openings.is_empty()||entity.property_overrides.contains_key("engos.reference.mesh"){return Err("圆管、开孔、参考网格不属于本阶段矩形实心体".into());}
    if ["cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|entity.property_overrides.get(*k).is_some_and(|v|v=="true")){return Err("模型来源待复核，不能求解旧几何".into());}
    let Some(raw)=entity.property_overrides.get("engcraft.profile.v1")else{
        if ["cad.volume_m3","cad.area_m2","cad.surface_m2"].iter().any(|k|entity.property_overrides.contains_key(*k)){return Err("存在几何派生数据但缺少原始轮廓，不能按外包盒求解".into());}
        return Ok("Native solid rectangle (no cut/openings)".into());
    };
    let v:serde_json::Value=serde_json::from_str(raw).map_err(|_|"原始层体损坏")?;
    let layers=v.as_array().ok_or("层体格式不支持")?;
    if layers.is_empty()||layers.len()>128{return Err("层体数量为空或超过解析范围".into());}
    let x=entity.dims.length.to_decimal_mm();let y=entity.dims.width.to_decimal_mm();let z=entity.dims.height.to_decimal_mm();
    let expected:BTreeSet<_>=[(Decimal::ZERO,Decimal::ZERO),(x,Decimal::ZERO),(x,y),(Decimal::ZERO,y)].into_iter().collect();
    let mut previous=Decimal::ZERO;
    for layer in layers{
        let lo=number(&layer["lo"])?;let hi=number(&layer["hi"])?;
        if lo!=previous||hi<=lo{return Err("层体存在间断或重叠".into());}previous=hi;
        let polys=layer["area"].as_array().ok_or("层体轮廓格式不支持")?;
        if polys.len()!=1||!polys[0]["interiors"].as_array().is_some_and(|v|v.is_empty()){return Err("层体含孔洞或多实体，拒绝外包尺寸替代".into());}
        let ring=polys[0]["exterior"].as_array().ok_or("层体外轮廓缺失")?;
        if ring.len()!=5{return Err("外轮廓不是单个完整矩形".into());}
        let pts=ring.iter().map(|p|Ok((number(&p["x"])?,number(&p["y"])?))).collect::<Result<Vec<_>,String>>()?;
        if pts.first()!=pts.last()||pts[..4].iter().copied().collect::<BTreeSet<_>>()!=expected||pts.windows(2).any(|p|(p[0].0==p[1].0)==(p[0].1==p[1].1)){return Err("真实轮廓与完整矩形不符（非轴对齐、空洞或外边界不同）".into());}
    }
    if previous!=z{return Err("实际层体高度与工程尺寸不同".into());}
    if let Some(raw)=entity.property_overrides.get("cad.volume_m3"){
        let stored=raw.parse::<Decimal>().map_err(|_|"层体净体积记录损坏")?;
        if (stored-entity.dims.length.to_decimal_m()*entity.dims.width.to_decimal_m()*entity.dims.height.to_decimal_m()).abs()>dec!(0.000000001){return Err("实际矩形与模型净体积记录不一致".into());}
    }
    Ok("Exact full rectangular native layer boundary verified".into())
}
fn station(x:Decimal,l:Decimal,q:Decimal,p:Decimal,ei:Decimal,w:Decimal,support:Support)->BeamStation{
    let l2=l*l;let l3=l2*l;let x2=x*x;let x3=x2*x;let y=x.min(l-x);let y2=y*y;
    let (m,vl,vr,d)=match support{
        Support::Simple=>{
            let m=q*x*(l-x)/dec!(2)+p*y/dec!(2);
            let v=q*(l/dec!(2)-x);
            let vl=v+if x<=l/dec!(2){p/dec!(2)}else{-p/dec!(2)};
            let vr=v+if x<l/dec!(2){p/dec!(2)}else{-p/dec!(2)};
            let d=q*x*(l3-dec!(2)*l*x2+x3)/(dec!(24)*ei)+p*y*(dec!(3)*l2-dec!(4)*y2)/(dec!(48)*ei);(m,vl,vr,d)
        }
        Support::Cantilever=>{
            let dx=l-x;let m=-q*dx*dx/dec!(2)-p*dx;
            let v=q*dx+p;
            let d=q*x2*(dec!(6)*l2-dec!(4)*l*x+x2)/(dec!(24)*ei)+p*x2*(dec!(3)*l-x)/(dec!(6)*ei);
            (m,v,if x==l{Decimal::ZERO}else{v},d)
        }
        Support::FixedEnds=>{
            let m=q*x*(l-x)/dec!(2)+p*y/dec!(2)-q*l2/dec!(12)-p*l/dec!(8);
            let v=q*(l/dec!(2)-x);
            let vl=v+if x<=l/dec!(2){p/dec!(2)}else{-p/dec!(2)};
            let vr=v+if x<l/dec!(2){p/dec!(2)}else{-p/dec!(2)};
            let d=q*x2*(l-x)*(l-x)/(dec!(24)*ei)+p*y2*(dec!(3)*l-dec!(4)*y)/(dec!(48)*ei);(m,vl,vr,d)
        }
    };
    BeamStation{x_m:x,signed_moment_nm:m,shear_left_n:vl,shear_right_n:vr,bending_stress_mpa:m.abs()/w/dec!(1000000),downward_deflection_mm:d*dec!(1000)}
}
pub(super) fn run(entity:&EngineeringEntity,mat:&PropertyProfile,req:&SimulationRequest,support:Support,gravity:bool,stations:u32)->Result<SimulationResult,String>{
    // Check fixed integer bounds before Decimal conversions.
    if [entity.dims.length,entity.dims.width,entity.dims.height].iter().any(|d|d.as_nm()<20_000_000||d.as_nm()>100_000_000_000){return Err("长宽高须在20mm–100m内；不自动裁剪输入".into());}
    let l=entity.dims.length.to_decimal_m();let b=entity.dims.width.to_decimal_m();let h=entity.dims.height.to_decimal_m();
    if b>dec!(5)||h>dec!(5)||l/b.max(h)<dec!(10){return Err("本Euler–Bernoulli筛查要求跨长/最大截面边≥10，截面边≤5m；短深梁/宽板需独立分析".into());}
    if !matches!(entity.category,EntityCategory::BimBeam|EntityCategory::SketchExtrusion){return Err("静力解析仅支持水平梁或明确的实心矩形拉伸体；不把柱、板、撬架或设备外包盒当梁".into());}
    if req.plate.is_some(){return Err("静力边界与板体边界冲突".into());}
    let geometry_basis=solid_rectangle_basis(entity)?;
    let ph=&mat.physical;
    if mat.category!="StructuralSteel"{return Err("本阶段仅支持均质延性钢材筛查（StructuralSteel）；混凝土/木材/复合或薄壳需相应专业模型".into());}
    if !(dec!(100)..=dec!(1000000)).contains(&ph.youngs_modulus_mpa)||!(dec!(0.1)..=dec!(5000)).contains(&ph.yield_strength_mpa)||ph.density_kg_m3<=Decimal::ZERO||ph.density_kg_m3>dec!(100000)||ph.poisson_ratio<=dec!(-1)||ph.poisson_ratio>=dec!(0.5){return Err("钢材E、屈服强度、密度或泊松比超出解析范围".into());}
    if req.load_param<Decimal::ZERO||req.load_param>dec!(1000000)||req.structural_point_kn<Decimal::ZERO||req.structural_point_kn>dec!(1000000)||!(Decimal::ONE..=dec!(1000000)).contains(&req.secondary_param)||!(Decimal::ONE..=dec!(100)).contains(&req.structural_screen_factor)||(req.load_param>Decimal::ZERO&&req.load_param<dec!(0.000001))||(req.structural_point_kn>Decimal::ZERO&&req.structural_point_kn<dec!(0.000001))||!(2..=100).contains(&stations){return Err("载荷为0或1e-6至10⁶，L/n 中 n≥1≤10⁶，筛查系数1–100，采样区间2–100；不替换无效输入".into());}
    let area=b*h;let ix=b*h*h*h/dec!(12);let section=b*h*h/dec!(6);
    let ei=ph.youngs_modulus_mpa*dec!(1000000)*ix;
    let applied=req.load_param*dec!(1000)*if req.structural_load_kind==StructuralLoadKind::PressureKnm2{b}else{Decimal::ONE};
    let self_weight=if gravity{ph.density_kg_m3*dec!(9.81)*area}else{Decimal::ZERO};let q=applied+self_weight;
    let p=req.structural_point_kn*dec!(1000);
    let total=q*l+p;let (left,right,point_x,peak_x)=if support==Support::Cantilever{(total,Decimal::ZERO,l,Decimal::ZERO)}else{(total/dec!(2),total/dec!(2),l/dec!(2),if support==Support::FixedEnds{Decimal::ZERO}else{l/dec!(2)})};
    let peak=station(peak_x,l,q,p,ei,section,support);
    let peak_abs=peak.signed_moment_nm.abs();
    let peak_shear=left.max(right);let bending=peak_abs/section/dec!(1000000);let shear=dec!(1.5)*peak_shear/area/dec!(1000000);
    let defl=station(if support==Support::Cantilever{l}else{l/dec!(2)},l,q,p,ei,section,support).downward_deflection_mm;
    let allow_b=ph.yield_strength_mpa/req.structural_screen_factor;
    let sqrt3=dec!(3).sqrt().expect("positive root");
    let allow_s=allow_b/sqrt3;let allow_d=l*dec!(1000)/req.secondary_param;
    let bf=if bending>Decimal::ZERO{Some(ph.yield_strength_mpa/bending)}else{None};
    let sf=if shear>Decimal::ZERO{Some(ph.yield_strength_mpa/(sqrt3*shear))}else{None};
    let small=defl<=l*dec!(1000)/dec!(50);
    let elastic=bending<=ph.yield_strength_mpa&&shear<=ph.yield_strength_mpa/sqrt3;
    let bending_ok=bending<=allow_b;let shear_ok=shear<=allow_s;let deflection_ok=defl<=allow_d;
    let passed=small&&elastic&&bending_ok&&shear_ok&&deflection_ok;
    let mut positions:BTreeSet<_>=(0..=stations).map(|i|l*Decimal::from(i)/Decimal::from(stations)).collect();positions.insert(point_x);positions.insert(peak_x);
    let samples=positions.into_iter().map(|x|station(x,l,q,p,ei,section,support)).collect::<Vec<_>>();
    let contour=samples.iter().map(|s|ContourSample{normalized_pos:s.x_m/l,value:rdp(s.bending_stress_mpa,4),ratio_to_limit:rdp(s.bending_stress_mpa/allow_b,4)}).collect();
    let trace=StructuralTrace{method_version:"EB-solid-rect-1".into(),support,geometry_basis,material_id:mat.id.clone(),material_source:mat.source_description().into(),length_m:l,width_m:b,depth_m:h,area_m2:area,second_moment_m4:ix,section_modulus_m3:section,youngs_mpa:ph.youngs_modulus_mpa,density_kg_m3:ph.density_kg_m3,yield_mpa:ph.yield_strength_mpa,
        applied_line_n_m:applied,self_weight_n_m:self_weight,total_line_n_m:q,point_load_n:p,point_x_m:point_x,vertical_reaction_left_n:left,vertical_reaction_right_n:right,peak_abs_moment_nm:peak_abs,peak_shear_n:peak_shear,peak_bending_mpa:bending,allowable_bending_mpa:allow_b,peak_shear_mpa:shear,allowable_shear_mpa:allow_s,peak_deflection_mm:defl,allowable_deflection_mm:allow_d,required_screen_factor:req.structural_screen_factor,bending_factor:bf,shear_factor:sf,slenderness:l/b.max(h),small_deflection:small,response_elastic:elastic,bending_ok,shear_ok,deflection_ok,stations:samples,
        assumptions:vec!["Horizontal single-span X-axis; local width Y/depth Z; vertical downward loads; homogeneous linear elastic solid rectangle.".into(),"Euler–Bernoulli bending (no shear deformation), separately nominal maximum rectangular shear; ideal supports. No stability, buckling, connections, fatigue, dynamic or code load combinations.".into(),"Screen factor and L/n are user inputs, not code certification. Outside elastic or small-deflection range the numbers are linear extrapolations, not reliable design results.".into(),"Material source not independently verified. B33 deck is an unexecuted external validation template; no FEM result or convergence evidence.".into(),"Reference: https://mechref.engr.illinois.edu/sol/deflection.html ; https://www.shitaoshi.web.illinois.edu/resources/tools/03-propped-fixed-beams.html ; template syntax: https://docs.software.vt.edu/abaqusv2026/English/SIMACAEELMRefMap/simaelm-c-beamelem.htm and https://docs.software.vt.edu/abaqusv2026/English/SIMACAEPRCRefMap/simaprc-c-loaddistributed.htm".into()]};
    let deck=deck(&trace,ph.poisson_ratio);
    let min_factor=bf.into_iter().chain(sf).min();
    Ok(SimulationResult{entity_id:entity.id,entity_name:entity.name.clone(),domain:req.domain,solver_backend:"Euler–Bernoulli 解析筛查（非FEM） · EB-solid-rect-1".into(),primary_metric_name:"峰值弯曲应力".into(),primary_value:rdp(bending,4),primary_unit:"MPa".into(),allowable_limit:rdp(allow_b,4),safety_factor:rdp(min_factor.unwrap_or(Decimal::ZERO),4),secondary_metric_name:format!("最大向下挠度（L/n限值 {} mm）",rdp(allow_d,4)),secondary_value:rdp(defl,4),secondary_unit:"mm".into(),passed,
        summary:format!("Analytical screening only | {support:?} | q={} N/m; P={} N | bending={} / {} MPa; shear={} / {} MPa; deflection={} / {} mm | {}",rdp(q,4),p,rdp(bending,4),rdp(allow_b,4),rdp(shear,4),rdp(allow_s,4),rdp(defl,4),rdp(allow_d,4),if !small||!elastic{"OUTSIDE LINEAR MODEL RANGE; NOT A DESIGN RESULT"}else if passed{"within entered screening limits; not certified"}else{"exceeds entered screening limit"}),
        contour_samples:contour,deck_filename:format!("{}_beam_UNVERIFIED.inp",super::sanitize(&entity.name)),solver_deck_preview:deck,structural:Some(trace),plate:None})
}
fn deck(t:&StructuralTrace,nu:Decimal)->String{
    // B33 is the cubic Euler–Bernoulli beam. Cross-section n1=Y, n2=Z;
    // impose planar kinematics and use global PZ load. 20 elements, center node 11.
    // Text is a cross-check template only, no solver execution claim.
    let mut s=String::from("*HEADING\n** Engos EB beam SI template; NOT EXECUTED OR VERIFIED IN ABAQUS\n** One-dimensional planar comparison only, not design certification.\n*NODE\n");
    for i in 0..=20{writeln!(s,"{}, {}, 0, 0",i+1,rdp(t.length_m*Decimal::from(i)/dec!(20),12)).unwrap();}
    s.push_str("*ELEMENT, TYPE=B33, ELSET=EALL\n");
    for i in 1..=20{writeln!(s,"{i}, {i}, {}",i+1).unwrap();}
    writeln!(s,"*NSET, NSET=ALLN, GENERATE\n1, 21, 1\n*MATERIAL, NAME=MAT\n*ELASTIC\n{}, {}\n*BEAM SECTION, ELSET=EALL, MATERIAL=MAT, SECTION=RECT\n{}, {}\n0, 1, 0\n*BOUNDARY\nALLN, 2, 2\nALLN, 4, 4\nALLN, 6, 6\n1, 1, 1",t.youngs_mpa*dec!(1000000),nu,t.width_m,t.depth_m).unwrap();
    s.push_str(match t.support{Support::Simple=>"1, 3, 3\n21, 3, 3\n",Support::Cantilever=>"1, 3, 3\n1, 5, 5\n",Support::FixedEnds=>"1, 3, 3\n1, 5, 5\n21, 3, 3\n21, 5, 5\n"});
    s.push_str("*STEP, NAME=STATIC_SCREEN\n*STATIC\n");
    if t.total_line_n_m>Decimal::ZERO{writeln!(s,"** PZ includes self-weight; do not add gravity again.\n*DLOAD\nEALL, PZ, -{}",rdp(t.total_line_n_m,9)).unwrap();}
    if t.point_load_n>Decimal::ZERO{writeln!(s,"*CLOAD\n{}, 3, -{}",if t.support==Support::Cantilever{21}else{11},t.point_load_n).unwrap();}
    s.push_str("*OUTPUT, FIELD\n*NODE OUTPUT\nU, RF\n*ELEMENT OUTPUT\nSF, SM\n*END STEP\n");
    s
}

#[cfg(test)]
mod tests{
    use super::*;
    use eng_bim::{ParametricBindings,TimeConstraint};
    use eng_core::{ExactDimension3D,FixedPoint3D,FixedLength};
    use std::collections::BTreeMap;
    fn entity()->EngineeringEntity{
        EngineeringEntity{id:Uuid::new_v4(),name:"Synthetic rectangular steel beam".into(),assembly_group:"TEST".into(),storey:"L00".into(),category:EntityCategory::BimBeam,origin:FixedPoint3D::ORIGIN,dims:ExactDimension3D::from_mm(4000,200,200),cylinder:None,openings:vec![],param_bindings:ParametricBindings::default(),classification:serde_json::from_value(serde_json::json!({"state":"Draft"})).unwrap(),property_id:Some("mat-steel-s355".into()),property_overrides:BTreeMap::new(),time:TimeConstraint::default(),locked_by:None,color_hex:"#888888".into()}
    }
    fn req(e:&EngineeringEntity)->SimulationRequest{SimulationRequest{entity_id:e.id,domain:SimulationDomain::PhysicalStructural,load_param:dec!(10),secondary_param:dec!(250),structural_load_kind:StructuralLoadKind::PressureKnm2,structural_point_kn:dec!(4),structural_screen_factor:dec!(1.5),plate:None}}
    fn near(a:Decimal,b:Decimal){assert!((a-b).abs()<dec!(0.00001),"{a} != {b}");}
    #[test]
    fn exact_combined_loads_supports_and_boundary_stations(){
        let e=entity();let lib=PropertyLibrary::default();let r=req(&e);
        let cases=[(Support::Simple,dec!(8000),dec!(6),dec!(6000),dec!(0.4285714286)),
            (Support::Cantilever,dec!(32000),dec!(24),dec!(12000),dec!(5.3333333333)),
            (Support::FixedEnds,dec!(4666.6666666667),dec!(3.5),dec!(6000),dec!(0.0952380952))];
        for (s,m,b,v,d) in cases{
            let out=run_case(&e,&lib,&r,s,false,10).unwrap();let t=out.structural.unwrap();
            near(t.peak_abs_moment_nm,m);near(t.peak_bending_mpa,b);near(t.peak_shear_n,v);near(t.peak_deflection_mm,d);
            near(t.vertical_reaction_left_n+t.vertical_reaction_right_n,dec!(12000));
            near(t.area_m2,dec!(0.04));near(t.second_moment_m4,dec!(0.0001333333333));near(t.section_modulus_m3,dec!(0.0013333333333));
            near(t.total_line_n_m,dec!(2000));near(t.point_load_n,dec!(4000));
            near(t.stations[0].downward_deflection_mm,Decimal::ZERO);
            if s!=Support::Cantilever{
                near(t.stations.last().unwrap().downward_deflection_mm,Decimal::ZERO);
                let center=t.stations.iter().find(|p|p.x_m==dec!(2)).unwrap();near(center.shear_left_n-center.shear_right_n,dec!(4000));
            }else{near(t.stations.last().unwrap().signed_moment_nm,Decimal::ZERO);near(t.stations.last().unwrap().downward_deflection_mm,d);}
            assert!(out.solver_deck_preview.contains("TYPE=B33"));assert!(out.solver_deck_preview.contains("EALL, PZ, -2000"));assert!(out.solver_deck_preview.contains("NOT EXECUTED"));
            assert!(out.solver_deck_preview.contains(if s==Support::Cantilever{"21, 3, -4000"}else{"11, 3, -4000"}));
            assert!(out.passed);
        }
        let mut line=r.clone();line.load_param=dec!(2);line.structural_load_kind=StructuralLoadKind::LineKnm;
        let a=run_case(&e,&lib,&r,Support::Simple,false,10).unwrap().structural.unwrap();
        let b=run_case(&e,&lib,&line,Support::Simple,false,40).unwrap().structural.unwrap();
        near(a.peak_bending_mpa,b.peak_bending_mpa);near(a.peak_deflection_mm,b.peak_deflection_mm);assert_eq!(b.stations.len(),41);
        let g=run_case(&e,&lib,&line,Support::Simple,true,10).unwrap().structural.unwrap();near(g.self_weight_n_m,dec!(3080.34));
    }
    #[test]
    fn zero_load_and_unsupported_geometry_or_source_never_fake_pass(){
        let e=entity();let lib=PropertyLibrary::default();let mut r=req(&e);r.load_param=Decimal::ZERO;r.structural_point_kn=Decimal::ZERO;
        let out=run_case(&e,&lib,&r,Support::Simple,false,10).unwrap();let t=out.structural.unwrap();
        assert_eq!(t.peak_bending_mpa,Decimal::ZERO);assert_eq!(t.peak_deflection_mm,Decimal::ZERO);assert!(t.bending_factor.is_none()&&t.shear_factor.is_none());
        let mut bad=e.clone();bad.property_id=None;assert!(run_case(&bad,&lib,&r,Support::Simple,false,10).is_err());
        bad=e.clone();bad.category=EntityCategory::MepSkidFrame;assert!(run_case(&bad,&lib,&r,Support::Simple,false,10).is_err());
        bad=e.clone();bad.dims.length=FixedLength::from_mm(1000);assert!(run_case(&bad,&lib,&r,Support::Simple,false,10).is_err());
        bad=e.clone();bad.property_overrides.insert("cad.source_sketch_stale".into(),"true".into());assert!(run_case(&bad,&lib,&r,Support::Simple,false,10).is_err());
        bad=e.clone();bad.property_id=Some("mat-concrete-c35".into());assert!(run_case(&bad,&lib,&r,Support::Simple,false,10).is_err());
        bad=e.clone();bad.property_overrides.insert("engcraft.profile.v1".into(),"[]".into());assert!(run_case(&bad,&lib,&r,Support::Simple,false,10).is_err());
        r.load_param=dec!(-1);assert!(run_case(&e,&lib,&r,Support::Simple,false,10).is_err());
        r.load_param=dec!(1000000);r.structural_load_kind=StructuralLoadKind::LineKnm;let out=run_case(&e,&lib,&r,Support::Cantilever,false,10).unwrap();
        assert!(!out.passed);assert!(!out.structural.unwrap().small_deflection);assert!(out.summary.contains("OUTSIDE LINEAR MODEL RANGE"));
    }
}
