//! OBJ exchange for coordination envelopes, in millimetres.
use super::*;
use std::fmt::Write;

fn bounds(text: &str) -> Result<Vec<([i128; 3], [i128; 3])>, String> {
    let mut groups = Vec::new();
    let mut current: Option<([i128; 3], [i128; 3])> = None;
    for line in text.lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("o") => {
                groups.extend(current.take());
            }
            Some("v") => {
                let (lo, hi) = current.get_or_insert(([i128::MAX; 3], [i128::MIN; 3]));
                for j in 0..3 {
                    let n = words
                        .next()
                        .and_then(|w| w.parse::<f64>().ok())
                        .filter(|v| v.abs() <= 1e7)
                        .ok_or("坐标无效或超出范围")?;
                    lo[j] = lo[j].min(n.floor() as i128);
                    hi[j] = hi[j].max(n.ceil() as i128);
                }
            }
            _ => {}
        }
    }
    groups.extend(current);
    if groups.is_empty() || groups.len() > 1000 {
        return Err("需要 1–1000 个含顶点的 OBJ 对象".into());
    }
    for (lo, hi) in &mut groups {
        for j in 0..3 {
            hi[j] -= lo[j];
            if hi[j] == 0 {
                return Err("检测到零厚度对象，已取消导入".into());
            }
        }
    }
    Ok(groups)
}

impl EngCraftDesktopApp {
    fn obj_text(&self) -> String {
        let mut out = String::from("# Engos coordination envelopes (mm)\n");
        for (i, e) in self.doc.entities.iter().enumerate() {
            writeln!(out, "o {}", e.id).unwrap();
            let [x, y, z, l, w, h] = [
                e.origin.x,
                e.origin.y,
                e.origin.z,
                e.dims.length,
                e.dims.width,
                e.dims.height,
            ]
            .map(FixedLength::to_decimal_mm);
            for (a, b) in [(x, y), (x + l, y), (x + l, y + w), (x, y + w)] {
                writeln!(out, "v {a} {b} {z}\nv {a} {b} {}", z + h).unwrap();
            }
            for face in [
                [1, 7, 5, 3],
                [2, 4, 6, 8],
                [1, 3, 4, 2],
                [3, 5, 6, 4],
                [5, 7, 8, 6],
                [7, 1, 2, 8],
            ] {
                let [a, b, c, d] = face.map(|v| v + 8 * i);
                writeln!(out, "f {a} {b} {c} {d}").unwrap();
            }
        }
        out
    }
    fn obj_candidates(&self,bytes:&[u8])->Result<Vec<EngineeringEntity>,String>{
        let text=std::str::from_utf8(bytes).map_err(|e|e.to_string())?;
        let source_sha256=eng_bundle::sha256_bytes(bytes);
        let groups=bounds(text)?;
        // Keep only names of groups that actually contributed vertices, in the
        // same order as bounds(). Original input bytes remain untouched.
        let mut group_names=Vec::new();let mut name=String::new();let mut has_vertex=false;
        for line in text.lines(){
            let line=line.trim();let mut words=line.split_whitespace();
            match words.next(){
                Some("o")=>{if has_vertex{group_names.push(name.clone());}name=line[1..].trim().to_owned();has_vertex=false;},
                Some("v")=>has_vertex=true,_=>{}
            }
        }
        if has_vertex{group_names.push(name);}
        if group_names.len()!=groups.len(){return Err("OBJ group provenance mismatch".into());}
        Ok(groups.into_iter().enumerate().map(|(i,([x,y,z],[l,w,h]))|{
            let record=serde_json::json!({"format":"OBJ","coordinate_unit":"mm","source_sha256":source_sha256,"group_index":i+1,"source_group_name":group_names[i],"origin_mm":[x as i64,y as i64,z as i64],"size_mm":[l as i64,w as i64,h as i64],"quantization":"floor_min_ceil_max"});
            EngineeringEntity {
                id:Uuid::new_v4(),name:format!("OBJ 参照 {}",self.doc.entities.len()+i+1),
                assembly_group:"OBJ".into(),storey:"L01".into(),category:EntityCategory::SketchExtrusion,
                origin:FixedPoint3D::from_mm(x,y,z),dims:ExactDimension3D::from_mm(l,w,h),
                cylinder:None,openings:vec![],param_bindings:Default::default(),classification:TagClassification::Draft,
                property_id:None,property_overrides:std::collections::BTreeMap::from([(eng_bim::REFERENCE_ENVELOPE_KEY.into(),record.to_string())]),
                time:eng_bim::TimeConstraint{phase_label:"Reference only".into(),..Default::default()},locked_by:None,color_hex:"#708aa7".into(),
            }
        }).collect())
    }
    pub(super) fn obj_menu(&mut self, ui: &mut Ui) {
        ui.label(crate::localize::tr(ui.ctx(),"OBJ · 毫米 · 仅包围盒，不保留网格与材质"));
        if ui.button(crate::localize::tr(ui.ctx(),"导出 exports/model.obj")).clicked() {
            self.save_export_file("model.obj", self.obj_text().as_bytes());
            ui.close_menu();
        }
        if ui.button(crate::localize::tr(ui.ctx(),"预览 OBJ 参照外包")).clicked() {
            let result = std::fs::read(self.export_dir.join("import.obj"))
                .map_err(|e| e.to_string()).and_then(|bytes|self.obj_candidates(&bytes));
            match result {
                Err(e) => self.notify(e, true),
                Ok(items) => self.stage("OBJ 参照外包（非实体）".into(),items),
            }
            ui.close_menu();
        }
    }
}
#[test]
fn coordination_obj() {
    let app = EngCraftDesktopApp::initial();
    let boxes = bounds(&app.obj_text()).unwrap();
    assert_eq!(boxes.len(), app.doc.entities.len());
    assert_eq!(boxes[0], ([-1000, -1000, -600], [18000, 12000, 600]));
    assert!(bounds("v nan 0 0").is_err());
}

#[test]
fn r01_actual_obj_preview_confirm_unknown_quantity_and_interop(){
    use crate::compact_ui_tests::{full_click,capture};
    let mut a=EngCraftDesktopApp::blank();
    let dir=std::env::temp_dir().join(format!("engos-r01-{}",Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();a.export_dir=dir.clone();
    let bytes=b"o Synthetic-L\nv 0 0 0\nv 1000 1000 1000\nv 0 500 1000\nf 1 2 3\n";
    std::fs::write(dir.join("import.obj"),bytes).unwrap();
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"导入");full_click(&mut a,&ctx,"OBJ 交换");
    full_click(&mut a,&ctx,"预览 OBJ 参照外包");
    assert!(a.proposal_has_pending());assert!(a.doc.entities.is_empty());
    capture(&mut a,"R01_obj_preview");a.ui_lang=UiLang::EnUs;capture(&mut a,"R01_obj_preview_en");a.ui_lang=UiLang::ZhCn;
    full_click(&mut a,&ctx,"确认添加");assert_eq!(a.doc.entities.len(),1);
    let reference=a.doc.entities[0].clone();
    assert_eq!(eng_bim::reference_geometry_status(&reference),eng_bim::ReferenceGeometryStatus::ReferenceEnvelope);
    assert!(eng_qto::measurement_trace(&reference).is_err());
    assert!(a.qto.lines.is_empty());assert!(!a.qto.geometry_issues.is_empty());assert_eq!(a.qto.schedule_days,0);assert_eq!(a.constraints.total_schedule_days,0);assert!(eng_interop::validate_solid_export(&[reference.clone()]).is_err());
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"导出");full_click(&mut a,&ctx,"IFC 4.3 实体（本机）");
    assert_eq!(a.manager.report.as_ref().unwrap().0,"IFC 4.3 导出阻断");assert_eq!(std::fs::read_dir(&dir).unwrap().count(),1);
    capture(&mut a,"R01_obj_ifc_blocked");a.manager.report=None;
    assert_eq!(std::fs::read(dir.join("import.obj")).unwrap(),bytes);
    let mut native=reference.clone();native.id=Uuid::new_v4();native.name="Native solid control".into();native.assembly_group="Native".into();native.property_overrides.clear();
    assert_eq!(eng_qto::measurement_trace(&native).unwrap().physical_net_volume_m3,Some(rust_decimal_macros::dec!(1)));
    assert_eq!(eng_constraints::spatial_pair(&reference,&native).basis,eng_constraints::SpatialBasis::BoundsOnly);
    let mut legacy=reference.clone();legacy.property_overrides.clear();
    assert_eq!(eng_bim::reference_geometry_status(&legacy),eng_bim::ReferenceGeometryStatus::LegacySuspect);
    assert!(eng_qto::measurement_trace(&legacy).is_err());assert!(eng_interop::validate_solid_export(&[legacy.clone()]).is_err());
    legacy.name="Changed name".into();assert!(legacy.is_reference_geometry());
    legacy.name="OBJ 参照 old".into();legacy.assembly_group="Changed group".into();assert!(legacy.is_reference_geometry());
    let mut invalid=reference.clone();invalid.property_overrides.insert(eng_bim::REFERENCE_ENVELOPE_KEY.into(),"invalid".into());assert_eq!(eng_bim::reference_geometry_status(&invalid),eng_bim::ReferenceGeometryStatus::InvalidProvenance);
    assert!(eng_phase4::screening_variant(&reference,"mat-steel-s355",rust_decimal_macros::dec!(200)).is_err());
    let mut assigned=reference.clone();
    let seed=seed::build_seed_project();let ctrl=seed.entities.iter().find(|e|e.category==EntityCategory::BimColumn).unwrap();
    assigned.classification=ctrl.classification.clone();assigned.property_id=ctrl.property_id.clone();
    let q=eng_qto::run_qto(&[assigned],&seed.property_library);assert!(q.lines.is_empty());assert!(!q.geometry_issues.is_empty());assert_eq!(q.total_mass_kg,rust_decimal::Decimal::ZERO);
    let req=eng_sim::SimulationRequest{entity_id:reference.id,domain:eng_sim::SimulationDomain::PhysicalStructural,load_param:rust_decimal_macros::dec!(2),secondary_param:rust_decimal_macros::dec!(200),structural_load_kind:Default::default(),structural_point_kn:rust_decimal::Decimal::ZERO,structural_screen_factor:rust_decimal::Decimal::ONE,plate:None};
    let mut bound=reference.clone();bound.property_id=ctrl.property_id.clone();assert!(eng_sim::run_simulation(&bound,&seed.property_library,&req).is_err());
    let packed=eng_bundle::pack_ecp_bundle(&a.export_snapshot()).unwrap();let restored=eng_bundle::unpack_ecp_bundle(&packed).unwrap().1;
    assert_eq!(restored.entities[0].property_overrides,reference.property_overrides);assert!(restored.entities[0].is_reference_geometry());
    a.stage("first candidate".into(),vec![native.clone()]);assert!(a.proposal_has_pending());a.stage("must not replace".into(),vec![]);a.accept_proposal();assert_eq!(a.doc.entities.last().unwrap().id,native.id);
    a.selected_id=Some(native.id);
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"导出");full_click(&mut a,&ctx,"IFC 4.3 · 当前构件");
    assert_eq!(a.manager.report.as_ref().unwrap().0,"IFC 4.3 实体导出");
    assert_eq!(std::fs::read(dir.join("import.obj")).unwrap(),bytes);a.manager.report=None;
    a.selected_id=Some(reference.id);a.switch_module(ModuleId::Props);capture(&mut a,"R01_reference_props");a.ui_lang=UiLang::EnUs;capture(&mut a,"R01_reference_props_en");a.switch_module(ModuleId::Features);capture(&mut a,"R01_tree_en");
}
