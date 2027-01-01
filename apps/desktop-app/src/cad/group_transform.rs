use super::*;

fn supported(c:&Curve)->bool{
    matches!(c.kind,Line|Rect|Center|Circle|Circle3|Ellipse|Arc|Slot|ArcSlot|Poly|Spline|Path)
        && c.rule==Rule::Free && c.reference_id.is_none() && c.reference.is_none() &&
        c.dimension_expr.is_none() && !c.dim
}
fn finite(q:P)->bool{q.x.is_finite()&&q.y.is_finite()&&q.x.abs()<=1e7&&q.y.abs()<=1e7}
fn same_path(a:&[P],b:&[P])->bool{a.len()==b.len()&&a.iter().all(|q|b.iter().any(|v|near(*q,*v)))}
fn distinct(a:&Curve,b:&Curve)->Res<()>{
    if same_path(&a.sample()?,&b.sample()?)||
        (!a.construction&&!b.construction&&a.pts.iter().any(|q|b.pts.iter().any(|v|near(*q,*v)))) {
        return Err("集合变换与外部图元或其他副本重复或连接");
    }
    Ok(())
}
impl Cad {
    pub(super) fn group_transform_candidate(&self,name:&'static str)->Res<SketchTransformPreview>{
        let input=self.sketch_transform.clone();
        let selection=self.selected.ok_or("请选择集合中的主图元")?;
        if input.members.is_empty()||input.members.len()>64||self.drawing.curves.len()>2048{return Err("集合请选择1至64个图元，草图最多2048图元");}
        let mut selected=Vec::new();
        for id in &input.members {
            let i=self.drawing.curves.iter().position(|c|c.id==*id).ok_or("集合成员已不存在，请重新选择")?;
            if selected.contains(&i){return Err("集合成员身份重复");}
            let c=&self.drawing.curves[i];
            if !supported(c)||c.sample()?.len()>4096{return Err("集合仅支持无约束、无尺寸绑定的已核自由图元");}
            selected.push(i);
        }
        // Preserve the original document order inside each generated set.
        selected.sort_unstable();
        let external:Vec<_>=self.drawing.curves.iter().enumerate().filter(|(i,_)|!selected.contains(i)).collect();
        for (j,c) in &external{
            if selected.iter().any(|i|c.reference_id==Some(self.drawing.curves[*i].id)||c.reference==Some(*i)||
                self.drawing.curves[*i].pts.iter().any(|q|c.pts.iter().any(|v|near(*q,*v)))){
                let _=j;return Err("集合仍连接外部图元或被引用；请选完整关联轮廓");
            }
        }
        let move_only=name=="集合移动";
        let mirror=name=="任意直线镜像";
        let array=name=="矩形草图阵列";
        let mut shifts=vec![];
        let axis=input.mirror_b-input.mirror_a;
        if mirror{
            if !finite(input.mirror_a)||!finite(input.mirror_b)||len(axis)<=0.001{return Err("镜像轴须为两个不同且有限的局部坐标点");}
            shifts.push(p(0.,0.));
        }else if array{
            if input.rows==0||input.columns==0||input.rows>16||input.columns>16||
                input.rows*input.columns<2||input.rows*input.columns>32||
                !finite(input.delta)||(input.columns>1&&input.delta.x.abs()<=0.001)||(input.rows>1&&input.delta.y.abs()<=0.001){
                return Err("矩形阵列行列总数2至32，实际方向间距非零且有限");
            }
            for row in 0..input.rows {for col in 0..input.columns {if row!=0||col!=0{shifts.push(p(input.delta.x*col as f64,input.delta.y*row as f64));}}}
        }else{
            if !finite(input.delta)||len(input.delta)<=0.001{return Err("请输入非零且有限的平移量");}
            shifts.push(input.delta);
        }
        if selected.len()*shifts.len()>1024{return Err("集合生成图元超过1024个上限");}
        let mut d=self.drawing.clone();
        for shift in shifts {
            let reflect=|q:P|{
                if !mirror{return q+shift;}
                let u=unit(axis);let v=q-input.mirror_a;
                input.mirror_a+u*(2.*(v.x*u.x+v.y*u.y))-v
            };
            let mut generation=Vec::new();
            for &i in &selected {
                let src=&self.drawing.curves[i];
                let mut c=src.clone();
                if mirror&&matches!(c.kind,Rect|Center){
                    c.kind=Path;c.pts=src.sample()?.into_iter().map(reflect).collect();
                }else{c.pts.iter_mut().for_each(|q|*q=reflect(*q));}
                if c.pts.iter().any(|q|!finite(*q)){return Err("变换后的图元超出工作范围");}
                c.sample()?;
                for (j,other) in d.curves.iter().enumerate(){
                    if move_only&&selected.contains(&j){continue;}
                    distinct(&c,other)?;
                }
                if !move_only{c.id=Uuid::new_v4();}
                generation.push((i,c));
            }
            // Internal connections in a selected generation are deliberately
            // preserved. No new connections to other generations are inferred.
            for (i,c) in generation{if move_only{d.curves[i]=c;}else{d.curves.push(c);}}
        }
        enforce_fixed_points(&self.drawing,&d)?;validate_drawing(&mut d)?;
        if region(&self.drawing.curves).is_ok()&&region(&d.curves).is_err(){return Err("集合变换将破坏已闭合轮廓");}
        Ok(SketchTransformPreview{name,selection,input,before:self.drawing.clone(),after:d})
    }
}

#[test]
fn r18c_actual_connected_selection_move_copy_mirror_rectangular_array(){
    use crate::compact_ui_tests::{full_click,capture,click};
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Sketch);a.cad.start(Pick);a.sidebar.pages[0]=1;
    let points=[p(100.,100.),p(300.,100.),p(300.,200.),p(100.,200.)];
    for i in 0..4{a.cad.append(Curve::new(Line,vec![points[i],points[(i+1)%4]])).unwrap();}
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);let doc=serde_json::to_value(&a.doc).unwrap();
    let before=a.cad.drawing.clone();let ids=before.curves.iter().map(|c|c.id).collect::<Vec<_>>();
    let choose=|a:&mut EngCraftDesktopApp,ctx:&egui::Context,key:&str,count:usize|{
        full_click(a,ctx,"草图集合编辑");full_click(a,ctx,key);
        for i in 0..count{let c=&a.cad.drawing.curves[i];let label=format!("直线 {} · {}",i+1,&c.id.to_string()[..8]);full_click(a,ctx,&label);}
        assert_eq!(a.cad.sketch_transform.members.len(),count);
    };
    choose(&mut a,&ctx,"集合移动",2);a.cad.sketch_transform.delta=p(1000.,0.);
    full_click(&mut a,&ctx,"预览草图变换");assert!(a.cad.sketch_transform_preview.is_none());assert!(a.cad.drawing==before);capture(&mut a,"R18C_zh_partial_refused");
    full_click(&mut a,&ctx,"取消草图变换");choose(&mut a,&ctx,"集合移动",4);
    a.cad.sketch_transform.delta=p(1000.,0.);full_click(&mut a,&ctx,"预览草图变换");assert!(a.cad.transform_sketch_preview_current());capture(&mut a,"R18C_zh_move_preview");
    a.cad.sketch_transform.delta=p(900.,0.);assert!(!a.cad.transform_sketch_preview_current());assert!(a.cad.confirm_sketch_transform().is_err());a.cad.sketch_transform.delta=p(1000.,0.);
    full_click(&mut a,&ctx,"确认草图变换");assert_eq!(a.cad.drawing.curves.len(),4);
    for (i,c) in a.cad.drawing.curves.iter().enumerate(){assert_eq!(c.id,ids[i]);assert_eq!(c.pts[0],points[i]+p(1000.,0.));}
    let moved=a.cad.drawing.clone();
    choose(&mut a,&ctx,"集合复制",4);a.cad.sketch_transform.delta=p(500.,0.);full_click(&mut a,&ctx,"预览草图变换");full_click(&mut a,&ctx,"确认草图变换");assert_eq!(a.cad.drawing.curves.len(),8);
    for i in 0..4{assert!(a.cad.drawing.curves[i]==moved.curves[i]);assert_ne!(a.cad.drawing.curves[4+i].id,ids[i]);assert_eq!(a.cad.drawing.curves[4+i].pts[0],points[i]+p(1500.,0.));}
    choose(&mut a,&ctx,"任意直线镜像",4);a.cad.sketch_transform.mirror_a=p(0.,0.);a.cad.sketch_transform.mirror_b=p(1000.,1000.);
    full_click(&mut a,&ctx,"预览草图变换");assert!(a.cad.transform_sketch_preview_current());capture(&mut a,"R18C_zh_mirror_preview");full_click(&mut a,&ctx,"确认草图变换");
    assert_eq!(a.cad.drawing.curves.len(),12);for i in 0..4{let q=points[i]+p(1000.,0.);assert!(near(a.cad.drawing.curves[8+i].pts[0],p(q.y,q.x)));}
    choose(&mut a,&ctx,"矩形草图阵列",4);a.cad.sketch_transform.rows=2;a.cad.sketch_transform.columns=2;a.cad.sketch_transform.delta=p(1000.,500.);
    full_click(&mut a,&ctx,"预览草图变换");assert!(a.cad.transform_sketch_preview_current());capture(&mut a,"R18C_zh_rectangular_array");a.ui_lang=UiLang::EnUs;capture(&mut a,"R18C_en_rectangular_array");
    let en=egui::Context::default();install_solidworks_theme(&en);full_click(&mut a,&en,"Confirm sketch transform");
    assert_eq!(a.cad.drawing.curves.len(),24);let mut set=std::collections::HashSet::new();for c in &a.cad.drawing.curves{assert!(set.insert(c.id));}
    for (g,(x,y)) in [(2100.,100.),(1100.,600.),(2100.,600.)].into_iter().enumerate(){assert!(near(a.cad.drawing.curves[12+4*g].pts[0],p(x,y)));}
    assert!((a.cad.profile().unwrap().unsigned_area()-120000.).abs()<0.05);
    let after=a.cad.drawing.clone();a.cad.history(false);assert_eq!(a.cad.drawing.curves.len(),12);a.cad.history(true);assert!(a.cad.drawing==after);
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);a.ui_lang=UiLang::ZhCn;click(&mut a,"应用草图");
    assert_eq!(a.cad.drawing.version,1);capture(&mut a,"R18C_zh_applied");
    let data=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,d)=unpack_ecp_bundle(&data).unwrap();let mut reopened=Cad::default();reopened.restore(&d);
    assert!(reopened.storage_error.is_none());assert_eq!(reopened.drawing.curves.len(),24);
    assert!((reopened.profile().unwrap().unsigned_area()-120000.).abs()<0.05);
    for (v,w) in reopened.drawing.curves.iter().zip(&a.cad.drawing.curves){assert_eq!(v.id,w.id);for (p,q) in v.pts.iter().zip(&w.pts){assert!(len(*p-*q)<1e-8);}}
    let output=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE").map(std::path::PathBuf::from);
    if let Some(dir)=&output{std::fs::write(dir.join("R18C_groups.ecp"),data).unwrap();}
    a.switch_module(ModuleId::Features);a.export_dir=std::env::temp_dir().join(format!("engos-r18c-{}",Uuid::new_v4()));
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"导出");full_click(&mut a,&ctx,"模型水平截面 DXF（源坐标）");
    assert_eq!(a.manager.report.as_ref().unwrap().0,"模型水平截面DXF导出");
    let file=a.export_dir.join("model_horizontal_sections.dxf");let raw=std::fs::read_to_string(&file).unwrap();
    let meta=raw.lines().filter_map(|s|s.strip_prefix("ENGOS_SECTION ")).map(|s|serde_json::from_str::<eng_interop::DxfSectionEvidence>(s).unwrap()).collect::<Vec<_>>();
    assert_eq!(meta.len(),24);assert_eq!(meta.iter().map(|m|m.segments).sum::<usize>(),24);
    if let Some(dir)=&output{std::fs::copy(file,dir.join("R18C_groups.dxf")).unwrap();}
    std::fs::remove_dir_all(&a.export_dir).unwrap();
    // Selected real region can flow through existing model feature entry; do
    // not infer six solids or commercial classification from sketch copies.
    a.manager.report=None;a.switch_module(ModuleId::Sketch);click(&mut a,"拉伸");
    assert_eq!(a.active_module,ModuleId::Features);a.cad.depth=1000.;
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    full_click(&mut a,&ctx,"全部闭合区域");full_click(&mut a,&ctx,"1 · 20000.00 mm²");
    assert_eq!(a.cad.region_index,Some(0));let candidate=a.cad_preview().unwrap();
    let v:f64=eng_qto::measure_entity_exact(&candidate).net_volume_m3.to_string().parse().unwrap();assert!((v-0.02).abs()<1e-8);
    capture(&mut a,"R18C_zh_extrude_preview");assert!(a.doc.entities.is_empty());
    click(&mut a,"✓ 确认特征  Enter");assert_eq!(a.doc.entities.len(),1);
    let entity=&a.doc.entities[0];assert_eq!(entity.property_overrides["cad.source_sketch_id"],a.cad.drawing.id.to_string());
    let q=eng_qto::run_qto(&a.doc.entities,&eng_props::PropertyLibrary::default());assert!(q.lines.is_empty());assert_eq!(q.unclassified_draft_ids,vec![entity.id]);
    capture(&mut a,"R18C_zh_extrude_committed");
    println!("R18C 6 x 200 x 100mm closed loops (24 unique line IDs), area 120000 mm2, diagonal reflection (x,y) -> (y,x); one selected 20000mm² region ×1000mm = 0.02 m³, unclassified draft.");
}
#[test]
fn r18c_group_rejects_bad_axis_overlapping_array_and_bound_members(){
    let mut c=Cad::default();c.append(Curve::new(Rect,vec![p(100.,100.),p(300.,200.)])).unwrap();c.selected=Some(0);
    c.sketch_transform.members=vec![c.drawing.curves[0].id];
    c.sketch_transform.mirror_a=p(0.,0.);c.sketch_transform.mirror_b=p(0.,0.);assert!(c.group_transform_candidate("任意直线镜像").is_err());
    c.sketch_transform.rows=2;c.sketch_transform.columns=2;c.sketch_transform.delta=p(50.,50.);assert!(c.group_transform_candidate("矩形草图阵列").is_err());
    c.sketch_transform.rows=8;c.sketch_transform.columns=8;assert!(c.group_transform_candidate("矩形草图阵列").is_err());
    let mut d=c.drawing.clone();d.curves[0].rule=Rule::Fixed;c.change(d).unwrap();
    assert!(c.group_transform_candidate("集合移动").is_err());
}

#[test]
fn r18c_mirror_native_rectangle_keeps_true_area_and_unselected_source(){
    let mut c=Cad::default();c.append(Curve::new(Rect,vec![p(1000.,0.),p(1200.,100.)])).unwrap();c.selected=Some(0);
    c.sketch_transform.members=vec![c.drawing.curves[0].id];
    c.sketch_transform.mirror_a=p(0.,0.);c.sketch_transform.mirror_b=p(1000.,1000./3_f64.sqrt());
    let v=c.group_transform_candidate("任意直线镜像").unwrap();
    assert!(v.after.curves[0]==c.drawing.curves[0]);let other=&v.after.curves[1];assert_eq!(other.kind,Path);assert_eq!(other.pts.len(),5);
    assert!((Polygon::new(LineString(other.pts.clone()),vec![]).unsigned_area()-20000.).abs()<1e-6);
    assert!(near(other.pts[0],p(500.,500.*3_f64.sqrt())));
}
