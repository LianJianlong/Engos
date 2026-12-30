//! Bounded plate screening, no coupled FEM or product/certification claim.
use super::*;
use eng_bim::EntityCategory;
use eng_props::PropertyProfile;
use eng_core::EXACT_PI;
use rust_decimal::MathematicalOps;

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub enum PlateAxis { X,Y,Z }
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub enum PlateBoundary {
    Thermal { resistance_a_m2k_w:Decimal,resistance_b_m2k_w:Decimal,max_abs_flux_w_m2:Decimal },
    Corrosion { rate_per_face_mm_year:Decimal,faces:u8,min_residual_mm:Decimal },
    Emc,
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct PlateRequest {
    pub axis:PlateAxis,
    pub boundary:PlateBoundary,
    /// Explicit assumption/evidence for boundary and material applicability.
    pub basis:String,
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub enum PlateDetail {
    Thermal { k_w_mk:Decimal,ambient_a_c:Decimal,ambient_b_c:Decimal,material_r_m2k_w:Decimal,total_r_m2k_w:Decimal,u_w_m2k:Decimal,surface_a_c:Decimal,surface_b_c:Decimal,signed_flux_w_m2:Decimal,signed_heat_w:Decimal },
    Corrosion { initial_mm:Decimal,rate_total_mm_year:Decimal,years:Decimal,loss_mm:Decimal,residual_mm:Decimal,remaining_years_to_min:Decimal,penetrated:bool,ph:Decimal },
    Emc { frequency_mhz:Decimal,conductivity_s_m:Decimal,mu_r:Decimal,epsilon_r:Decimal,conduction_displacement_ratio:Decimal,skin_depth_mm:Decimal,absorption_db:Decimal },
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct PlateTrace {
    pub method_version:String,pub geometry_basis:String,pub material_id:String,pub material_source:String,
    pub request:PlateRequest,pub thickness_m:Decimal,pub face_area_m2:Decimal,pub detail:PlateDetail,
    pub sample_metric:String,pub sample_unit:String,pub position_label:String,pub assumptions:Vec<String>,
}
pub(super) fn run(e:&EngineeringEntity,m:&PropertyProfile,r:&SimulationRequest,stations:u32)->Result<SimulationResult,String>{
    let p=r.plate.as_ref().ok_or("当前专业须明确板体方向、边界及依据；旧版估算不能直接复算")?;
    if p.basis.trim().is_empty()||p.basis.chars().count()>500{return Err("请填写边界及材料适用依据（1–500字；可明确标注假设）".into());}
    if !(2..=100).contains(&stations){return Err("解析采样区间须2–100".into());}
    if !matches!(e.category,EntityCategory::BimSlab|EntityCategory::BimWall|EntityCategory::SketchExtrusion){return Err("仅支持均质实心矩形板/墙/拉伸体，不以管道、设备外包盒代替真实厚度".into());}
    if [e.dims.length,e.dims.width,e.dims.height].iter().any(|d|d.as_nm()<1000000||d.as_nm()>100000000000){return Err("板体各边1mm–100m".into());}
    let basis=beam::solid_rectangle_basis(e)?;
    let [x,y,z]=[e.dims.length,e.dims.width,e.dims.height].map(|d|d.to_decimal_m());
    let (t,b,c)=match p.axis{PlateAxis::X=>(x,y,z),PlateAxis::Y=>(y,x,z),PlateAxis::Z=>(z,x,y)};
    if b.min(c)<t*dec!(5){return Err("所选方向不是本模型薄板法向：两面边长均须≥5倍厚度；不自动猜测厚度".into());}
    let a=b*c;
    let mut assumptions=vec!["仅均质、单层、轴对齐、无孔的实心板；不考虑厚度变化、边缘及接缝。材料参数与边界依据由用户确认，未独立核证；不是设计认证。".into()];
    let (primary_name,primary,unit,limit,secondary_name,secondary,secondary_unit,pass,metric,metric_unit,position,detail,samples)=match (&r.domain,&p.boundary){
        (SimulationDomain::PhysicalThermal,PlateBoundary::Thermal{resistance_a_m2k_w:ra,resistance_b_m2k_w:rb,max_abs_flux_w_m2:lim})=>{
            // A = negative face, B = positive face. With R=0, input is fixed surface temperature.
            let (ta,tb)=(r.load_param,r.secondary_param);
            let k=m.physical.thermal_conductivity_w_mk;
            if ![ta,tb].iter().all(|v|(dec!(-100)..=dec!(300)).contains(v))||!(dec!(0.0001)..=dec!(10000)).contains(&k)||![ra,rb].iter().all(|v|(Decimal::ZERO..=dec!(100)).contains(v))||! (dec!(0.000001)..=dec!(100000000)).contains(lim){return Err("温度−100至300°C、导热率0.0001–10000 W/(m·K)、两侧热阻0–100 m²K/W、正热流密度限值；超界不估算".into());}
            let rm=t/k;let rt=ra+rm+rb;let u=Decimal::ONE/rt;let q=(ta-tb)/rt;let sa=ta-q*ra;let sb=tb+q*rb;
            let sam=(0..=stations).map(|i|{let f=Decimal::from(i)/Decimal::from(stations);ContourSample{normalized_pos:f,value:rdp(sa+(sb-sa)*f,6),ratio_to_limit:rdp(q.abs()/lim,6)}}).collect::<Vec<_>>();
            assumptions.extend(["一维稳态 Fourier 导热，侧边绝热、k常数、无内热源，无潮湿/结露/相变/辐射/热桥。R_A、R_B=0 表示固定表面温度；正值表示输入的外侧介质温度和等效面热阻。U仅此理想路径，不是建筑整体传热系数。".into(),"Reference: https://ocw.mit.edu/courses/2-051-introduction-to-heat-transfer-fall-2015/2013cba86d06ea09582d9e4d7558f514_MIT2_051F15_EqnSheet_Q1.pdf".into()]);
            ("热流密度绝对值",q.abs(),"W/m²",*lim,"有符号总热流 A→B",q*a,"W",q.abs()<=*lim,"板内温度","°C","厚度 s/t",PlateDetail::Thermal{k_w_mk:k,ambient_a_c:ta,ambient_b_c:tb,material_r_m2k_w:rm,total_r_m2k_w:rt,u_w_m2k:u,surface_a_c:sa,surface_b_c:sb,signed_flux_w_m2:q,signed_heat_w:q*a},sam)
        }
        (SimulationDomain::ChemicalCorrosion,PlateBoundary::Corrosion{rate_per_face_mm_year:rate,faces,min_residual_mm:min})=>{
            let (ph,years)=(r.load_param,r.secondary_param);let init=t*dec!(1000);
            let chem=&m.chemical;
            if m.category!="StructuralSteel"{return Err("本均匀减薄模型仅支持明确钢材板体，不适用于混凝土、涂层或复合材料".into());}
            if !(Decimal::ZERO..=dec!(14)).contains(&ph)||!(Decimal::ZERO..=dec!(14)).contains(&chem.ph_min)||!(chem.ph_min..=dec!(14)).contains(&chem.ph_max)||ph<chem.ph_min||ph>chem.ph_max{return Err("pH超出材料记录适用窗口，不能凭经验倍数推断腐蚀速率；须独立证据".into());}
            if !(dec!(0.000001)..=dec!(100)).contains(rate)||!matches!(faces,1|2)||!(dec!(0.000001)..=init).contains(min)||!(Decimal::ZERO..=dec!(1000)).contains(&years){return Err("须输入有依据的单面正减薄率、1或2面、正最小残厚≤实际厚度、0–1000年；零速率不推断无限寿命".into());}
            let total=rate*Decimal::from(*faces);let loss=total*years;let allowance=init-min;let residual=(init-loss).max(Decimal::ZERO);let life=allowance/total;
            let sam=(0..=stations).map(|i|{let f=Decimal::from(i)/Decimal::from(stations);ContourSample{normalized_pos:f,value:rdp((init-loss*f).max(Decimal::ZERO),6),ratio_to_limit:rdp((init-loss*f).max(Decimal::ZERO)/min,6)}}).collect();
            assumptions.extend(["恒定均匀减薄；单面速率由用户提供且须有代表工况的实测或可信数据依据，两面等速时相加。pH窗口仅兼容性前筛，不推导速率。最小残厚须独立设计给定；不预测点蚀/疲劳/涂层/腐蚀起始或实际寿命，不作ISO12944或压力安全合规判定。".into(),"Reference: https://engstandards.lanl.gov/esm/pressure_safety/Ch17_SectionI-R3.pdf (remaining life arithmetic only)".into()]);
            ("预测均匀减薄量",loss,"mm",allowance,"预测残余厚度（零为穿透）",residual,"mm",loss<=allowance,"残余厚度","mm","时间 y/设计年",PlateDetail::Corrosion{initial_mm:init,rate_total_mm_year:total,years,loss_mm:loss,residual_mm:residual,remaining_years_to_min:life,penetrated:loss>=init,ph},sam)
        }
        (SimulationDomain::ElectromagneticEmc,PlateBoundary::Emc)=>{
            let (f,goal)=(r.load_param,r.secondary_param);let em=&m.electromagnetic;let (sigma,mur,epsr)=(em.electrical_conductivity_s_m,em.relative_permeability,em.relative_permittivity);
            if !(dec!(0.001)..=dec!(100000)).contains(&f)||!(dec!(0.000001)..=dec!(100000)).contains(&goal)||!(dec!(0.001)..=dec!(1000000000)).contains(&sigma)||!(dec!(0.001)..=dec!(100000)).contains(&mur)||!(dec!(0.001)..=dec!(100000)).contains(&epsr){return Err("频率0.001–100000MHz、正吸收衰减目标及有限正σ、μr、εr；不替换无效材料".into());}
            let omega=dec!(2)*EXACT_PI*f*dec!(1000000);
            let ratio=sigma/(omega*dec!(0.0000000000088541878128)*epsr);
            if ratio<dec!(100){return Err("σ/(ωε)<100，不满足本良导体近似的显式筛查条件；需完整电磁模型".into());}
            let mu=dec!(4)*EXACT_PI*dec!(0.0000001)*mur;
            let skin=(dec!(2)/(omega*mu*sigma)).sqrt().filter(|v|*v>Decimal::ZERO).ok_or("趋肤深度数值超出精确计算范围")?;
            // 20*log10(e), amplitude attenuation inside material only.
            let absorption=dec!(8.685889638065)*t/skin;
            let sam=(0..=stations).map(|i|{let f=Decimal::from(i)/Decimal::from(stations);ContourSample{normalized_pos:f,value:rdp(absorption*f,6),ratio_to_limit:rdp(absorption*f/goal,6)}}).collect();
            assumptions.extend(["均质良导体内部平面波指数衰减近似，μ、ε、σ在输入频率下恒定实数；σ/(ωε)≥100为软件适用筛查条件。仅材料内部吸收衰减，不含反射、多次反射、接地、缝隙、孔、近场、有限尺寸或整机屏蔽效能，不代表EMC合规。".into(),"Reference: https://ocw.mit.edu/courses/6-013-electromagnetics-and-applications-spring-2009/MIT6_013S09_chap09.pdf".into()]);
            ("理想材料内部吸收衰减",absorption,"dB",goal,"趋肤深度",skin*dec!(1000),"mm",absorption>=goal,"内部累计吸收衰减","dB","厚度 s/t",PlateDetail::Emc{frequency_mhz:f,conductivity_s_m:sigma,mu_r:mur,epsilon_r:epsr,conduction_displacement_ratio:ratio,skin_depth_mm:skin*dec!(1000),absorption_db:absorption},sam)
        }
        _=>return Err("算例类型与明确边界不匹配".into()),
    };
    let trace=PlateTrace{method_version:"plate-analytic-1".into(),geometry_basis:basis,material_id:m.id.clone(),material_source:m.source_description().into(),request:p.clone(),thickness_m:t,face_area_m2:a,detail,sample_metric:metric.into(),sample_unit:metric_unit.into(),position_label:position.into(),assumptions};
    // A calculation record is exported, NOT a syntactically incomplete external FEM deck.
    let record=serde_json::to_string_pretty(&trace).map_err(|_|"解析记录序列化失败")?;
    Ok(SimulationResult{entity_id:e.id,entity_name:e.name.clone(),domain:r.domain,solver_backend:"有界单板解析（非FEM） · plate-analytic-1".into(),primary_metric_name:primary_name.into(),primary_value:rdp(primary,6),primary_unit:unit.into(),allowable_limit:rdp(limit,6),safety_factor:Decimal::ZERO,secondary_metric_name:secondary_name.into(),secondary_value:rdp(secondary,9),secondary_unit:secondary_unit.into(),passed:pass,summary:format!("仅输入限值条件对比（非认证）：{} {} / {}；边界/材料未独立核证。",rdp(primary,6),unit,rdp(limit,6)),contour_samples:samples,deck_filename:format!("{}_analytic_calculation.json",super::sanitize(&e.name)),solver_deck_preview:record,structural:None,plate:Some(trace)})
}

#[cfg(test)]
mod tests{
    use super::*;
    use eng_bim::{TimeConstraint,ParametricBindings};
    use eng_core::{ExactDimension3D,FixedPoint3D};
    use std::collections::BTreeMap;
    fn setup()->(EngineeringEntity,PropertyLibrary){
        let e=EngineeringEntity{id:Uuid::new_v4(),name:"Synthetic plate".into(),assembly_group:"TEST".into(),storey:"L00".into(),category:EntityCategory::BimSlab,origin:FixedPoint3D::ORIGIN,dims:ExactDimension3D::from_mm(4000,3000,200),cylinder:None,openings:vec![],param_bindings:ParametricBindings::default(),classification:serde_json::from_value(serde_json::json!({"state":"Draft"})).unwrap(),property_id:Some("mat-steel-s355".into()),property_overrides:BTreeMap::new(),time:TimeConstraint::default(),locked_by:None,color_hex:"#888888".into()};
        let mut lib=PropertyLibrary::default();
        let m=lib.profiles.get_mut("mat-steel-s355").unwrap();
        m.physical.thermal_conductivity_w_mk=dec!(0.5);m.chemical.ph_min=dec!(5);m.chemical.ph_max=dec!(9);
        m.electromagnetic.electrical_conductivity_s_m=dec!(1000000);m.electromagnetic.relative_permeability=Decimal::ONE;m.electromagnetic.relative_permittivity=Decimal::ONE;
        (e,lib)
    }
    fn req(e:&EngineeringEntity,d:SimulationDomain,l:Decimal,s:Decimal,b:PlateBoundary)->SimulationRequest{
        SimulationRequest{entity_id:e.id,domain:d,load_param:l,secondary_param:s,structural_load_kind:StructuralLoadKind::default(),structural_point_kn:Decimal::ZERO,structural_screen_factor:dec!(1.5),plate:Some(PlateRequest{axis:PlateAxis::Z,boundary:b,basis:"Synthetic stated assumption, not project data".into()})}
    }
    #[test]
    fn thermal_energy_balance_reversal_zero_and_real_geometry(){
        let(e,mut lib)=setup();
        let mut r=req(&e,SimulationDomain::PhysicalThermal,dec!(25),dec!(-5),PlateBoundary::Thermal{resistance_a_m2k_w:dec!(0.1),resistance_b_m2k_w:dec!(0.1),max_abs_flux_w_m2:dec!(60)});
        let run=|e:&EngineeringEntity,lib:&PropertyLibrary,r:&SimulationRequest|run_case(e,lib,r,Support::Simple,false,10);
        let s=run(&e,&lib,&r).unwrap();assert!(s.passed);assert_eq!(s.primary_value,dec!(50));assert_eq!(s.secondary_value,dec!(600));
        let t=s.plate.unwrap();assert_eq!(t.face_area_m2,dec!(12));assert_eq!(t.thickness_m,dec!(0.2));
        if let PlateDetail::Thermal{total_r_m2k_w,surface_a_c,surface_b_c,signed_flux_w_m2,k_w_mk,..}=t.detail{
            assert_eq!(total_r_m2k_w,dec!(0.6));assert_eq!(surface_a_c,dec!(20));assert_eq!(surface_b_c,Decimal::ZERO);
            assert_eq!((surface_a_c-surface_b_c)*k_w_mk/t.thickness_m,signed_flux_w_m2);assert_eq!((r.load_param-surface_a_c)/dec!(0.1),signed_flux_w_m2);
        }else{panic!("wrong detail");}
        assert_eq!(s.contour_samples[5].value,dec!(10));
        r.load_param=dec!(-5);r.secondary_param=dec!(25);let s=run(&e,&lib,&r).unwrap();assert_eq!(s.secondary_value,dec!(-600));assert_eq!(s.primary_value,dec!(50));assert!(s.passed);
        r.load_param=dec!(25);assert_eq!(run(&e,&lib,&r).unwrap().primary_value,Decimal::ZERO);
        r.plate.as_mut().unwrap().axis=PlateAxis::X;assert!(run(&e,&lib,&r).is_err());
        r.plate.as_mut().unwrap().axis=PlateAxis::Z;
        r.load_param=dec!(-274);assert!(run(&e,&lib,&r).is_err());r.load_param=dec!(25);
        let mut hole=e.clone();hole.property_overrides.insert("engcraft.profile.v1".into(),"[]".into());assert!(run(&hole,&lib,&r).is_err());
        let mut stale=e.clone();stale.property_overrides.insert("cad.source_sketch_stale".into(),"true".into());assert!(run(&stale,&lib,&r).is_err());
        let mut rectangular=e.clone();rectangular.property_overrides.insert("engcraft.profile.v1".into(),r#"[{"lo":0,"hi":200,"area":[{"exterior":[{"x":0,"y":0},{"x":4000,"y":0},{"x":4000,"y":3000},{"x":0,"y":3000},{"x":0,"y":0}],"interiors":[]}]}]"#.into());
        assert!(run(&rectangular,&lib,&r).is_ok());
        lib.profiles.get_mut("mat-steel-s355").unwrap().physical.thermal_conductivity_w_mk=Decimal::ZERO;assert!(run(&e,&lib,&r).is_err());
    }
    #[test]
    fn corrosion_uses_actual_thickness_entered_rate_and_remaining_limit(){
        let(mut e,lib)=setup();e.dims=ExactDimension3D::from_mm(2000,1000,20);
        let mut r=req(&e,SimulationDomain::ChemicalCorrosion,dec!(7),dec!(30),PlateBoundary::Corrosion{rate_per_face_mm_year:dec!(0.1),faces:2,min_residual_mm:dec!(12)});
        let run=|r:&SimulationRequest|run_case(&e,&lib,r,Support::Simple,false,10);
        let s=run(&r).unwrap();assert!(s.passed);assert_eq!(s.primary_value,dec!(6));assert_eq!(s.secondary_value,dec!(14));assert_eq!(s.allowable_limit,dec!(8));assert_eq!(s.contour_samples[5].value,dec!(17));
        if let PlateDetail::Corrosion{remaining_years_to_min,rate_total_mm_year,..}=s.plate.unwrap().detail{assert_eq!(remaining_years_to_min,dec!(40));assert_eq!(rate_total_mm_year,dec!(0.2));}else{panic!();}
        r.secondary_param=dec!(40);assert!(run(&r).unwrap().passed);
        r.secondary_param=dec!(41);assert!(!run(&r).unwrap().passed);
        r.secondary_param=dec!(120);let s=run(&r).unwrap();assert!(!s.passed);assert_eq!(s.secondary_value,Decimal::ZERO);
        assert!(matches!(s.plate.unwrap().detail,PlateDetail::Corrosion{penetrated:true,..}));
        r.load_param=dec!(10);assert!(run(&r).is_err());r.load_param=dec!(7);
        r.plate.as_mut().unwrap().boundary=PlateBoundary::Corrosion{rate_per_face_mm_year:Decimal::ZERO,faces:2,min_residual_mm:dec!(12)};
        assert!(run(&r).is_err());
    }
    #[test]
    fn emc_good_conductor_formula_only_no_magic_blend(){
        let(mut e,mut lib)=setup();e.dims=ExactDimension3D::from_mm(2000,1000,1);
        let mut r=req(&e,SimulationDomain::ElectromagneticEmc,dec!(1),dec!(15),PlateBoundary::Emc);
        let run=|e:&EngineeringEntity,lib:&PropertyLibrary,r:&SimulationRequest|run_case(e,lib,r,Support::Simple,false,10);
        let s=run(&e,&lib,&r).unwrap();assert!(s.passed);assert!((s.primary_value-dec!(17.258147)).abs()<dec!(0.000002));assert!((s.secondary_value-dec!(0.503292121)).abs()<dec!(0.000000002));
        assert_eq!(s.contour_samples[0].value,Decimal::ZERO);assert_eq!(s.contour_samples[10].value,s.primary_value);
        r.secondary_param=dec!(18);assert!(!run(&e,&lib,&r).unwrap().passed);
        e.dims=ExactDimension3D::from_mm(2000,1000,2);let s2=run(&e,&lib,&r).unwrap();assert!(s2.passed);assert!((s2.primary_value-s.primary_value*dec!(2)).abs()<dec!(0.000002));
        let m=lib.profiles.get_mut("mat-steel-s355").unwrap();m.electromagnetic.electrical_conductivity_s_m=dec!(0.001);m.electromagnetic.relative_permittivity=dec!(10000);
        assert!(run(&e,&lib,&r).is_err());
        r.plate=None;assert!(run(&e,&lib,&r).is_err());
    }
}
