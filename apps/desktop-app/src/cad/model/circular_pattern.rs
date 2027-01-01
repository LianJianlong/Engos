//! Bounded true world-Z rigid rotation: horizontal layers, not a B-rep approximation.
use super::*;

fn supported(e:&EngineeringEntity)->Res<Body>{
    if !matches!(e.category,EntityCategory::SketchExtrusion|EntityCategory::BimColumn|EntityCategory::BimSlab){
        return Err("圆周阵列仅支持常规实体、柱或板；其他专业构件方向语义待实现");
    }
    if e.property_overrides.get("cad.source_sketch_stale").is_some_and(|s|s=="true"){return Err("来源草图待复核，禁止生成圆周阵列");}
    let body=body_transaction::checked_body(e)?;
    let vertices:usize=body.0.iter().flat_map(|l|l.area.0.iter()).flat_map(rings).map(|r|r.0.len()).sum();
    if body.0.len()>64||vertices>10000{return Err("圆周阵列层体复杂度超过支持范围");}
    if [e.origin.x,e.origin.y,e.origin.z,e.dims.length,e.dims.width,e.dims.height].iter().any(|v|mm(*v).abs()>1e7){
        return Err("圆周阵列坐标或尺寸超出支持范围");
    }
    Ok(body)
}
/// Transform all exterior and interior rings, preserving holes, layer heights and
/// actual geometric volume. Input XY coordinates are *world millimetres*.
/// Source origin is not pivot: position rotates as well as local orientation.
pub(super) fn rotate_world_z(src:&EngineeringEntity,body:&Body,center:P,angle:f64)->Res<EngineeringEntity>{
    let delta=origin(src)-center;
    let frame=XYFrame{origin_x_mm:center.x,origin_y_mm:center.y,rotation_deg:angle};
    if !frame.valid(){return Err("圆周阵列旋转参数无效");}
    let (sin,cos)=frame.basis();
    let moved=p(center.x+cos*delta.x-sin*delta.y,center.y+sin*delta.x+cos*delta.y);
    if moved.x.abs()>1e7||moved.y.abs()>1e7{return Err("圆周阵列坐标或尺寸超出支持范围");}
    let fixed=|v:f64|FixedLength::from_nm((v*1e6).round() as i128);
    let mut out=src.clone();out.origin.x=fixed(moved.x);out.origin.y=fixed(moved.y);
    // Keep local rotation separate from world translation to preserve significant digits.
    let mut b=body.clone();
    for l in &mut b.0{
        l.area=l.area.map_coords(|q|p(cos*q.x-sin*q.y,sin*q.x+cos*q.y));
        if !l.area.is_valid(){return Err("圆周阵列旋转后轮廓无效");}
    }
    if (b.volume()-body.volume()).abs()>body.volume().max(1.)*1e-10{return Err("圆周阵列旋转后净体积不守恒");}
    b.store(&mut out)?;
    let checked=body_transaction::checked_body(&out)?;
    if (checked.volume()-body.volume()).abs()>body.volume().max(1.)*1e-9{return Err("圆周阵列旋转后净体积不守恒");}
    Ok(out)
}
pub(super) fn overlap(a:&EngineeringEntity,x:&Body,b:&EngineeringEntity,y:&Body)->bool{
    let shift=origin(b)-origin(a);
    // Both members share the exact same Z layers/elevation. An XY intersection
    // inside matching layers is a volumetric clash. Boundary-only contact allowed.
    for (l,r) in x.0.iter().zip(&y.0){
        let region=r.area.map_coords(|q|q+shift);
        let Some(ar)=l.area.bounding_rect()else{return true};
        let Some(br)=region.bounding_rect()else{return true};
        if ar.max().x<=br.min().x||br.max().x<=ar.min().x||ar.max().y<=br.min().y||br.max().y<=ar.min().y{continue;}
        if l.area.intersection(&region).unsigned_area()*(l.hi-l.lo)>1e-3{return true;}
    }
    false
}
impl Cad{
    pub(super) fn circular_copies(&self,src:&EngineeringEntity)->Res<Vec<EngineeringEntity>>{
        self.validate_feature_parameters()?;
        let body=supported(src)?;
        let vertices:usize=body.0.iter().flat_map(|l|l.area.0.iter()).flat_map(rings).map(|r|r.0.len()).sum();
        if vertices.saturating_mul(self.count)>100000{return Err("圆周阵列层体复杂度超过支持范围");}
        let center=self.hole;
        let mut members=vec![(src.clone(),body.clone())];
        for i in 1..self.count{
            let angle=self.model.angle*(i as f64)*if self.reverse{-1.}else{1.};
            let mut item=rotate_world_z(src,&body,center,angle)?;
            item.id=Uuid::new_v4();item.locked_by=None;item.classification=TagClassification::Draft;
            item.name=format!("{} · CP {}",src.name,i+1);
            // Do not attach another component's reviewed commercial quantities,
            // source evidence or audit records to the new independent identity.
            item.property_overrides.retain(|k,_|!k.starts_with("qto."));
            item.time.predecessors.clear();
            let b=Body::load(&item)?;
            if members.iter().any(|(e,other)|overlap(e,other,&item,&b)){return Err("圆周阵列成员存在实际层体体积重叠；请扩大半径或调整角度");}
            members.push((item,b));
        }
        Ok(members.into_iter().skip(1).map(|(e,_)|e).collect())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::compact_ui_tests::{capture,click,full_click};
    use rust_decimal_macros::dec;
    fn fixture()->EngCraftDesktopApp{
        let mut a=EngCraftDesktopApp::blank();
        let seed=seed::build_seed_project();
        let mut e=seed.entities.iter().find(|e|e.category==EntityCategory::BimColumn).unwrap().clone();
        e.id=Uuid::new_v4();e.name="Synthetic solid 1000x600x1000".into();e.origin.x=FixedLength::from_mm(10000);e.origin.y=FixedLength::from_mm(0);e.origin.z=FixedLength::from_mm(0);e.dims=ExactDimension3D::from_mm(1000,600,1000);e.cylinder=None;e.openings.clear();e.param_bindings=Default::default();e.locked_by=None;e.property_overrides.clear();e.time.predecessors.clear();
        let pbs=eng_tags::PbsTag::new("ENG",eng_tags::RibaStage::S4TechnicalDesign,"L01","Ss_20","STR",1,"Synthetic solid").unwrap();
        let cbs=eng_tags::CbsTag::new("rics-nrm-intl","CBS-1","NRM2-1","Synthetic measured solid","m3",None).unwrap();
        e.classification=TagClassification::Classified{pbs,cbs};
        a.doc.property_library=seed.property_library;
        a.selected_id=Some(e.id);a.doc.entities.push(e);a.recompute_all();a.switch_module(ModuleId::Features);a
    }
    #[test]
    fn actual_circular_pattern_coordinates_ui_history_qto_and_reopen(){
        let mut a=fixture();let source=a.doc.entities[0].clone();let n=a.doc.revision;
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        full_click(&mut a,&ctx,"插入");full_click(&mut a,&ctx,"建模特征");
        full_click(&mut a,&ctx,"圆周阵列");assert_eq!(a.cad.op.title(),"圆周阵列");
        capture(&mut a,"02E_zh_circular_preview");assert_eq!(a.doc.revision,n);assert_eq!(a.doc.entities,vec![source.clone()]);
        assert!(a.cad.preview.is_some(),"{:?}",a.cad.preview_error);
        let preview=a.cad.preview.clone().unwrap();
        assert_eq!((mm(preview.origin.x),mm(preview.origin.y),mm(preview.dims.length),mm(preview.dims.width)),(-600.,10000.,600.,1000.));
        a.ui_lang=UiLang::EnUs;capture(&mut a,"02E_en_circular_preview");a.ui_lang=UiLang::ZhCn;
        // Changing the actual source without changing the revision is still caught.
        let key=a.cad.preview_key.unwrap();a.doc.entities[0].origin.x=FixedLength::from_mm(11000);
        assert!(a.confirm_model_feature(key).unwrap_err().contains("来源或预览"));a.doc.entities[0]=source.clone();
        a.cad.model.angle=120.;a.cad.preview_key=None;capture(&mut a,"02E_zh_invalid_angles");assert!(a.cad.preview.is_none());assert_eq!(a.doc.entities,vec![source.clone()]);
        a.cad.model.angle=90.;capture(&mut a,"02E_zh_valid_again");click(&mut a,"✓ 确认特征  Enter");
        assert_eq!(a.doc.revision,n+1);assert_eq!(a.doc.entities.len(),4);assert_eq!(a.doc.entities[0],source);
        let expected=[(-600.,10000.,600.,1000.),(-11000.,-600.,1000.,600.),(0.,-11000.,600.,1000.)];
        for (e,v) in a.doc.entities[1..].iter().zip(expected){
            assert_eq!((mm(e.origin.x),mm(e.origin.y),mm(e.dims.length),mm(e.dims.width)),v);
            assert_eq!(eng_qto::measure_entity_exact(e).net_volume_m3,dec!(0.6));
            assert!(e.classification.pbs().is_none());
        }
        let feature=a.doc.model_features[0].clone();assert_eq!(feature.operation,"circular_pattern_z");
        assert_eq!(feature.parameters["count_including_source"],4);assert_eq!(feature.inputs[0].entity_id,source.id);assert_eq!(feature.outputs.len(),3);
        assert!(feature.review_reason.is_none());
        assert_eq!(a.qto.lines.len(),1);assert_eq!(a.qto.unclassified_draft_ids.len(),3);
        let ids=a.doc.entities.iter().map(|e|e.id).collect::<Vec<_>>();
        capture(&mut a,"02E_zh_circular_committed");a.model_history(false);assert_eq!(a.doc.entities.len(),1);a.model_history(true);assert_eq!(a.doc.entities.iter().map(|e|e.id).collect::<Vec<_>>(),ids);
        // Classification is explicit and independent. After tagging all four, QTO equals four real solids.
        let mut pbs=source.classification.pbs().unwrap().clone();let cbs=source.classification.cbs().unwrap().clone();
        for (i,e) in a.doc.entities.iter_mut().enumerate().skip(1){pbs.sequence=(i+1) as u32;e.classification=TagClassification::Classified{pbs:pbs.clone(),cbs:cbs.clone()};}
        a.recompute_all();assert_eq!(a.qto.lines.len(),4);assert_eq!(a.qto.lines.iter().map(|l|l.raw_quantity).sum::<rust_decimal::Decimal>(),dec!(2.4));
        a.switch_module(ModuleId::Qto);capture(&mut a,"02E_zh_circular_qto");
        let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,doc)=unpack_ecp_bundle(&bytes).unwrap();a.replace_document(doc);
        assert_eq!(a.doc.entities.iter().map(|e|e.id).collect::<Vec<_>>(),ids);assert_eq!(a.qto.lines.len(),4);assert!(a.doc.model_features[0].review_reason.is_none());
        a.doc.entities[0].origin.x=FixedLength::from_mm(11000);a.recompute_all();
        assert!(a.doc.model_features[0].review_reason.as_ref().unwrap().contains("原件几何"));assert!(a.doc.entities[1..].iter().all(|e|e.property_overrides.get("cad.feature_dependency_stale").is_some_and(|x|x=="true")));
    }
    #[test]
    fn hole_preservation_nonorthogonal_clockwise_and_overlap_rejection(){
        let a=fixture();let mut src=a.doc.entities[0].clone();
        let area=box_region(100.,60.).difference(&box_region(20.,20.).map_coords(|q|q+p(30.,20.)));
        let b=Body::solid(area,100.);b.store(&mut src).unwrap();
        src.property_overrides.insert("qto.manual_quantity_v1".into(),"Synthetic old host-only evidence".into());
        let mut c=Cad::default();c.op=Op::CircularPattern;c.count=3;c.model.angle=45.;c.hole=p(0.,0.);
        let copies=c.copies(Some(&src)).unwrap();assert_eq!(copies.len(),2);
        for t in &copies{
            let body=Body::load(t).unwrap();assert_eq!(body.0[0].area.0[0].interiors().len(),1);assert!((body.volume()-560000.).abs()<1e-5);
            assert_eq!(eng_qto::measure_entity_exact(t).net_volume_m3,dec!(0.00056));assert!(!t.property_overrides.contains_key("qto.manual_quantity_v1"));
        }
        c.reverse=true;let clockwise=c.copies(Some(&src)).unwrap();assert!(mm(copies[0].origin.y)>0.&&mm(clockwise[0].origin.y)<0.);
        c.hole=p(10050.,30.);c.model.angle=90.;assert!(c.copies(Some(&src)).unwrap_err().contains("体积重叠"));
        c.hole=p(0.,0.);c.model.angle=f64::NAN;assert!(c.copies(Some(&src)).is_err());
        c.model.angle=90.;src.locked_by=Some("Synthetic lock".into());assert!(c.copies(Some(&src)).is_err());
        src.locked_by=None;src.category=EntityCategory::MepEquipment;assert!(c.copies(Some(&src)).is_err());
        src.category=EntityCategory::BimColumn;src.property_overrides.insert("cad.volume_m3".into(),"0.00057".into());assert!(c.copies(Some(&src)).is_err());
    }
}
