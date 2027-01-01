use super::*;

fn free_line(c:&Curve)->bool {
    c.kind==Line && c.pts.len()==2 && c.rule==Rule::Free && c.reference_id.is_none() &&
    c.reference.is_none() && c.dimension_expr.is_none() && !c.dim
}
impl Cad {
    pub(super) fn line_pair_candidate(&self,name:&'static str)->Res<SketchTransformPreview>{
        let i=self.selected.ok_or("请选择第一条自由直线")?;
        let source=self.drawing.curves.get(i).ok_or("请选择第一条自由直线")?;
        if !free_line(source){return Err("被修改的直线须自由且无尺寸绑定");}
        let input=self.sketch_transform.clone();
        let j=self.drawing.curves.iter().position(|c|Some(c.id)==input.other).ok_or("请选择第二条不同的直线")?;
        let other=&self.drawing.curves[j];
        if i==j||other.kind!=Line||other.pts.len()!=2{return Err("请选择第二条不同的直线");}
        source.sample()?;other.sample()?;
        let corner=matches!(name,"两线圆角"|"两线倒角");
        if corner && (!free_line(other)||source.construction!=other.construction){return Err("圆倒角须两条同类型自由直线");}
        // Any dependent reference to a line whose endpoint will change is refused.
        // A finite boundary is read-only and can be fixed.
        if self.drawing.curves.iter().any(|c|c.reference_id==Some(source.id)||c.reference==Some(i)||
            (corner&&(c.reference_id==Some(other.id)||c.reference==Some(j)))){
            return Err("被修改直线仍被约束引用");
        }
        let mut d=self.drawing.clone();
        let finite=|q:P|q.x.is_finite()&&q.y.is_finite()&&q.x.abs()<=1e7&&q.y.abs()<=1e7;
        if corner{
            let pairs:Vec<_>=(0..2).flat_map(|u|(0..2).map(move|v|(u,v))).filter(|&(u,v)|near(source.pts[u],other.pts[v])).collect();
            // The chosen endpoint is geometrically common. Never guess which
            // intersection on infinite lines the user meant.
            if pairs.len()!=1{return Err("圆倒角须两直线恰好共享一个端点");}
            let (a,b)=pairs[0];let vertex=source.pts[a];let vertex2=other.pts[b];
            if len(vertex-vertex2)>1e-8{return Err("圆倒角公共端点必须精确重合");}
            if self.drawing.curves.iter().enumerate().any(|(k,c)|k!=i&&k!=j&&c.pts.iter().any(|q|near(*q,vertex))){
                return Err("公共端点存在第三图元，不能隐式改线");
            }
            let w=source.pts[1-a]-vertex;let z=other.pts[1-b]-vertex;let (l,m)=(len(w),len(z));let (u,v)=(unit(w),unit(z));
            let theta=(u.x*v.x+u.y*v.y).clamp(-1.,1.).acos();let half=theta/2.;
            if half.sin()<1e-7||half.cos()<1e-7{return Err("两线夹角退化或接近平行");}
            let size=input.corner_size;
            if !size.is_finite()||size<=0.001{return Err("输入有效正圆角半径或倒角退距");}
            let round=name=="两线圆角";
            let offset=if round{size/half.tan()}else{size};
            if !offset.is_finite()||offset<=0.001||offset>=l.min(m)-0.001{return Err("圆倒角超过实际可用线段");}
            let t1=vertex+u*offset;let t2=vertex+v*offset;
            let mut curve=if round{
                let bis=unit(u+v);let center=vertex+bis*(size/half.sin());
                Curve::new(Arc,vec![t1,center-bis*size,t2])
            }else{Curve::new(Line,vec![t1,t2])};
            curve.construction=source.construction;
            if curve.pts.iter().any(|q|!finite(*q)){return Err("几何编辑结果超出工作范围");}
            curve.sample()?;
            d.curves[i].pts[a]=t1;d.curves[j].pts[b]=t2;d.curves.push(curve);
        }else{
            let end=if input.start_endpoint{0}else{1};let endpoint=source.pts[end];let far=source.pts[1-end];
            if self.drawing.curves.iter().enumerate().any(|(k,c)|k!=i&&c.pts.iter().any(|q|near(*q,endpoint))){
                return Err("移动端点仍与其他图元连接");
            }
            let u=unit(endpoint-far);let v=other.pts[1]-other.pts[0];
            let cross=|a:P,b:P|a.x*b.y-a.y*b.x;let det=cross(u,v);
            if det.abs()<=1e-9*len(v){return Err("直线边界平行或重合");}
            let offset=other.pts[0]-endpoint;let t=cross(offset,v)/det;let q=cross(offset,u)/det;
            if !t.is_finite()||!q.is_finite()||!(-1e-10..=1.+1e-10).contains(&q){return Err("交点不在所选实际边界线段上");}
            if name=="延伸至直线边界"{
                if t<=0.001{return Err("交点不在所选端点的向外延伸方向");}
            }else if t>=-0.001||t<=-len(endpoint-far)+0.001{
                return Err("修剪交点须在待修剪线段内部");
            }
            let target=endpoint+u*t;
            if !finite(target){return Err("几何编辑结果超出工作范围");}
            if self.drawing.curves.iter().enumerate().any(|(k,c)|k!=i&&k!=j&&c.pts.iter().any(|q|near(*q,target))){
                return Err("新端点处存在第三图元，需明确处理连接");
            }
            d.curves[i].pts[end]=target;
        }
        enforce_fixed_points(&self.drawing,&d)?;validate_drawing(&mut d)?;
        if corner&&region(&self.drawing.curves).is_ok()&&region(&d.curves).is_err(){return Err("几何编辑将破坏已闭合轮廓");}
        Ok(SketchTransformPreview{name,selection:i,input,before:self.drawing.clone(),after:d})
    }
}

#[test]
fn r18b_actual_shared_corner_and_finite_boundary_operations(){
    use crate::compact_ui_tests::{full_click,capture,click};
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Sketch);a.cad.start(Pick);a.sidebar.pages[0]=1;
    let points=[p(0.,0.),p(400.,0.),p(400.,200.),p(0.,200.)];
    for i in 0..4{a.cad.append(Curve::new(Line,vec![points[i],points[(i+1)%4]])).unwrap();}
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);let doc=serde_json::to_value(&a.doc).unwrap();
    let before=a.cad.drawing.clone();let ids=before.curves.iter().map(|c|c.id).collect::<Vec<_>>();
    let choose=|a:&mut EngCraftDesktopApp,ctx:&egui::Context,key:&str,i:usize,j:usize|{
        a.cad.selected=Some(i);full_click(a,ctx,"直线边界编辑");full_click(a,ctx,key);a.cad.selected=Some(i);
        full_click(a,ctx,"选择第二直线");let label=format!("直线 {} · {}",j+1,&a.cad.drawing.curves[j].id.to_string()[..8]);full_click(a,ctx,&label);
        assert_eq!(a.cad.sketch_transform.other,Some(a.cad.drawing.curves[j].id));
    };
    choose(&mut a,&ctx,"两线圆角",0,1);a.cad.sketch_transform.corner_size=300.;
    full_click(&mut a,&ctx,"预览草图变换");assert!(a.cad.sketch_transform_preview.is_none());assert!(a.cad.drawing==before);
    a.cad.sketch_transform.corner_size=50.;full_click(&mut a,&ctx,"预览草图变换");assert!(a.cad.transform_sketch_preview_current());capture(&mut a,"R18B_zh_fillet_preview");assert!(a.cad.drawing==before);
    a.cad.sketch_transform.corner_size=55.;assert!(!a.cad.transform_sketch_preview_current());assert!(a.cad.confirm_sketch_transform().is_err());
    full_click(&mut a,&ctx,"取消草图变换");assert!(a.cad.drawing==before);
    choose(&mut a,&ctx,"两线圆角",0,1);a.cad.sketch_transform.corner_size=50.;full_click(&mut a,&ctx,"预览草图变换");full_click(&mut a,&ctx,"确认草图变换");
    let new=&a.cad.drawing.curves;assert_eq!(new.len(),5);
    assert_eq!(new[0].id,ids[0]);assert_eq!(new[1].id,ids[1]);assert!(near(new[0].pts[1],p(350.,0.)));assert!(near(new[1].pts[0],p(400.,50.)));
    assert_eq!(new[4].kind,Arc);let (center,radius,_,span)=arc(new[4].pts[0],new[4].pts[1],new[4].pts[2]).unwrap();
    assert!(near(center,p(350.,50.)));assert!((radius-50.).abs()<1e-8);assert!((span.abs()-PI/2.).abs()<1e-8);
    let area=80000.-2500.+64.*0.5*2500.*(PI/2./64.).sin();assert!((a.cad.profile().unwrap().unsigned_area()-area).abs()<0.05);
    capture(&mut a,"R18B_zh_fillet_confirmed");
    choose(&mut a,&ctx,"两线倒角",1,2);a.cad.sketch_transform.corner_size=30.;full_click(&mut a,&ctx,"预览草图变换");capture(&mut a,"R18B_zh_chamfer_preview");
    a.ui_lang=UiLang::EnUs;capture(&mut a,"R18B_en_chamfer_preview");let en=egui::Context::default();install_solidworks_theme(&en);full_click(&mut a,&en,"Confirm sketch transform");
    assert_eq!(a.cad.drawing.curves.len(),6);let ch=&a.cad.drawing.curves[5];assert_eq!(ch.kind,Line);assert!((ch.measure()-30.*2_f64.sqrt()).abs()<1e-9);
    assert!((a.cad.profile().unwrap().unsigned_area()-(area-450.)).abs()<0.05);
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);let after=a.cad.drawing.clone();a.cad.history(false);assert_eq!(a.cad.drawing.curves.len(),5);a.cad.history(true);assert!(a.cad.drawing==after);
    a.ui_lang=UiLang::ZhCn;click(&mut a,"应用草图");assert_eq!(a.cad.drawing.version,1);assert!(!a.sketch_has_draft());capture(&mut a,"R18B_zh_closed");
    let data=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,d)=unpack_ecp_bundle(&data).unwrap();let mut reopened=Cad::default();reopened.restore(&d);
    assert!(reopened.storage_error.is_none());assert_eq!(reopened.drawing.curves.len(),6);assert_eq!(reopened.drawing.curves[4].id,a.cad.drawing.curves[4].id);
    assert!((reopened.profile().unwrap().unsigned_area()-(area-450.)).abs()<0.05);
    println!("R18B R50mm arc center (350,50), tangencies (350,0)/(400,50); chamfer 30mm x 30mm length {:.12}; independent area {:.12}",30.*2_f64.sqrt(),area-450.);
    let output=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE").map(std::path::PathBuf::from);
    if let Some(dir)=&output{std::fs::write(dir.join("R18B_corner.ecp"),data).unwrap();}
    a.switch_module(ModuleId::Features);a.export_dir=std::env::temp_dir().join(format!("engos-r18b-{}",Uuid::new_v4()));
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"导出");full_click(&mut a,&ctx,"模型水平截面 DXF（源坐标）");
    assert_eq!(a.manager.report.as_ref().unwrap().0,"模型水平截面DXF导出");
    let file=a.export_dir.join("model_horizontal_sections.dxf");let raw=std::fs::read_to_string(&file).unwrap();
    let meta=raw.lines().filter_map(|s|s.strip_prefix("ENGOS_SECTION ")).map(|s|serde_json::from_str::<eng_interop::DxfSectionEvidence>(s).unwrap()).collect::<Vec<_>>();
    assert_eq!(meta.len(),6);assert_eq!(meta.iter().map(|m|m.segments).sum::<usize>(),69);
    if let Some(dir)=&output{std::fs::copy(file,dir.join("R18B_corner.dxf")).unwrap();}
    std::fs::remove_dir_all(&a.export_dir).unwrap();
    // A second independent working sketch: exact finite boundary editing.
    let mut b=EngCraftDesktopApp::blank();b.switch_module(ModuleId::Sketch);b.cad.start(Pick);b.sidebar.pages[0]=1;
    b.cad.append(Curve::new(Line,vec![p(0.,0.),p(200.,0.)])).unwrap();
    let mut right=Curve::new(Line,vec![p(350.,-100.),p(350.,100.)]);right.rule=Rule::Fixed;right.construction=true;b.cad.append(right).unwrap();
    let mut missed=Curve::new(Line,vec![p(450.,50.),p(450.,100.)]);missed.construction=true;b.cad.append(missed).unwrap();
    let mut inner=Curve::new(Line,vec![p(250.,-100.),p(250.,100.)]);inner.construction=true;b.cad.append(inner).unwrap();
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);let id=b.cad.drawing.curves[0].id;let fixed=b.cad.drawing.curves[1].clone();let original=b.cad.drawing.clone();
    choose(&mut b,&ctx,"延伸至直线边界",0,2);full_click(&mut b,&ctx,"预览草图变换");assert!(b.cad.sketch_transform_preview.is_none());assert!(b.cad.drawing==original);capture(&mut b,"R18B_zh_extension_refused");
    full_click(&mut b,&ctx,"取消草图变换");choose(&mut b,&ctx,"延伸至直线边界",0,1);
    full_click(&mut b,&ctx,"预览草图变换");capture(&mut b,"R18B_zh_extend_preview");full_click(&mut b,&ctx,"确认草图变换");
    assert_eq!(b.cad.drawing.curves[0].id,id);assert_eq!(b.cad.drawing.curves[0].pts[1],p(350.,0.));assert!(b.cad.drawing.curves[1]==fixed);
    choose(&mut b,&ctx,"修剪至直线边界",0,3);full_click(&mut b,&ctx,"预览草图变换");capture(&mut b,"R18B_zh_trim_preview");
    full_click(&mut b,&ctx,"确认草图变换");assert_eq!(b.cad.drawing.curves[0].pts[1],p(250.,0.));assert_eq!(b.cad.drawing.curves[0].id,id);assert!(b.cad.drawing.curves[1]==fixed);
    click(&mut b,"应用草图");let data=pack_ecp_bundle(&b.export_snapshot()).unwrap();let (_,d)=unpack_ecp_bundle(&data).unwrap();let mut reopened=Cad::default();reopened.restore(&d);
    assert!(reopened.storage_error.is_none());assert_eq!(reopened.drawing.curves[0].pts[1],p(250.,0.));assert_eq!(reopened.drawing.curves[0].id,id);assert!(reopened.drawing.curves[1]==fixed);
    if let Some(dir)=&output{std::fs::write(dir.join("R18B_boundaries.ecp"),data).unwrap();}
}
#[test]
fn r18b_pair_rejects_third_branch_fixed_references_parallel_and_wrong_endpoint(){
    let mut c=Cad::default();
    c.append(Curve::new(Line,vec![p(0.,0.),p(100.,0.)])).unwrap();
    c.append(Curve::new(Line,vec![p(100.,0.),p(100.,100.)])).unwrap();
    c.selected=Some(0);c.sketch_transform.other=Some(c.drawing.curves[1].id);c.sketch_transform.corner_size=20.;
    assert!(c.line_pair_candidate("两线圆角").is_ok());
    c.append(Curve::new(Line,vec![p(100.,0.),p(200.,100.)])).unwrap();c.selected=Some(0);
    assert!(c.line_pair_candidate("两线圆角").is_err());assert!(c.line_pair_candidate("两线倒角").is_err());
    c.remove(2);let mut d=c.drawing.clone();d.curves[1].rule=Rule::Fixed;c.change(d).unwrap();c.selected=Some(0);
    assert!(c.line_pair_candidate("两线圆角").is_err());
    let mut c=Cad::default();c.append(Curve::new(Line,vec![p(0.,0.),p(50.,0.)])).unwrap();c.append(Curve::new(Line,vec![p(100.,-10.),p(100.,10.)])).unwrap();
    c.append(Curve::new(Line,vec![p(10.,10.),p(50.,10.)])).unwrap();c.selected=Some(0);c.sketch_transform.other=Some(c.drawing.curves[1].id);c.sketch_transform.start_endpoint=true;
    assert!(c.line_pair_candidate("延伸至直线边界").is_err());c.sketch_transform.start_endpoint=false;
    assert!(c.line_pair_candidate("修剪至直线边界").is_err());c.sketch_transform.other=Some(c.drawing.curves[2].id);
    assert!(c.line_pair_candidate("延伸至直线边界").is_err());
}
