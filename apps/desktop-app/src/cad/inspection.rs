//! Read-only material geometry inspection, and a shared real-geometry gate for
//! editing. No envelope is promoted to a solid.
use super::*;

struct GeometryCheck {
    body:Body,
    basis:&'static str,
    volume_m3:f64,
    surface_m2:f64,
    footprint_m2:f64,
    bound_m3:f64,
}
fn stale(e:&EngineeringEntity)->bool{["cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|e.property_overrides.get(*k).is_some_and(|v|v=="true"))}
fn inspect(e:&EngineeringEntity)->Res<GeometryCheck>{
    if e.is_reference_geometry(){return Err("参照仅外包尺寸，不提供实体几何净量");}
    if stale(e){return Err("模型来源待复核，不提供当前几何通过结论");}
    if e.cylinder.is_some(){return Err("当前层体体检不核验原生圆柱/圆管；专用模型范围单独处理");}
    if !eng_constraints::valid_spatial_source(e){return Err("工程外界尺寸或坐标无效");}
    let has_layers=e.property_overrides.contains_key(KEY);
    if has_layers&&!e.openings.is_empty(){return Err("原生洞口与层体不可混合体检");}
    let (body,basis)=if !e.openings.is_empty(){
        (native_opening_body(e)?,"native_opening")
    }else if has_layers {
        (Body::load(e)?,"stored_layers")
    }else if eng_constraints::is_plain_solid_box(e){
        (Body::load(e)?,"native_box")
    }else{return Err("仅存外包尺寸，没有已核实心或真实层体证据");};
    body.validate_layers()?;
    if body.0.len()>128{return Err("体检层数超出已核范围");}
    let mut bounds=(f64::INFINITY,f64::INFINITY,f64::NEG_INFINITY,f64::NEG_INFINITY);
    let mut footprint=MultiPolygon(vec![]);let mut surface=0.;let mut points=0usize;
    for (i,l) in body.0.iter().enumerate(){
        if !l.area.is_valid()||!l.area.unsigned_area().is_finite()||l.lo<0.||l.hi>1e7{return Err("材料层拓扑或坐标无效");}
        let b=l.area.bounding_rect().ok_or("材料层没有真实边界")?;
        bounds.0=bounds.0.min(b.min().x);bounds.1=bounds.1.min(b.min().y);
        bounds.2=bounds.2.max(b.max().x);bounds.3=bounds.3.max(b.max().y);
        for ring in l.area.0.iter().flat_map(rings){
            points+=ring.0.len();if points>50000||ring.0.iter().any(|q|!q.x.is_finite()||!q.y.is_finite()||q.x.abs()>1e7||q.y.abs()>1e7){
                return Err("材料层点数或坐标超出已核范围");
            }
            surface+=ring.0.windows(2).map(|w|len(w[0]-w[1])).sum::<f64>()*(l.hi-l.lo);
        }
        footprint=footprint.union(&l.area);
        // Actual top/bottom exposed material, subtract adjacent contact area.
        for j in [i.checked_sub(1),Some(i+1)]{
            surface+=match j.and_then(|j|body.0.get(j)){
                Some(adj) if adj.hi==l.lo||adj.lo==l.hi=>l.area.difference(&adj.area).unsigned_area(),
                _=>l.area.unsigned_area()
            };
        }
    }
    let [x,y,z]=[e.dims.length,e.dims.width,e.dims.height].map(mm);
    if bounds.0.abs()>0.002||bounds.1.abs()>0.002||(bounds.2-x).abs()>0.002||(bounds.3-y).abs()>0.002||
        body.0[0].lo.abs()>0.002||(body.height()-z).abs()>0.002 {return Err("材料轮廓外界与工程尺寸不一致");}
    let volume=body.volume()/1e9;
    if has_layers&&e.property_overrides.get("cad.volume_m3").and_then(|v|v.parse::<f64>().ok()).is_none_or(|v|!v.is_finite()){
        return Err("实际层体净量记录缺失或无效");
    }
    let measured=eng_qto::measure_entity_exact(e).net_volume_m3.to_string().parse::<f64>().map_err(|_|"工程量净量无效")?;
    if !volume.is_finite()||volume<=0.||!surface.is_finite()||!footprint.unsigned_area().is_finite()||
        (measured-volume).abs()>1e-8_f64.max(volume.abs()*1e-8){return Err("实际层体积分与记录净量不一致");}
    Ok(GeometryCheck{body,basis,volume_m3:volume,surface_m2:surface/1e6,footprint_m2:footprint.unsigned_area()/1e6,bound_m3:x*y*z/1e9})
}
pub(super) fn verified_projection_body(e:&EngineeringEntity)->Res<Body>{Ok(inspect(e)?.body)}
pub(super) fn editable_body(e:&EngineeringEntity)->Res<Body>{
    if e.property_overrides.contains_key(eng_bim::KERNEL_BREP_KEY){return Err("FreeCAD实体须使用真实内核特征重算；禁止原生编辑覆盖内核证据");}
    if e.locked_by.is_some(){return Err("构件已锁定，请先解锁");}
    if e.param_bindings!=Default::default(){return Err("构件存在外部几何参数绑定，须先解除后操作");}
    if e.cylinder.is_some()||!e.openings.is_empty()||e.property_overrides.contains_key(eng_bim::BOX_GIRDER_KEY)||e.property_overrides.contains_key(eng_bim::VERTICAL_TANK_KEY){
        return Err("当前通用特征仅支持真实水平层体或实心矩形；原生洞口、圆柱与专用截面需独立操作");
    }
    Ok(inspect(e)?.body)
}
fn bi<'a>(en:bool,zh:&'a str,english:&'a str)->&'a str{if en{english}else{zh}}
impl EngCraftDesktopApp{
    pub(super) fn show_model_geometry_check(&mut self,ctx:&egui::Context){
        let en=self.ui_lang==UiLang::EnUs;let title=bi(en,"实体几何体检","Solid geometry check");
        let Some(e)=self.doc.entities.iter().find(|e|Some(e.id)==self.selected_id)else{self.notify("请先选择待核实体",true);return;};
        let sha=eng_bundle::model_geometry_sha256(e);
        let mut lines=vec![format!("{} · {}",e.name,e.id),format!("{} R{} · SHA256 {}",bi(en,"只读快照","Read-only snapshot"),self.doc.revision,sha),
            format!("{} XYZ [{} / {} / {}] mm",bi(en,"存储外界原点","Stored bounds origin"),e.origin.x.to_decimal_mm(),e.origin.y.to_decimal_mm(),e.origin.z.to_decimal_mm()),
            format!("{} XYZ [{} / {} / {}] mm",bi(en,"存储外界尺寸（非实体量）","Stored bounds size (not solid quantity)"),e.dims.length.to_decimal_mm(),e.dims.width.to_decimal_mm(),e.dims.height.to_decimal_mm())];
        match inspect(e){
            Ok(v)=>{
                lines.push(format!("{}: {}",bi(en,"已核几何来源","Checked geometry basis"),match v.basis{
                    "native_box"=>bi(en,"原生真实实心矩形","Native verified solid rectangle"),
                    "native_opening"=>bi(en,"原生已核贯通洞口实际层体","Actual layers of verified native through openings"),
                    _=>bi(en,"真实存储水平层轮廓","Actual stored horizontal layer profiles")}));
                lines.push(format!("{} {:.9} m³",bi(en,"真实材料净体积","Actual net material volume"),v.volume_m3));
                lines.push(format!("{} {:.9} m³",bi(en,"外包体积（仅对照）","Envelope volume (comparison only)"),v.bound_m3));
                lines.push(format!("{} {:.6} m² · {} {:.6} m²",bi(en,"实际投影面积","Actual projected area"),v.footprint_m2,bi(en,"实际材料表面积","Actual material surface area"),v.surface_m2));
                lines.push(bi(en,"层：世界Z区间 mm | 净面积 mm² | 材料量 m³ | 内孔数","Layer: world Z interval mm | net area mm² | material m³ | inner holes").into());
                for l in &v.body.0{
                    let area=l.area.unsigned_area();let hole=l.area.0.iter().map(|p|p.interiors().len()).sum::<usize>();
                    lines.push(format!("[{:.3}, {:.3}) | {:.3} | {:.9} | {}",mm(e.origin.z)+l.lo,mm(e.origin.z)+l.hi,area,area*(l.hi-l.lo)/1e9,hole));
                }
            },
            Err(err)=>{
                lines.push(format!("{}: {}",bi(en,"未核验实体量","Solid quantity not verified"),crate::localize::tr_message(ctx,err)));
                lines.push(bi(en,"不以外包尺寸补造材料量。","No material volume inferred from bounds.").into());
            }
        }
        lines.push(bi(en,"只读物理几何检查；非商业计量、NRM2确认、碰撞全场景或专业认证。","Read-only physical geometry check; not commercial measurement, NRM2 approval, whole-scene clash clearance or professional certification.").into());
        self.show_report(title,lines.join("\n"));
    }
    pub(super) fn show_model_source_trace(&mut self){
        let en=self.ui_lang==UiLang::EnUs;let title=bi(en,"实体来源追溯","Solid source trace");
        let Some(e)=self.doc.entities.iter().find(|e|Some(e.id)==self.selected_id)else{self.notify("请先选择待核实体",true);return;};
        let sha=eng_bundle::model_geometry_sha256(e);
        let mut lines=vec![format!("{} · {}",e.name,e.id),format!("{} R{} · SHA256 {}",bi(en,"只读快照","Read-only snapshot"),self.doc.revision,sha)];
        let Some(id)=e.property_overrides.get("cad.latest_feature_id").and_then(|v|Uuid::parse_str(v).ok())else{
            lines.push(bi(en,"没有可验证的最新特征绑定；旧构件不伪造历史。","No verified latest feature link; legacy history is not fabricated.").into());self.show_report(title,lines.join("\n"));return;
        };
        let latest=self.doc.model_features.iter().filter(|f|f.id==id).collect::<Vec<_>>();
        let current=latest.len()==1&&latest[0].applied&&latest[0].review_reason.is_none()&&!stale(e)&&
            latest[0].outputs.iter().any(|o|o.entity_id==e.id&&o.geometry_sha256==sha);
        lines.push(format!("{}: {}",bi(en,"当前源状态","Current source state"),if current{bi(en,"已记录且几何摘要一致","Recorded; geometry digest matches")}else{bi(en,"待复核 / 不匹配","Review required / mismatch")}));
        let mut queue=vec![(id,0usize)];let mut visited=std::collections::BTreeSet::new();
        lines.push(bi(en,"实际前置链（当前记录版本）","Actual predecessor chain (recorded versions)").into());
        while let Some((id,level))=queue.pop(){
            if !visited.insert(id){continue;}
            if visited.len()>512{lines.push(bi(en,"链过大，仅显示前512项","Chain exceeds display cap; first 512 shown").into());break;}
            let found=self.doc.model_features.iter().filter(|f|f.id==id).collect::<Vec<_>>();
            if found.len()!=1{lines.push(format!("{} {} · {}",level,id,bi(en,"缺失或重复","Missing or duplicate")));continue;}
            let f=found[0];lines.push(format!("{} · {} · {} · v{} R{} · {}",level,id,f.operation,f.version,f.committed_revision,if f.applied&&f.review_reason.is_none(){bi(en,"已记录","Recorded")}else{bi(en,"待复核/撤销","Review/undone")}));
            if let Some(reason)=&f.review_reason{lines.push(format!("{}: {}",bi(en,"原始复核记录","Original review record"),reason));}
            if let Some(sk)=&f.sketch{
                let versions=std::iter::once(&self.doc.cad_sketch).chain(self.doc.cad_sketch_archive.iter()).filter(|v|v.get("id").and_then(|v|v.as_str())==Some(sk.sketch_id.to_string().as_str())).filter_map(|v|v.get("version").and_then(|v|v.as_u64())).collect::<Vec<_>>();
                lines.push(format!("{} {} v{} → {:?} · {}",bi(en,"来源草图","Source sketch"),sk.sketch_id,sk.version,versions,if versions.as_slice()==[sk.version]{bi(en,"一致","Match")}else{bi(en,"待复核","Review")}));
            }
            for pre in &f.predecessors{
                let expected=f.predecessor_versions.iter().find(|p|p.id==*pre).map(|p|p.version);
                let actual=self.doc.model_features.iter().find(|p|p.id==*pre).map(|p|p.version);
                lines.push(format!("{} {} v{:?} → v{:?}",bi(en,"前置","Predecessor"),pre,expected,actual));
                queue.push((*pre,level+1));
            }
            for out in &f.outputs{lines.push(format!("{} {} · {} m³",bi(en,"记录输出","Recorded output"),out.entity_id,out.net_volume_m3));}
        }
        // Direct and transitive dependents of selected feature, not every record
        // sharing the primary UUID.
        let mut frontier=vec![id];let mut downstream=std::collections::BTreeSet::new();
        while let Some(q)=frontier.pop(){
            for f in self.doc.model_features.iter().filter(|f|f.applied&&f.predecessors.contains(&q)){
                if downstream.len()<512&&downstream.insert(f.id){frontier.push(f.id);}
            }
        }
        lines.push(format!("{} {}: {}",bi(en,"后续已应用依赖","Downstream applied dependencies"),downstream.len(),downstream.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")));
        lines.push(bi(en,"只读追溯；不自动重建、改变来源或重新签发历史。","Read-only trace; no implicit rebuild, source change or reissue.").into());
        self.show_report(title,lines.join("\n"));
    }
}

#[cfg(test)]
mod tests{
use super::*;
use crate::compact_ui_tests::{full_click,capture_context};
fn fixture()->EngineeringEntity{
    let mut e=seed::build_seed_project().entities[1].clone();e.category=EntityCategory::BimBeam;e.id=Uuid::new_v4();e.name="R18E ACTUAL 4×3×2 through hole".into();e.origin=FixedPoint3D::ORIGIN;e.dims=ExactDimension3D::from_mm(4000,3000,2000);e.param_bindings=Default::default();e.property_overrides.clear();e.openings.clear();e.cylinder=None;e.locked_by=None;
    let hole=box_region(1000.,1000.).map_coords(|q|q+p(1500.,1000.));Body(vec![Layer{lo:0.,hi:2000.,area:box_region(4000.,3000.).difference(&hole)}]).store(&mut e).unwrap();e
}
#[test]
fn r18e_actual_inspection_readonly_hole_and_unknown(){
    let e=fixture();let v=inspect(&e).unwrap();assert_eq!(v.volume_m3,22.);assert_eq!(v.bound_m3,24.);assert_eq!(v.footprint_m2,11.);assert_eq!(v.surface_m2,58.);
    let mut a=EngCraftDesktopApp::blank();a.doc.entities=vec![e.clone()];a.selected_id=Some(e.id);a.switch_module(ModuleId::Features);let before=a.doc.entities.clone();
    for en in [false,true]{a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        full_click(&mut a,&ctx,if en{"Model inspection"}else{"模型检查"});full_click(&mut a,&ctx,if en{"Solid geometry check"}else{"实体几何体检"});
        let (_,body)=a.manager.report.as_ref().unwrap();for s in ["22.000000000","24.000000000","11.000000","58.000000"]{assert!(body.contains(s),"{body}");}
        capture_context(&mut a,&ctx,if en{"R18E_en_geometry"}else{"R18E_zh_geometry"});a.manager.report=None;assert_eq!(a.doc.entities,before);
    }
    let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.doc).unwrap()).unwrap();assert_eq!(inspect(&doc.entities[0]).unwrap().volume_m3,22.);
    let mut invalid=e.clone();invalid.property_overrides.insert("cad.volume_m3".into(),"24".into());assert!(inspect(&invalid).is_err());
    let mut unknown=e.clone();unknown.category=EntityCategory::MepEquipment;unknown.property_overrides.clear();assert!(inspect(&unknown).is_err());assert!(editable_body(&unknown).is_err());
    a.doc.entities=vec![unknown];a.ui_lang=UiLang::EnUs;let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"Model inspection");full_click(&mut a,&ctx,"Solid geometry check");
    assert!(a.manager.report.as_ref().unwrap().1.contains("No material volume inferred"));capture_context(&mut a,&ctx,"R18E_en_unknown_refusal");a.manager.report=None;
    let mut locked=e.clone();locked.locked_by=Some("reviewer".into());assert!(inspect(&locked).is_ok());assert!(editable_body(&locked).is_err());
    println!("R18E 4×3×2m minus 1×1m through hole: actual22m3, bounds24m3, footprint11m2, exposed58m2; exact ECP reopen, unknown equipment bounds refused.");
}
}
#[cfg(test)]
#[test]
fn r18e_actual_source_trace_and_feature_preview_source_change(){
    use crate::compact_ui_tests::{full_click,capture_context,click};
    let mut a=EngCraftDesktopApp::blank();a.cad_open(Rect);a.cad.place(p(0.,0.)).unwrap();a.cad.place(p(4000.,3000.)).unwrap();click(&mut a,"应用草图");click(&mut a,"拉伸");a.cad.depth=2000.;a.cad.model.name="R18E SOURCE SOLID".into();crate::compact_ui_tests::capture(&mut a,"R18E_zh_extrude_preview");assert!(a.cad.preview.is_some());click(&mut a,"✓ 确认特征  Enter");let id=a.doc.entities[0].id;let first=a.doc.model_features[0].id;let sketch=a.doc.model_features[0].sketch.as_ref().unwrap().sketch_id;
    a.selected_id=Some(id);let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"直孔");a.cad.depth=1000.;a.cad.size=100.;a.cad.hole=p(500.,500.);capture_context(&mut a,&ctx,"R18E_zh_hole_preview");assert!(a.cad.preview.is_some(),"{:?}",a.cad.preview_error);
    let key=a.cad.preview_key.unwrap();let original=a.doc.entities[0].clone();a.doc.entities[0].locked_by=Some("reviewer".into());assert!(a.confirm_model_feature(key).is_err());assert_eq!(a.doc.entities[0].dims,original.dims);a.doc.entities[0]=original;capture_context(&mut a,&ctx,"R18E_zh_hole_review");click(&mut a,"✓ 确认特征  Enter");assert_eq!(a.doc.model_features.len(),2);let last=a.doc.model_features[1].id;
    a.selected_id=Some(id);a.ui_lang=UiLang::EnUs;let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"Model inspection");full_click(&mut a,&ctx,"Solid source trace");let report=&a.manager.report.as_ref().unwrap().1;
    for s in [&first.to_string(),&last.to_string(),&sketch.to_string(),"Recorded; geometry digest matches","Actual predecessor chain"]{assert!(report.contains(s),"{report}");}capture_context(&mut a,&ctx,"R18E_en_source_trace");a.manager.report=None;
    let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.doc).unwrap()).unwrap();let mut b=EngCraftDesktopApp::blank();b.doc=doc;b.cad.restore(&b.doc);b.refresh_model_feature_reviews();b.selected_id=Some(id);b.show_model_source_trace();assert!(b.manager.report.as_ref().unwrap().1.contains("已记录且几何摘要一致"));
    let mut unknown=a.doc.entities[0].clone();unknown.category=EntityCategory::MepEquipment;unknown.property_overrides.clear();a.doc.entities[0]=unknown.clone();a.cad.op=Op::None;a.ui_lang=UiLang::ZhCn;let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"直孔");capture_context(&mut a,&ctx,"R18E_zh_feature_unknown_refused");assert!(a.cad.preview.is_none());assert_eq!(a.doc.entities[0],unknown);
}
