//! Stable source-linked drawing dimensions. Geometry candidates come from
//! actual visible projected outline vertices, not arbitrary bbox fractions.
//! Horizontal/vertical dimensions are measured in integer nanometres; diagonal
//! distances are projected 2D lengths, not general 3D measurements.
use super::*;

pub(super) type ExactPoint=[FixedLength;2];

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub(super) struct BoundVertex {
    source_sha:String,
    source_revision:u32,
    #[serde(default,skip_serializing_if="Option::is_none")]
    projection_sha:Option<String>,
    section_level:Option<u32>,
    captured:ExactPoint,
    local:ExactPoint,
    corner:Option<[bool;2]>,
}
impl BoundVertex{pub(super) fn revision(&self)->u32{self.source_revision}}
pub(super) struct ExactHit {
    source_sha:String,
    projection_sha:Option<String>,
    section_level:Option<u32>,
    origin:ExactPoint,
    min:ExactPoint,
    max:ExactPoint,
    vertices:Vec<ExactPoint>,
}
#[derive(Clone,Debug,PartialEq)]
pub(super) struct ReviewDraft {
    index:usize,
    original:Mark,
    replacement:Mark,
    revision:u32,
    old_mm:f64,
    new_mm:f64,
}
fn fp(n:i128)->FixedLength{FixedLength::from_nm(n)}
fn project(view:View,x:i128,y:i128,z:i128)->Option<ExactPoint>{
    let (a,b)=match view{
        View::Front|View::SectionY=>(x,z.checked_neg()?),View::Right|View::SectionX=>(y,z.checked_neg()?),
        View::Left=>(y.checked_neg()?,z.checked_neg()?),View::Back=>(x.checked_neg()?,z.checked_neg()?),
        View::Bottom=>(x,y),_=>(x,y.checked_neg()?),
    };
    Some([fp(a),fp(b)])
}
fn add(a:ExactPoint,b:ExactPoint)->Option<ExactPoint>{Some([fp(a[0].as_nm().checked_add(b[0].as_nm())?),fp(a[1].as_nm().checked_add(b[1].as_nm())?)])}
fn sub(a:ExactPoint,b:ExactPoint)->Option<ExactPoint>{Some([fp(a[0].as_nm().checked_sub(b[0].as_nm())?),fp(a[1].as_nm().checked_sub(b[1].as_nm())?)])}
fn point(p:ExactPoint)->Pos2{pos2(mm(p[0]),mm(p[1]))}
fn local_nm(value:f64)->Option<i128>{(value.is_finite()&&value.abs()<=1e10).then_some((value*1e6).round() as i128)}
fn corners(a:ExactPoint,b:ExactPoint)->[ExactPoint;4]{[[a[0],a[1]],[a[0],b[1]],[b[0],a[1]],[b[0],b[1]]]}
fn range(a:ExactPoint,b:ExactPoint)->(ExactPoint,ExactPoint){([a[0].min(b[0]),a[1].min(b[1])],[a[0].max(b[0]),a[1].max(b[1])])}
impl ExactHit {
    pub(super) fn build(e:&EngineeringEntity,frame:FrameView,lines:&[[Pos2;2]],s:&Sheet)->Option<Self>{
        // Native cylindrical and external mesh silhouettes are approximate in
        // the current drawing renderer. Do not bind a fake exact vertex.
        if (frame.kind.vertical_section()&&!eng_constraints::is_plain_solid_box(e))||e.cylinder.is_some()||!e.openings.is_empty()||e.property_overrides.contains_key(exchange::MESH)||cad::check_body(e).is_err(){return None;}
        if [e.dims.length,e.dims.width,e.dims.height].iter().any(|d|d.as_nm()<=0){return None;}
        let (x,y,z)=(e.origin.x.as_nm(),e.origin.y.as_nm(),e.origin.z.as_nm());
        let origin=project(frame.kind,x,y,z)?;
        let end=project(frame.kind,x.checked_add(e.dims.length.as_nm())?,y.checked_add(e.dims.width.as_nm())?,z.checked_add(e.dims.height.as_nm())?)?;
        let (min,max)=range(origin,end);
        let mut candidates=std::collections::BTreeSet::new();
        if e.property_overrides.contains_key(cad::KEY) {
            let layers=cad::drawing_layers_exact(e)?;
            for (lo,hi,area) in layers {
                if frame.kind==View::Section && !(s.level as f64>=z as f64/1e6+lo && (s.level as f64)< z as f64/1e6+hi){continue;}
                for poly in &area.0 {
                    for ring in std::iter::once(poly.exterior()).chain(poly.interiors()) {
                        if frame.kind.plan(){
                            for p in &ring.0{
                                candidates.insert(project(frame.kind,x.checked_add(local_nm(p.x)?)?,y.checked_add(local_nm(p.y)?)?,z)?);
                            }
                        }else{
                            let mut v=Vec::new();
                            for p in &ring.0 {
                                for zz in [lo,hi]{v.push(project(frame.kind,x.checked_add(local_nm(p.x)?)?,y.checked_add(local_nm(p.y)?)?,z.checked_add(local_nm(zz)?)?)?);}
                            }
                            if !v.is_empty(){
                                let a=[v.iter().map(|q|q[0]).min()?,v.iter().map(|q|q[1]).min()?];
                                let b=[v.iter().map(|q|q[0]).max()?,v.iter().map(|q|q[1]).max()?];
                                candidates.extend(corners(a,b));
                            }
                        }
                    }
                }
            }
        }else{
            // The six orthographic bbox corners of a box coincide with its
            // actual outline. Native opening vertices are *not* inferred.
            candidates.extend(corners(min,max));
        }
        let vertices=candidates.into_iter().filter(|q|{
            let p=frame.paper(point(*q));
            frame.window.expand(0.001).contains(p)&&lines.iter().flatten().any(|v|v.distance(p)<=0.025)
        }).collect::<Vec<_>>();
        Some(Self{source_sha:eng_bundle::model_geometry_sha256(e),projection_sha:None,section_level:if frame.kind==View::Section{Some(s.level.to_bits())}else if frame.kind.vertical_section(){s.vertical_level.map(f32::to_bits)}else{None},origin,min,max,vertices})
    }
    pub(super) fn from_techdraw(e:&EngineeringEntity,frame:FrameView,s:&Sheet,points:&[[f64;2]],projection_sha:String)->Option<Self>{
        let (x,y,z)=(e.origin.x.as_nm(),e.origin.y.as_nm(),e.origin.z.as_nm());let origin=project(frame.kind,x,y,z)?;
        let end=project(frame.kind,x.checked_add(e.dims.length.as_nm())?,y.checked_add(e.dims.width.as_nm())?,z.checked_add(e.dims.height.as_nm())?)?;let (min,max)=range(origin,end);
        let vertices=points.iter().filter_map(|p|{let q=[fp(local_nm(p[0])?),fp(local_nm(p[1])?)];frame.window.expand(0.001).contains(frame.paper(point(q))).then_some(q)}).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        Some(Self{source_sha:eng_bundle::model_geometry_sha256(e),projection_sha:Some(projection_sha),section_level:if frame.kind==View::Section{Some(s.level.to_bits())}else if frame.kind.vertical_section(){s.vertical_level.map(f32::to_bits)}else{None},origin,min,max,vertices})
    }
    fn capture(&self,q:ExactPoint,revision:u32)->Option<BoundVertex>{
        let local=sub(q,self.origin)?;
        let corner=if self.projection_sha.is_none()&&(q[0]==self.min[0]||q[0]==self.max[0])&&(q[1]==self.min[1]||q[1]==self.max[1]){
            Some([q[0]==self.max[0],q[1]==self.max[1]])
        }else{None};
        Some(BoundVertex{source_sha:self.source_sha.clone(),source_revision:revision,projection_sha:self.projection_sha.clone(),section_level:self.section_level,captured:q,local,corner})
    }
    fn current(&self,b:&BoundVertex)->Option<ExactPoint>{
        if b.projection_sha!=self.projection_sha{return None;}
        let q=if let Some(c)=b.corner{[if c[0]{self.max[0]}else{self.min[0]},if c[1]{self.max[1]}else{self.min[1]}]}else{add(self.origin,b.local)?};
        self.vertices.contains(&q).then_some(q)
    }
}
impl Scene {
    fn exact_hit(&self,a:&Anchor)->Option<&ExactHit>{
        self.hits.iter().find(|h|h.view==a.view&&Some(h.id)==a.entity)?.exact.as_ref()
    }
    pub(super) fn exact_point(&self,a:&Anchor)->Option<ExactPoint>{
        self.exact_hit(a)?.current(a.binding.as_ref()?)
    }
    pub(super) fn exact_paper_point(&self,a:&Anchor)->Option<Pos2>{Some(self.frame(a.view)?.paper(point(self.exact_point(a)?)))}
    pub(super) fn exact_anchor(&self,p:Pos2)->Option<Anchor>{
        let f=self.views.iter().find(|v|v.window.contains(p))?;
        let mut candidates:Vec<_>=self.hits.iter().filter(|h|h.view==f.kind)
            .filter_map(|h|Some((h,h.exact.as_ref()?)))
            .flat_map(|(h,x)|x.vertices.iter().map(move|q|(f.paper(point(*q)).distance(p),h,x,*q)))
            .filter(|(dist,_,_,_)|*dist<3.).collect();
        candidates.sort_by(|a,b|a.0.total_cmp(&b.0));
        let (dist,h,x,q)=*candidates.first()?;
        // If projected pixel precision cannot distinguish two distinct
        // coordinates on the same entity, don't silently choose a vertex.
        if candidates.iter().skip(1).any(|(d,h2,_,q2)|(*d-dist).abs()<0.0001&&(h.id!=h2.id||*q2!=q)){return None;}
        let b=h.box_mm;
        let model=point(q);
        Some(Anchor{view:f.kind,entity:Some(h.id),xy:[(model.x-b.left())/b.width().max(0.00001),(model.y-b.top())/b.height().max(0.00001)],binding:Some(x.capture(q,self.source_revision)?)})
    }
    pub(super) fn stale(&self,a:&Anchor)->bool{
        let Some(binding)=&a.binding else{return false;};
        self.exact_hit(a).is_none_or(|h|h.source_sha!=binding.source_sha||h.section_level!=binding.section_level||h.current(binding).is_none())
    }
    pub(super) fn stale_mark(&self,m:&Mark)->bool{(m.kind==Tool::Dim&&m.anchors.iter().any(|a|self.stale(a)))||(m.kind==Tool::LeaderNote&&(m.anchors.len()!=1||m.anchors.iter().any(|a|a.binding.is_none()||a.entity.is_none()||self.stale(a))))}
    pub(super) fn manual_anchor(&self,p:Pos2)->Option<Anchor>{
        let f=self.views.iter().find(|v|v.window.contains(p))?;
        Some(Anchor{view:f.kind,entity:None,xy:f.model(p).into(),binding:None})
    }
    pub(super) fn exact_distance(&self,m:&Mark)->Option<f64>{
        let a=self.exact_point(m.anchors.first()?)?;let b=self.exact_point(m.anchors.get(1)?)?;
        distance_mm(a,b,m.axis)
    }
    pub(super) fn stored_distance(m:&Mark)->Option<f64>{
        let a=m.anchors.first()?.binding.as_ref()?.captured;
        let b=m.anchors.get(1)?.binding.as_ref()?.captured;
        distance_mm(a,b,m.axis)
    }
    fn reviewed_mark(&self,m:&Mark)->Option<Mark>{
        if m.kind!=Tool::Dim||m.anchors.len()!=2{return None;}
        let mut new=m.clone();
        for a in &mut new.anchors{
            let h=self.exact_hit(a)?;
            let q=h.current(a.binding.as_ref()?)?;
            let next=h.capture(q,self.source_revision)?;
            a.binding=Some(next);
        }
        (self.exact_distance(&new)?>0.000001).then_some(new)
    }
}
fn distance_mm(a:ExactPoint,b:ExactPoint,axis:usize)->Option<f64>{
    let d=sub(b,a)?;
    let x=d[0].as_nm() as f64/1e6;let y=d[1].as_nm() as f64/1e6;
    let v=match axis{1=>x.abs(),2=>y.abs(),_=>x.hypot(y)};
    (v.is_finite()&&v>0.000001).then_some(v)
}
impl Drawing {
    pub(super) fn prepare_dimension_review(&mut self,scene:&Scene,i:usize)->Result<(),&'static str>{
        if self.has_pending_edit(){return Err("请先完成或取消图纸候选；原候选保留");}
        if self.issue_error.is_some(){return Err("发图档案完整性异常，禁止覆盖原档案");}
        let m=self.sheet.marks.get(i).ok_or("尺寸不存在")?;
        if !scene.stale_mark(m){return Err("当前尺寸无失效关联");}
        let replacement=scene.reviewed_mark(m).ok_or("原几何顶点已不存在，请重新取点；未修改原标注")?;
        let old_mm=Scene::stored_distance(m).ok_or("缺少原尺寸，请重新取点")?;
        let new_mm=scene.exact_distance(&replacement).ok_or("新尺寸无效")?;
        self.review=Some(ReviewDraft{index:i,original:m.clone(),replacement,revision:scene.source_revision,old_mm,new_mm});
        Ok(())
    }
    pub(super) fn dimension_review_values(&self)->Option<(f64,f64)>{self.review.as_ref().map(|d|(d.old_mm,d.new_mm))}
    pub(super) fn dimension_review_current(&self,scene:&Scene)->bool{
        self.issue_error.is_none()&&self.review.as_ref().is_some_and(|d|d.revision==scene.source_revision&&self.sheet.marks.get(d.index)==Some(&d.original)&&scene.reviewed_mark(&d.original).as_ref()==Some(&d.replacement))
    }
    pub(super) fn confirm_dimension_review(&mut self,scene:&Scene,doc:&mut ProjectDocument)->Result<(),&'static str>{
        let d=self.review.clone().ok_or("请先预览尺寸复核")?;
        if !self.dimension_review_current(scene){return Err("尺寸候选已过期；原尺寸和候选保留");}
        let old=self.sheet.clone();
        self.sheet.marks[d.index]=d.replacement;
        self.review=None;self.save_change(old,doc);Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn app()->EngCraftDesktopApp{
        let mut a=EngCraftDesktopApp::blank();
        let mut e=seed::build_seed_project().entities[1].clone();
        e.id=Uuid::new_v4();e.name="A · 矩形构件".into();e.origin=FixedPoint3D::from_mm(10000,8000,0);
        e.dims=ExactDimension3D::from_mm(4000,2000,300);e.param_bindings=Default::default();e.property_overrides.clear();
        a.doc.entities.push(e);a.recompute_all();a.switch_module(ModuleId::Drawing2D);
        assert!(a.insert_standard_views());
        a.drawing.sheet.scope=Some(a.doc.entities[0].id);a.drawing.sheet.scale=50.;a.drawing.sheet.number="GA-03A".into();
        a.drawing.sheet.title="关联工程图验收".into();a.drawing.sheet.table=1;
        a.drawing.group=2;a.task_tab=TaskTab::ViewPalette;a
    }
    fn scene(a:&EngCraftDesktopApp)->Scene{a.drawing.scene(&a.doc,&a.hidden_ids,a.rollback_limit)}
    fn place_dim(a:&mut EngCraftDesktopApp,view:View,p:Pos2,q:Pos2,axis:usize){
        let s=scene(a);let f=s.frame(view).unwrap();
        a.drawing.set_tool(Tool::Dim);a.drawing.axis=axis;
        for pt in [f.paper(p),f.paper(q),f.paper(p+(q-p)*0.5)+vec2(0.,-7.)]{
            let old=a.drawing.sheet.clone();a.drawing.place(&s,pt).unwrap();a.drawing.save_change(old,&mut a.doc);
        }
    }
    fn click_palette(a:&mut EngCraftDesktopApp,label:&str){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,900.))),events,..Default::default()
        },|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.drawing_palette(ui));});
        for _ in 0..5{let _=run(a,vec![]);}let out=run(a,vec![]);
        let mut pos=out.shapes.iter().find_map(|s|match &s.shape{
            egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None,
        }).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing palette control {label}"));
        for _ in 0..3{let _=run(a,vec![egui::Event::PointerMoved(pos)]);pos=crate::action_help::test_position(&ctx,label).unwrap_or(pos);}
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    fn capture(a:&mut EngCraftDesktopApp,name:&str){
        let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE")else{return;};
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);ctx.set_pixels_per_point(1.);
        let render=|a:&mut EngCraftDesktopApp|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1920.,1200.))),..Default::default()},|ctx|{
            a.top_bar(ctx);
            if a.task_tab==TaskTab::ViewPalette{
                egui::SidePanel::right("drawing-capture-palette").exact_width(470.).show(ctx,|ui|{
                    egui::ScrollArea::vertical().show(ui,|ui|a.drawing_palette(ui));
                });
            }
            egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx,|ui|a.drawing_canvas(ui));
        });
        let _=render(a);let _=render(a);let out=render(a);
        let mesh=ctx.tessellate(out.shapes,out.pixels_per_point);
        let font=ctx.fonts(|f|f.image());
        let pixels:Vec<u8>=font.srgba_pixels(None).flat_map(|c|c.to_array()).collect();
        let meshes:Vec<_>=mesh.into_iter().map(|m|{
            let egui::epaint::Primitive::Mesh(v)=m.primitive else{panic!("capture requires vector mesh");};
            assert_eq!(v.texture_id,egui::TextureId::Managed(0));
            let vertices:Vec<_>=v.vertices.iter().map(|v|serde_json::json!([v.pos.x,v.pos.y,v.uv.x,v.uv.y,v.color.to_array()])).collect();
            serde_json::json!({"clip":[m.clip_rect.min.x,m.clip_rect.min.y,m.clip_rect.max.x,m.clip_rect.max.y],"vertices":vertices,"indices":v.indices})
        }).collect();
        let dir=std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.rgba")),pixels).unwrap();
        std::fs::write(dir.join(format!("{name}.json")),serde_json::to_vec(&serde_json::json!({"size":[1920,1200],"atlas_size":font.size,"meshes":meshes})).unwrap()).unwrap();
    }
    fn click_ribbon_labels(a:&mut EngCraftDesktopApp,labels:&[&str]){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1920.,1200.))),events,..Default::default()
        },|ctx|a.top_bar(ctx));
        for label in labels{
            let _=run(a,vec![]);let out=run(a,vec![]);
            let pos=out.shapes.iter().find_map(|s|match &s.shape{
                egui::Shape::Text(t) if t.galley.text()==*label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None,
            }).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing ribbon control {label}"));
            let _=run(a,vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
        }
    }
    #[test]
    fn r17a_actual_new_sheet_preserves_prior_authored_sheet_in_ecp(){
        let mut a=app();let mut e=a.doc.entities[0].clone();e.id=Uuid::new_v4();e.name="独立详图构件 B".into();e.dims=ExactDimension3D::from_mm(2500,1000,250);e.origin=FixedPoint3D::from_mm(17000,8000,0);let second_entity=e.id;let first_entity=a.doc.entities[0].id;a.doc.entities.push(e);a.recompute_all();
        a.drawing.sheet.title="总图 A".into();a.drawing.sheet.author="Reviewer A".into();a.drawing.sync(&mut a.doc);
        let b=bounds(&a.doc.entities[0],View::Top);place_dim(&mut a,View::Top,b.left_top(),b.right_top(),1);assert_eq!(Scene::stored_distance(&a.drawing.sheet.marks[0]),Some(4000.));
        a.drawing.group=4;a.drawing.issue_purpose="Internal review first sheet".into();click_palette(&mut a,"预览发图快照");click_palette(&mut a,"确认冻结快照");
        assert_eq!(a.drawing.issue_book.records.len(),1);let frozen=a.drawing.issue_book.records[0].clone();let first=a.drawing.active_entry();
        let model=a.doc.entities.clone();let rev=a.doc.revision;
        click_ribbon_labels(&mut a,&["新建图纸","确认新建空白图框"]);
        assert!(a.drawing.is_blank_sheet());assert_eq!(a.drawing.sheet_archive.len(),1);assert_eq!(a.drawing.sheet_archive[0].sheet,first.sheet);assert_eq!(a.drawing.sheet_archive[0].issue_book.records[0],frozen);
        let second=a.drawing.issue_book.id();assert_ne!(second,first.id());assert!(a.drawing.issue_book.records.is_empty());assert!(has_live_entity_reference(&a.doc,first_entity));
        let (_,roundtrip)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();assert!(serde_json::to_string(&roundtrip.drawing).unwrap().contains(&first.sheet.number));
        assert!(!a.drawing_book_ready());capture(&mut a,"R17A_zh_book_blank");
        let blank_label=Drawing::book_label(&a.drawing.sheet,second);click_palette(&mut a,&Drawing::book_label(&first.sheet,first.id()));assert_eq!(a.drawing.issue_book.id(),first.id());assert!(!a.drawing_book_ready());assert!(a.has_visible_drawing_geometry());
        a.mark_and_advance(eng_bundle::StepStatus::Done);assert_eq!(a.active_module,ModuleId::Drawing2D);
        click_palette(&mut a,&blank_label);assert_eq!(a.drawing.issue_book.id(),second);click_ribbon_labels(&mut a,&["标准三视图"]);
        let prior=a.drawing.sheet.clone();a.drawing.sheet.number="DETAIL-B".into();a.drawing.sheet.title="详图 B".into();a.drawing.sheet.author="Reviewer B".into();a.drawing.sheet.scope=Some(second_entity);a.drawing.sheet.scale=50.;a.drawing.save_change(prior,&mut a.doc);
        let b=bounds(&a.doc.entities[1],View::Top);place_dim(&mut a,View::Top,b.left_top(),b.right_top(),1);assert_eq!(Scene::stored_distance(&a.drawing.sheet.marks[0]),Some(2500.));assert!(a.drawing_book_ready(),"{:?}",a.audit_sheet_basis());
        let previous=a.drawing.sheet.clone();a.drawing.sheet.number=first.sheet.number.clone();a.drawing.save_change(previous.clone(),&mut a.doc);assert!(!a.drawing_book_ready());assert!(a.audit_sheet_basis().1.iter().any(|e|e.contains("图号重复")));
        let bad_number=a.drawing.sheet.clone();a.drawing.sheet=previous;a.drawing.save_change(bad_number,&mut a.doc);assert!(a.drawing_book_ready());
        a.mark_and_advance(eng_bundle::StepStatus::Done);assert_eq!(a.doc.workflow.steps[2],eng_bundle::StepStatus::Done);a.switch_module(ModuleId::Drawing2D);
        a.drawing.group=5;a.task_tab=TaskTab::ViewPalette;capture(&mut a,"R17A_zh_book_detail");
        let dig=a.audit_source_digest();let second_entry=a.drawing.active_entry();
        let dir=std::env::temp_dir().join(format!("engos-r17a-{}",Uuid::new_v4()));a.export_dir=dir.clone();
        a.export_sheet(true);a.export_sheet(false);let f2=dir.join(format!("drawing_{}_A3.svg",second.simple()));let d2=dir.join(format!("drawing_{}_A3.dxf",second.simple()));
        let svg2=std::fs::read_to_string(&f2).unwrap();assert!(svg2.contains("2500.00")&&svg2.contains("DETAIL-B"));assert!(std::fs::read_to_string(&d2).unwrap().contains("2500.00"));
        click_palette(&mut a,&Drawing::book_label(&first.sheet,first.id()));assert_eq!(a.drawing.sheet,first.sheet);assert_eq!(a.drawing.issue_book.records[0],frozen);assert_eq!(a.audit_source_digest(),dig);
        a.export_sheet(true);a.export_sheet(false);let f1=dir.join(format!("drawing_{}_A3.svg",first.id().simple()));let d1=dir.join(format!("drawing_{}_A3.dxf",first.id().simple()));
        let svg1=std::fs::read_to_string(&f1).unwrap();assert!(svg1.contains("4000.00")&&svg1.contains("GA-03A"));assert!(std::fs::read_to_string(&d1).unwrap().contains("4000.00"));assert_eq!(std::fs::read_to_string(&f2).unwrap(),svg2);
        if let Some(output)=std::env::var_os("ENGOS_R17_EXPORTS"){let d=PathBuf::from(output);std::fs::create_dir_all(&d).unwrap();for (source,name) in [(&f1,"GA.svg"),(&d1,"GA.dxf"),(&f2,"DETAIL.svg"),(&d2,"DETAIL.dxf")]{std::fs::copy(source,d.join(name)).unwrap();}}
        capture(&mut a,"R17A_zh_book_general");a.ui_lang=UiLang::EnUs;capture(&mut a,"R17A_en_book_general");a.ui_lang=UiLang::ZhCn;
        let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();let mut reopened=EngCraftDesktopApp::blank();reopened.replace_document(doc);reopened.switch_module(ModuleId::Drawing2D);reopened.task_tab=TaskTab::ViewPalette;reopened.drawing.group=5;
        assert_eq!(reopened.drawing.sheet,first.sheet);assert_eq!(reopened.drawing.issue_book.id(),first.id());assert_eq!(reopened.drawing.issue_book.records[0],frozen);assert_eq!(reopened.drawing.sheet_archive[0].sheet,second_entry.sheet);
        click_palette(&mut reopened,&Drawing::book_label(&second_entry.sheet,second));assert_eq!(reopened.drawing.sheet,second_entry.sheet);assert_eq!(reopened.audit_source_digest(),dig);assert_eq!(reopened.doc.entities,model);assert_eq!(reopened.doc.revision,rev);
        // Current drawing is fine but the inactive first source is stale: audit must review whole book.
        reopened.doc.entities[0].dims.length=FixedLength::from_mm(4500);reopened.recompute_all();assert!(reopened.drawing_geometry_ready());assert!(!reopened.drawing_book_ready());assert!(reopened.audit_sheet_basis().1.iter().any(|e|e.contains("GA-03A")&&e.contains("尺寸")));let audit=reopened.audit_payload();assert_eq!(audit["findings"].as_array().unwrap().iter().find(|f|f["code"]=="drawing").unwrap()["status"],"REVIEW");capture(&mut reopened,"R17A_zh_inactive_stale");
        // New blank can be retained or explicitly removed; authored/issued sheets cannot be removed.
        click_ribbon_labels(&mut reopened,&["新建图纸","确认新建空白图框"]);assert_eq!(reopened.drawing.sheet_archive.len(),2);
        click_palette(&mut reopened,"移除空白图纸");click_palette(&mut reopened,"取消移除图纸");assert_eq!(reopened.drawing.sheet_archive.len(),2);
        click_palette(&mut reopened,"移除空白图纸");click_palette(&mut reopened,"确认移除空白图纸");assert_eq!(reopened.drawing.sheet_archive.len(),1);assert!(reopened.drawing.book_entries().iter().any(|e|e.id()==first.id()));
        // Unconfirmed marks on a sheet block switching/new and preserve candidate and archive.
        reopened.drawing.set_tool(Tool::Dim);reopened.drawing.anchors.push(Anchor{view:View::Top,entity:None,xy:[0.,0.],binding:None});let current=reopened.doc.drawing.clone();let target=reopened.drawing.sheet_archive[0].id();assert!(reopened.drawing.switch_sheet(target,&mut reopened.doc,false).is_err());reopened.new_blank_sheet();assert_eq!(reopened.doc.drawing,current);assert_eq!(reopened.drawing.anchors.len(),1);reopened.drawing.cancel_tool();
        // Corrupt duplicated sheet ID fails closed and never overwrites raw source.
        let mut bad=reopened.export_snapshot();let current=bad.drawing["issue_book"].clone();bad.drawing["sheet_archive"][0]["issue_book"]=current;
        reopened.replace_document(bad.clone());assert!(reopened.drawing.issue_error.is_some());reopened.new_blank_sheet();assert_eq!(reopened.doc.drawing,bad.drawing);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn blank_professional_frame_explicit_insert_new_and_reopen_legacy(){
        let mut a=EngCraftDesktopApp::blank();
        a.switch_module(ModuleId::Drawing2D);
        let blank=|a:&EngCraftDesktopApp|{
            let s=scene(a);
            assert!(s.views.is_empty()&&s.hits.is_empty()&&s.labels.is_empty());
            assert!(a.drawing.is_blank_sheet());
            assert_eq!(a.drawing.sheet.frame_style,FrameStyle::ProfessionalA3);
            assert!(a.drawing.sheet.number.is_empty()&&a.drawing.sheet.title.is_empty());
            assert_eq!(a.drawing.sheet.table,3);
            assert!(s.items.iter().all(|i|matches!(i.layer,BORDER|TEXT)));
            let svg=s.svg();assert!(svg.contains("图号 / DRAWING NO.")&&svg.contains("图幅 / SIZE")&&svg.contains("A3"));
            assert!(!svg.contains("总装布置图")&&!svg.contains("俯视图")&&!svg.contains("BOM")&&!svg.contains("QTO"));
        };
        blank(&a);assert_eq!(a.task_tab,TaskTab::None);assert!(a.doc.drawing.is_null());
        capture(&mut a,"03A_revised_blank");
        let before=a.doc.drawing.clone();
        click_ribbon_labels(&mut a,&["标准三视图"]);
        assert_eq!(a.doc.drawing,before);blank(&a);
        let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::new_v4();e.name="A · 矩形构件".into();e.origin=FixedPoint3D::ORIGIN;e.dims=ExactDimension3D::from_mm(4000,2000,300);e.param_bindings=Default::default();e.property_overrides.clear();
        let id=e.id;a.doc.entities.push(e);a.recompute_all();
        a.switch_module(ModuleId::Features);a.switch_module(ModuleId::Drawing2D);
        blank(&a);assert_eq!(a.task_tab,TaskTab::None);assert!(a.doc.drawing.is_null());
        capture(&mut a,"03A_revised_blank_with_model");
        let dir=std::env::temp_dir().join(format!("engos-03a-rev-{}",Uuid::new_v4()));a.export_dir=dir.clone();
        a.export_sheet(true);assert!(!dir.exists());
        a.mark_and_advance(eng_bundle::StepStatus::Done);assert_eq!(a.active_module,ModuleId::Drawing2D);
        click_ribbon_labels(&mut a,&["标准三视图"]);
        assert_eq!(scene(&a).views.len(),3);
        assert!(scene(&a).hits.iter().all(|h|h.id==id));
        assert!(a.drawing.sheet.views_inserted&&a.drawing.sheet.table==3&&a.drawing.sheet.marks.is_empty());
        assert_eq!(a.doc.entities.len(),1);
        capture(&mut a,"03A_revised_inserted");
        let old=a.drawing.sheet.clone();a.drawing.sheet.number="GA-001".into();a.drawing.sheet.title="矩形构件详图".into();
        a.drawing.sheet.author="制图示例".into();a.drawing.sheet.checker="复核示例".into();a.drawing.sheet.date="2026-12-29".into();
        a.drawing.sheet.scope=Some(id);a.drawing.sheet.scale=50.;a.drawing.save_change(old,&mut a.doc);
        let b=bounds(&a.doc.entities[0],View::Top);
        place_dim(&mut a,View::Top,b.left_top(),b.right_top(),1);
        assert_eq!(Scene::stored_distance(&a.drawing.sheet.marks[0]),Some(4000.));
        a.drawing.group=2;a.task_tab=TaskTab::ViewPalette;
        capture(&mut a,"03A_revised_authored");
        assert!(a.sheet_issues().is_empty(),"{:?}",a.sheet_issues());
        a.export_sheet(true);assert!(dir.join("drawing_A3.svg").is_file());
        assert!(std::fs::read_to_string(dir.join("drawing_A3.svg")).unwrap().contains("4000.00"));
        let authored=a.drawing.sheet.clone();
        a.switch_module(ModuleId::Features);a.switch_module(ModuleId::Drawing2D);assert_eq!(a.drawing.sheet,authored);
        let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();
        a.replace_document(doc);assert_eq!(a.drawing.sheet,authored);
        click_ribbon_labels(&mut a,&["新建图纸","确认新建空白图框"]);
        blank(&a);assert_eq!(a.doc.entities.len(),1);
        let (_,blank_doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();
        let mut reopened=EngCraftDesktopApp::blank();reopened.replace_document(blank_doc);blank(&reopened);
        let blank_id=a.drawing.issue_book.id();let prior=a.drawing.sheet_archive[0].id();
        a.drawing.switch_sheet(prior,&mut a.doc,false).unwrap();assert_eq!(a.drawing.sheet,authored);
        a.drawing.switch_sheet(blank_id,&mut a.doc,false).unwrap();blank(&a);
        a.drawing.switch_sheet(prior,&mut a.doc,false).unwrap();
        // Pre-upgrade ECP has no frame or insertion fields. Keep its original
        // layout, source, explicit annotations, and available views.
        let mut legacy=a.export_snapshot();
        let mut old_json=serde_json::to_value(&authored).unwrap();
        for k in ["views_inserted","frame_style","checker","date"]{old_json.as_object_mut().unwrap().remove(k);}
        legacy.drawing=old_json;
        a.replace_document(legacy);assert_eq!(a.drawing.sheet.frame_style,FrameStyle::LegacyA3);
        assert!(a.drawing.sheet.views_inserted&&a.drawing.sheet.scope==Some(id));
        assert_eq!(a.drawing.sheet.marks,authored.marks);assert_eq!(scene(&a).views.len(),3);
        assert_eq!(scene(&a).exact_distance(&a.drawing.sheet.marks[0]),Some(4000.));
        std::fs::remove_dir_all(dir).unwrap();
    }
    fn r08_review_fixture()->EngCraftDesktopApp{
        let mut a=app();let b=bounds(&a.doc.entities[0],View::Top);place_dim(&mut a,View::Top,b.left_top(),b.right_top(),1);
        a.doc.entities[0].dims.length=FixedLength::from_mm(4500);a.recompute_all();a.drawing.selected=Some(0);click_palette(&mut a,"预览尺寸复核");assert_eq!(a.drawing.dimension_review_values(),Some((4000.,4500.)));a
    }
    #[test]
    fn r08_actual_drawing_review_tab_preservation(){
        let mut a=r08_review_fixture();let old=a.drawing.review.clone();let committed=a.doc.drawing.clone();
        click_ribbon_labels(&mut a,&["04 属性"]);
        assert_eq!(a.drawing.review,old,"top module tab must preserve drawing review");assert_eq!(a.doc.drawing,committed);assert_eq!(a.active_module,ModuleId::Drawing2D);
        capture(&mut a,"R08_zh_review_preserved");
        a.ui_lang=UiLang::EnUs;capture(&mut a,"R08_en_review_preserved");a.ui_lang=UiLang::ZhCn;
        // Actual menu viewport conversion must not leave the drawing workspace.
        click_ribbon_labels(&mut a,&["视图","视图方向","等轴测"]);assert_eq!(a.active_module,ModuleId::Drawing2D);assert_eq!(a.vp.mode,ViewportMode::Drawing2D);assert_eq!(a.drawing.review,old);
        // Model revision changes make the review stale without dropping it.
        a.doc.entities[0].dims.length=FixedLength::from_mm(4800);a.recompute_all();click_palette(&mut a,"确认复核尺寸");assert_eq!(a.drawing.review,old);assert_eq!(a.doc.drawing,committed);capture(&mut a,"R08_zh_review_stale");
        a.export_sheet(true);assert!(!a.export_dir.exists());a.deliver();assert!(!a.export_dir.exists());
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::compact_ui_tests::full_click(&mut a,&ctx,"取消交付预览");
        // Ordinary ECP saves the committed sheet and keeps the unsaved candidate alive.
        crate::compact_ui_tests::full_click(&mut a,&ctx,"文件");crate::compact_ui_tests::full_click(&mut a,&ctx,"保存工程包    Ctrl+S");
        let (_,saved)=unpack_ecp_bundle(&std::fs::read(a.export_dir.join(&a.project_file)).unwrap()).unwrap();assert_eq!(saved.drawing,committed);assert_eq!(a.drawing.review,old);
        crate::compact_ui_tests::full_click(&mut a,&ctx,"返回工作区");assert_eq!(a.drawing.review,old);
        click_palette(&mut a,"取消当前图纸候选");assert!(!a.drawing.has_pending_edit());assert_eq!(a.doc.drawing,committed);
        a.drawing.selected=Some(0);click_palette(&mut a,"预览尺寸复核");assert_eq!(a.drawing.dimension_review_values(),Some((4000.,4800.)));click_palette(&mut a,"确认复核尺寸");assert!(!a.drawing.has_pending_edit());assert_eq!(Scene::stored_distance(&a.drawing.sheet.marks[0]),Some(4800.));
        let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,doc)=unpack_ecp_bundle(&bytes).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(doc);assert_eq!(b.drawing.sheet.marks,a.drawing.sheet.marks);assert!(!b.drawing.has_pending_edit());std::fs::remove_dir_all(&a.export_dir).unwrap();
    }
    #[test]
    fn r08_actual_drawing_review_tool_preservation(){
        let mut a=r08_review_fixture();let old=a.drawing.review.clone();let committed=a.doc.drawing.clone();
        click_ribbon_labels(&mut a,&["形位公差"]);
        assert_eq!(a.drawing.review,old,"new drawing tool must preserve previous review");assert_eq!(a.doc.drawing,committed);
        click_palette(&mut a,"取消当前图纸候选");assert!(!a.drawing.has_pending_edit());assert_eq!(a.doc.drawing,committed);
        a.drawing.selected=Some(0);click_palette(&mut a,"重新取点 · 保留原尺寸直到确认");assert!(a.drawing.replace_dimension.is_some());let original=a.drawing.replace_original.clone();
        click_ribbon_labels(&mut a,&["形位公差"]);assert_eq!(a.drawing.replace_original,original);assert_eq!(a.doc.drawing,committed);capture(&mut a,"R08_zh_repick_pending");
        click_palette(&mut a,"取消当前图纸候选");assert_eq!(a.doc.drawing,committed);assert!(!a.drawing.has_pending_edit());
    }
    #[test]
    fn r08_actual_issue_invalid_refresh_preserves_preview(){
        let mut a=app();a.drawing.sheet.author="Synthetic Reviewer".into();a.drawing.sync(&mut a.doc);a.drawing.group=4;a.drawing.issue_purpose="First issue review".into();
        click_palette(&mut a,"预览发图快照");let old=a.drawing.issue_preview.clone();assert!(old.is_some());a.drawing.issue_purpose.clear();
        click_palette(&mut a,"预览发图快照");assert_eq!(a.drawing.issue_preview,old,"invalid new preview must preserve previous issue candidate");assert!(a.drawing.issue_book.records.is_empty());capture(&mut a,"R08_zh_issue_candidate_retained");
        click_palette(&mut a,"取消发图预览");assert!(!a.drawing.has_pending_edit());a.drawing.issue_purpose="Reviewed issue".into();click_palette(&mut a,"预览发图快照");click_palette(&mut a,"确认冻结快照");let frozen=a.drawing.issue_book.records[0].clone();
        a.drawing.issue_purpose="Next issue".into();click_palette(&mut a,"预览发图快照");let old=a.drawing.issue_preview.clone();a.drawing.issue_purpose.clear();click_palette(&mut a,"预览发图快照");assert_eq!(a.drawing.issue_preview,old);assert_eq!(a.drawing.issue_book.records[0],frozen);
        click_palette(&mut a,"取消发图预览");let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,d)=unpack_ecp_bundle(&bytes).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(d);assert_eq!(b.drawing.issue_book.records[0],frozen);assert!(!b.drawing.has_pending_edit());
    }
    fn r08_canvas_pick(a:&mut EngCraftDesktopApp,paper:Pos2){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,900.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.drawing_canvas(ui));});
        let _=run(a,vec![]);let out=run(a,vec![]);
        let page=out.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Rect(r) if r.fill==Color32::WHITE&&(r.rect.width()/r.rect.height()-420./297.).abs()<0.01=>Some(r.rect),_=>None}).max_by(|a,b|a.area().total_cmp(&b.area())).expect("actual drawing paper rectangle");
        let pos=page.min+paper.to_vec2()*(page.width()/420.);
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    #[test]
    fn r18k_actual_linked_leader_real_canvas_source_reselect_and_frozen_history(){
        use crate::compact_ui_tests::{full_click,capture_context};
        let mut a=app();let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        a.drawing.sheet.author="Reviewer".into();a.drawing.note="Wall corner".into();let original=a.drawing.sheet.clone();
        let sc=scene(&a);let f=sc.frame(View::Top).unwrap();let b=bounds(&a.doc.entities[0],View::Top);let tip=f.paper(b.left_top());let label=tip+vec2(25.,-10.);
        click_ribbon_labels(&mut a,&["关联引线"]);assert_eq!(a.drawing.tool,Tool::LeaderNote);r08_canvas_pick(&mut a,f.paper(b.center()));assert!(a.drawing.anchors.is_empty());r08_canvas_pick(&mut a,tip);assert_eq!(a.drawing.anchors.len(),1);assert!(a.drawing.anchors[0].binding.is_some());
        r08_canvas_pick(&mut a,tip);assert_eq!(a.drawing.sheet,original);assert!(a.drawing.has_pending_edit());capture_context(&mut a,&ctx,"R18K_zh_invalid_label");a.drawing.cancel_tool();assert_eq!(a.drawing.sheet,original);
        click_ribbon_labels(&mut a,&["关联引线"]);r08_canvas_pick(&mut a,tip);r08_canvas_pick(&mut a,label);assert_eq!(a.drawing.sheet.marks.len(),1,"{}",a.drawing.message);let m=a.drawing.sheet.marks[0].clone();assert_eq!(m.kind,Tool::LeaderNote);assert_eq!(m.anchors[0].entity,Some(a.doc.entities[0].id));assert!(scene(&a).leader_geometry(&m).is_some());assert!(a.sheet_issues().is_empty(),"{:?}",a.sheet_issues());capture_context(&mut a,&ctx,"R18K_zh_linked_leader");
        let old_model=a.doc.entities.clone();a.drawing.group=4;a.drawing.issue_purpose="Leader original".into();full_click(&mut a,&ctx,"预览发图快照");assert!(a.drawing.issue_preview.is_some(),"{}",a.drawing.message);full_click(&mut a,&ctx,"确认冻结快照");let frozen=a.drawing.issue_book.records[0].clone();assert!(frozen.svg.contains("engos-linked-leaders"));assert!(frozen.dxf.contains("ENGOS_LINKED_LEADER"));
        if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let d=std::path::PathBuf::from(dir);std::fs::write(d.join("R18K_original.svg"),&frozen.svg).unwrap();std::fs::write(d.join("R18K_original.dxf"),&frozen.dxf).unwrap();}
        let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();let mut reopened=EngCraftDesktopApp::blank();reopened.replace_document(doc);assert_eq!(reopened.drawing.sheet.marks[0],m);assert_eq!(reopened.drawing.issue_book.records[0],frozen);
        a.doc.entities[0].dims=ExactDimension3D::from_mm(4500,2000,300);a.recompute_all();assert!(scene(&a).stale_mark(&m));assert!(scene(&a).leader_evidence.is_empty());assert!(!a.sheet_issues().is_empty());a.drawing.group=4;full_click(&mut a,&ctx,"预览发图快照");assert!(a.drawing.issue_preview.is_none());capture_context(&mut a,&ctx,"R18K_zh_stale_rejected");assert_eq!(a.drawing.issue_book.records[0],frozen);
        a.drawing.group=2;a.drawing.selected=Some(0);click_palette(&mut a,"重新取点关联引线");assert!(a.drawing.replace_dimension.is_some());a.drawing.cancel_tool();assert_eq!(a.drawing.sheet.marks[0],m);
        a.drawing.selected=Some(0);click_palette(&mut a,"重新取点关联引线");let sc=scene(&a);let f=sc.frame(View::Top).unwrap();let b=bounds(&a.doc.entities[0],View::Top);let p=f.paper(b.left_top());r08_canvas_pick(&mut a,p);r08_canvas_pick(&mut a,p+vec2(25.,-10.));assert_eq!(a.drawing.sheet.marks.len(),1);assert!(!scene(&a).stale_mark(&a.drawing.sheet.marks[0]));assert_eq!(a.drawing.issue_book.records[0],frozen);assert_ne!(a.doc.entities,old_model);a.ui_lang=UiLang::EnUs;let ec=egui::Context::default();install_solidworks_theme(&ec);capture_context(&mut a,&ec,"R18K_en_reselected");
        if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let d=std::path::PathBuf::from(dir);let s=scene(&a);std::fs::write(d.join("R18K_reviewed.svg"),s.svg()).unwrap();std::fs::write(d.join("R18K_reviewed.dxf"),s.dxf()).unwrap();std::fs::write(d.join("R18K_reviewed.ecp"),pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();}
        println!("Actual leader UI: unique real projected vertex, invalid label and cancellation preserve mark, frozen SVG/DXF & ECP, geometry edit invalidates, reselect uses new source without overwriting archive.");
    }
    #[test]
    fn r08_actual_canvas_anchor_continue_or_cancel(){
        let mut a=app();let b=bounds(&a.doc.entities[0],View::Top);let s=scene(&a);let f=s.frame(View::Top).unwrap();
        let p=f.paper(b.left_top());let q=f.paper(b.right_top());let mid=f.paper(b.left_top()+(b.right_top()-b.left_top())*0.5)+vec2(0.,-7.);
        click_ribbon_labels(&mut a,&["智能尺寸"]);assert_eq!(a.drawing.tool,Tool::Dim);
        r08_canvas_pick(&mut a,p);assert_eq!(a.drawing.anchors.len(),1,"{}",a.drawing.message);let first=a.drawing.anchors.clone();
        let committed=a.doc.drawing.clone();click_ribbon_labels(&mut a,&["形位公差"]);assert_eq!(a.drawing.anchors,first);assert_eq!(a.doc.drawing,committed);capture(&mut a,"R08_zh_anchor_pending");
        click_ribbon_labels(&mut a,&["04 属性"]);assert_eq!(a.active_module,ModuleId::Drawing2D);assert_eq!(a.drawing.anchors,first);
        r08_canvas_pick(&mut a,q);assert_eq!(a.drawing.anchors.len(),2,"{}",a.drawing.message);r08_canvas_pick(&mut a,mid);assert!(!a.drawing.has_pending_edit());assert_eq!(Scene::stored_distance(&a.drawing.sheet.marks[0]),Some(4000.));
        capture(&mut a,"R08_zh_anchor_committed");
    }
    #[test]
    fn exact_bound_dimension_scale_projection_source_review_and_export(){
        let mut a=app();let id=a.doc.entities[0].id;
        let b=bounds(&a.doc.entities[0],View::Top);
        place_dim(&mut a,View::Top,b.left_top(),b.right_top(),1);
        let original=a.drawing.sheet.marks[0].clone();
        assert_eq!(Scene::stored_distance(&original),Some(4000.));
        assert_eq!(scene(&a).exact_distance(&original),Some(4000.));
        assert_eq!(scene(&a).frame(View::Top).unwrap().k,1./50.);
        assert!((scene(&a).frame(View::Top).unwrap().paper(b.left_top()).distance(scene(&a).frame(View::Top).unwrap().paper(b.right_top()))-80.).abs()<0.001);
        assert!(a.sheet_issues().is_empty(),"{:?}",a.sheet_issues());
        capture(&mut a,"03A_linked_dimension");
        a.drawing.sheet.scale=100.;a.drawing.sheet.first=true;
        let s=scene(&a);let f=s.frame(View::Top).unwrap();
        assert!((f.paper(b.left_top()).distance(f.paper(b.right_top()))-40.).abs()<0.001);
        assert!(f.window.center().y>s.frame(View::Front).unwrap().window.center().y);
        assert_eq!(s.exact_distance(&original),Some(4000.));assert!(s.stale_dimensions.is_empty());a.drawing.sheet.first=false;a.drawing.sheet.scale=50.;
        let dir=std::env::temp_dir().join(format!("engos-03a-{}",Uuid::new_v4()));a.export_dir=dir.clone();
        a.export_sheet(true);let path=dir.join("drawing_A3.svg");let before=std::fs::read_to_string(&path).unwrap();assert!(before.contains("4000.00"));
        a.doc.entities[0].dims.length=FixedLength::from_mm(4500);a.recompute_all();
        let s=scene(&a);assert_eq!(s.exact_distance(&original),Some(4500.));assert_eq!(s.stale_dimensions,vec![0]);
        assert_eq!(Scene::stored_distance(&a.drawing.sheet.marks[0]),Some(4000.));
        assert!(!a.sheet_issues().is_empty());a.mark_and_advance(eng_bundle::StepStatus::Done);assert_eq!(a.active_module,ModuleId::Drawing2D);a.export_sheet(true);assert!(a.drawing.message.contains("未写入文件"));assert_eq!(std::fs::read_to_string(&path).unwrap(),before);
        a.drawing.prepare_dimension_review(&s,0).unwrap();
        assert_eq!(a.drawing.dimension_review_values(),Some((4000.,4500.)));
        a.drawing.selected=Some(0);capture(&mut a,"03A_stale_review");
        // Out-of-band second change prevents stale confirmation; original
        // geometry anchor and stored value remain immutable.
        a.doc.entities[0].dims.length=FixedLength::from_mm(4800);a.recompute_all();
        let s=scene(&a);assert!(a.drawing.confirm_dimension_review(&s,&mut a.doc).is_err());
        assert_eq!(a.drawing.sheet.marks[0],original);assert!(a.drawing.review.is_some());a.drawing.cancel_tool();
        a.doc.entities[0].dims.length=FixedLength::from_mm(4500);a.recompute_all();
        a.drawing.selected=Some(0);click_palette(&mut a,"预览尺寸复核");
        assert_eq!(a.drawing.dimension_review_values(),Some((4000.,4500.)));
        click_palette(&mut a,"确认复核尺寸");
        assert_eq!(Scene::stored_distance(&a.drawing.sheet.marks[0]),Some(4500.));assert_eq!(a.drawing.sheet.marks[0].anchors[0].entity,Some(id));
        assert!(a.sheet_issues().is_empty(),"{:?}",a.sheet_issues());
        a.export_sheet(true);a.export_sheet(false);
        assert!(std::fs::read_to_string(&path).unwrap().contains("4500.00"));
        assert!(std::fs::read_to_string(dir.join("drawing_A3.dxf")).unwrap().contains("4500.00"));
        a.drawing.history(false,&mut a.doc);assert!(!scene(&a).stale_dimensions.is_empty());
        a.drawing.history(true,&mut a.doc);assert!(scene(&a).stale_dimensions.is_empty());
        let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();let (_,doc)=unpack_ecp_bundle(&bytes).unwrap();
        let old=a.drawing.sheet.clone();a.replace_document(doc);assert_eq!(old,a.drawing.sheet);
        assert_eq!(scene(&a).exact_distance(&a.drawing.sheet.marks[0]),Some(4500.));
        assert!(a.sheet_issues().is_empty());
        capture(&mut a,"03A_review_confirmed");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn drawing_i18n_actual_frozen_issue(){
        let mut a=app();let old=a.drawing.sheet.clone();
        a.drawing.sheet.author="原图作者 A-17".into();
        a.drawing.save_change(old,&mut a.doc);
        place_dim(&mut a,View::Top,pos2(10000.,-8000.),pos2(14000.,-8000.),0);
        assert!(a.sheet_issues().is_empty(),"{:?}",a.sheet_issues());
        a.drawing.group=4;a.drawing.issue_purpose="Internal review".into();a.ui_lang=UiLang::EnUs;
        let before=a.doc.drawing.clone();
        crate::compact_ui_tests::click(&mut a,"Preview issue snapshot");
        assert!(a.drawing.issue_preview.is_some(),"{}",a.drawing.message);
        assert_eq!(a.doc.drawing,before);
        crate::compact_ui_tests::click(&mut a,"Confirm frozen snapshot");
        let first=&a.drawing.issue_book.records[0];assert_eq!(serde_json::to_value(&first.manifest).unwrap()["author"],"原图作者 A-17");
        assert!(first.svg.contains("4000.00"));assert!(first.dxf.contains("4000.00"));first.verify().unwrap();
        crate::compact_ui_tests::capture(&mut a,"UI02A_03_en_frozen");
    }
    #[test]
    fn drawing_issue_immutable_revisions_actual_clicks_and_export_bytes(){
        let mut a=EngCraftDesktopApp::blank();
        a.switch_module(ModuleId::Drawing2D);
        a.drawing.group=4;
        click_palette(&mut a,"预览发图快照");
        assert!(a.drawing.issue_preview.is_none());
        assert!(a.drawing.message.contains("空白图框"));
        let mut a=app();
        let id=a.doc.entities[0].id;
        let old=a.drawing.sheet.clone();
        a.drawing.sheet.author="工程师".into();
        a.drawing.save_change(old,&mut a.doc);
        place_dim(&mut a,View::Top,pos2(10000.,-8000.),pos2(14000.,-8000.),0);
        assert!(a.sheet_issues().is_empty(),"{:?}",a.sheet_issues());
        a.drawing.group=4;a.drawing.issue_purpose="初次内部技术审查".into();
        let dir=std::env::temp_dir().join(format!("engos-03b-{}",Uuid::new_v4()));
        a.export_dir=dir.clone();
        let before=a.doc.drawing.clone();
        click_palette(&mut a,"预览发图快照");
        assert!(a.drawing.issue_preview.is_some(),"{}",a.drawing.message);
        assert_eq!(a.doc.drawing,before);
        capture(&mut a,"03B_issue_preview");
        click_palette(&mut a,"确认冻结快照");
        assert_eq!(a.drawing.issue_book.records.len(),1);
        let first=a.drawing.issue_book.records[0].clone();
        assert!(first.svg.contains("4000.00"));assert!(first.dxf.contains("4000.00"));
        first.verify().unwrap();
        let manifest=serde_json::to_value(&first.manifest).unwrap();
        assert_eq!(manifest["source_entities"][0][2].as_str().unwrap().parse::<f64>().unwrap(),2.4);
        click_palette(&mut a,"导出冻结版");
        click_palette(&mut a,"校验已导出快照");
        let folder=dir.join(first.dirname());
        let original=std::fs::read(folder.join("drawing.svg")).unwrap();
        assert_eq!(original,first.svg.as_bytes());
        capture(&mut a,"03B_frozen_issue");
        // A metadata change between preview and confirmation may not silently publish.
        a.drawing.issue_purpose="下一版".into();
        click_palette(&mut a,"预览发图快照");
        let old=a.drawing.sheet.clone();
        a.drawing.sheet.title="更新标题".into();
        a.drawing.save_change(old,&mut a.doc);
        click_palette(&mut a,"确认冻结快照");
        assert_eq!(a.drawing.issue_book.records.len(),1);
        assert!(a.drawing.message.contains("过期"));
        a.doc.entities[0].dims.length=FixedLength::from_mm(4500);a.recompute_all();
        click_palette(&mut a,"预览发图快照");
        assert!(a.drawing.issue_preview.is_some());
        click_palette(&mut a,"取消发图预览");
        click_palette(&mut a,"预览发图快照");assert!(a.drawing.issue_preview.is_none());assert!(a.drawing.message.contains("复核"));
        let s=scene(&a);a.drawing.prepare_dimension_review(&s,0).unwrap();
        a.drawing.confirm_dimension_review(&s,&mut a.doc).unwrap();
        click_palette(&mut a,"预览发图快照");
        click_palette(&mut a,"确认冻结快照");
        assert_eq!(a.drawing.issue_book.records.len(),2);
        assert_eq!(a.drawing.issue_book.records[0],first);
        assert!(a.drawing.issue_book.records[1].svg.contains("4500.00"));
        assert_eq!(serde_json::to_value(&a.drawing.issue_book.records[1].manifest).unwrap()["source_entities"][0][2].as_str().unwrap().parse::<f64>().unwrap(),2.7);
        click_palette(&mut a,"导出冻结版");
        capture(&mut a,"03B_revised_issue");
        assert_eq!(std::fs::read(folder.join("drawing.svg")).unwrap(),original);
        a.drawing.history(false,&mut a.doc);a.drawing.history(true,&mut a.doc);
        a.new_blank_sheet();
        assert!(a.drawing.is_blank_sheet());assert!(a.drawing.issue_book.records.is_empty());assert_eq!(a.drawing.sheet_archive[0].issue_book.records.len(),2);
        assert!(has_live_entity_reference(&a.doc,id));
        let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();
        a.replace_document(doc);
        assert!(a.drawing.is_blank_sheet());let prior=a.drawing.sheet_archive[0].id();a.drawing.switch_sheet(prior,&mut a.doc,false).unwrap();assert_eq!(a.drawing.issue_book.records[0],first);
        a.drawing.selected_issue=Some(0);a.drawing.group=4;
        std::fs::write(folder.join("drawing.svg"),b"tampered").unwrap();
        click_palette(&mut a,"校验已导出快照");assert!(a.drawing.message.contains("不符"),"actual message: {:?}",a.drawing.message);
        click_palette(&mut a,"导出冻结版");assert_eq!(std::fs::read(folder.join("drawing.svg")).unwrap(),b"tampered");
        // Invalid archive hash is retained, editing and new issue are blocked.
        let mut corrupt=a.doc.clone();corrupt.drawing["issue_book"]["records"][0]["svg"]="bad".into();
        a.replace_document(corrupt);
        assert!(a.drawing.issue_error.is_some());
        let raw=a.doc.drawing.clone();
        let old=a.drawing.sheet.clone();a.drawing.sheet.title="不可覆盖".into();a.drawing.save_change(old,&mut a.doc);
        assert_eq!(a.doc.drawing,raw);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn exact_fractional_measurement_and_explicit_manual_legacy_types(){
        let mut a=app();
        a.doc.entities[0].origin.x=FixedLength::from_mm(100000);
        a.doc.entities[0].dims.length=FixedLength::from_nm(4000123456);
        a.recompute_all();let b=bounds(&a.doc.entities[0],View::Top);
        place_dim(&mut a,View::Top,b.left_top(),b.right_top(),1);
        let m=&a.drawing.sheet.marks[0];
        assert!((Scene::stored_distance(m).unwrap()-4000.123456).abs()<1e-8);
        assert!(scene(&a).svg().contains("4000.12"));
        a.drawing.manual_dimensions=true;
        let s=scene(&a);let f=s.frame(View::Top).unwrap();
        a.drawing.set_tool(Tool::Dim);
        for p in [f.window.center()+vec2(-10.,10.),f.window.center()+vec2(10.,10.),f.window.center()+vec2(0.,18.)]{a.drawing.place(&s,p).unwrap();}
        assert!(a.drawing.sheet.marks[1].anchors.iter().all(|a|a.entity.is_none()&&a.binding.is_none()));
        assert!(scene(&a).svg().contains("手工"));
        let legacy:Anchor=serde_json::from_value(serde_json::json!({"view":"Top","entity":a.doc.entities[0].id,"xy":[0.0,0.0]})).unwrap();
        assert!(legacy.binding.is_none());
        let mut end=legacy.clone();end.xy=[1.,0.];
        a.drawing.sheet.marks.push(Mark{kind:Tool::Dim,anchors:vec![legacy,end],at:[0.,0.],text:String::new(),axis:1});
        assert!(scene(&a).svg().contains("旧式近似尺寸"));
    }
    fn with_hole(e:&mut EngineeringEntity,offset:f64){
        // Use the real profile storage path; the former fixture omitted the
        // required surface evidence and no longer qualifies as verified geometry.
        e.name="B · 带方孔轮廓".into();e.origin=FixedPoint3D::ORIGIN;e.dims=ExactDimension3D::from_mm(1000,600,100);
        cad::load_dxf_profile(e,vec![[0.,0.],[1000.,0.],[1000.,600.],[0.,600.],[0.,0.]],vec![vec![[offset,200.],[offset,400.],[offset+200.,400.],[offset+200.,200.],[offset,200.]]],100.).unwrap();
    }
    #[test]
    fn section_hole_vertices_and_lost_topology_require_repick(){
        let mut a=app();with_hole(&mut a.doc.entities[0],200.);a.recompute_all();
        a.drawing.sheet.scale=10.;a.drawing.sheet.extra=View::Section;a.drawing.sheet.level=50.;
        place_dim(&mut a,View::Top,pos2(200.,-200.),pos2(400.,-200.),1);
        let old=a.drawing.sheet.marks[0].clone();
        assert_eq!(Scene::stored_distance(&old),Some(200.));
        let s=scene(&a);let f=s.frame(View::Section).unwrap();
        let hole=Rect::from_two_pos(f.paper(pos2(200.,-200.)),f.paper(pos2(400.,-400.))).shrink(0.01);
        let hatches:Vec<_>=s.items.iter().filter_map(|i|if i.layer==HATCH{if let Ink::Line(x,y)=i.ink{Some((x,y))}else{None}}else{None}).collect();
        assert!(!hatches.is_empty());assert!(hatches.iter().all(|(x,y)|clip(hole,*x,*y).is_none()));
        assert_eq!(eng_qto::measure_entity_exact(&a.doc.entities[0]).net_volume_m3,dec!(0.056));
        capture(&mut a,"03A_section_hole");
        with_hole(&mut a.doc.entities[0],250.);a.recompute_all();let s=scene(&a);
        assert!(s.stale_mark(&old));assert!(s.exact_distance(&old).is_none());
        assert!(a.drawing.prepare_dimension_review(&s,0).is_err());assert_eq!(a.drawing.sheet.marks[0],old);
        // Explicit replacement transaction, not deletion until completed.
        a.drawing.selected=Some(0);click_palette(&mut a,"重新取点 · 保留原尺寸直到确认");
        assert_eq!(a.drawing.replace_dimension,Some(0));
        let f=s.frame(View::Top).unwrap();
        a.drawing.place(&s,f.paper(pos2(250.,-200.))).unwrap();
        assert_eq!(a.drawing.sheet.marks[0],old);
        a.drawing.set_tool(Tool::Select);assert_eq!(a.drawing.sheet.marks[0],old);
        a.drawing.set_tool(Tool::Dim);a.drawing.replace_dimension=Some(0);a.drawing.replace_original=Some(a.drawing.sheet.marks[0].clone());
        a.drawing.place(&s,f.paper(pos2(250.,-200.))).unwrap();
        a.drawing.place(&s,f.paper(pos2(450.,-200.))).unwrap();
        let previous=a.drawing.sheet.clone();
        a.drawing.place(&s,f.paper(pos2(350.,-270.))).unwrap();a.drawing.save_change(previous,&mut a.doc);
        assert_eq!(a.drawing.sheet.marks.len(),1);assert_eq!(Scene::stored_distance(&a.drawing.sheet.marks[0]),Some(200.));assert!(scene(&a).stale_dimensions.is_empty());
    }
}
