//! Exact boolean operations on the supported horizontal polygon-layer representation.
//! This is not a general B-rep kernel. Refuse ambiguous metadata and unsupported
//! geometry rather than silently dropping bindings, native openings or solids.
use super::*;

pub(super) fn checked_body(e: &EngineeringEntity) -> Res<Body> {
    if e.locked_by.is_some() { return Err("构件已锁定"); }
    if e.property_overrides.contains_key(eng_bim::VERTICAL_TANK_KEY){return Err("立罐专用壳体不支持通用实体分割、合并或阵列变形；需独立验证");}
    if e.param_bindings != Default::default() { return Err("构件存在外部几何参数绑定，须先解除后操作"); }
    if e.cylinder.is_some() || !e.openings.is_empty() || e.property_overrides.contains_key(exchange::MESH) {
        return Err("不支持原生圆柱、洞口或网格的实体合并/分割");
    }
    if e.property_overrides.get("cad.feature_dependency_stale").is_some_and(|v|v=="true") {
        return Err("前置特征待复核，禁止继续改变几何");
    }
    if [e.dims.length,e.dims.width,e.dims.height].iter().any(|d|d.as_nm()<=0){return Err("实体尺寸必须为正");}
    let b=Body::load(e)?;
    b.validate_layers()?;
    if b.0.first().is_none_or(|l|l.lo.abs()>1e-8) || b.0.windows(2).any(|w|(w[0].hi-w[1].lo).abs()>1e-8) ||
        b.0.iter().any(|l|l.area.0.len()!=1||!l.area.is_valid()||!l.area.unsigned_area().is_finite()||l.area.unsigned_area()<=1e-5) ||
        b.0.windows(2).any(|w|w[0].area.intersection(&w[1].area).unsigned_area()<=1e-5) {
        return Err("当前仅支持连续且各层连通的水平实体");
    }
    if (b.height()-mm(e.dims.height)).abs()>1e-5 || b.volume()<=1e-5 {return Err("实体层数据与高度不一致");}
    let mut bounds=(f64::INFINITY,f64::INFINITY,f64::NEG_INFINITY,f64::NEG_INFINITY);
    for l in &b.0 {let r=l.area.bounding_rect().ok_or("无截面边界")?;
        bounds.0=bounds.0.min(r.min().x);bounds.1=bounds.1.min(r.min().y);
        bounds.2=bounds.2.max(r.max().x);bounds.3=bounds.3.max(r.max().y);}
    if bounds.0.abs()>1e-5||bounds.1.abs()>1e-5||(bounds.2-mm(e.dims.length)).abs()>1e-5||(bounds.3-mm(e.dims.width)).abs()>1e-5{
        return Err("实体层轮廓与XY包围尺寸不一致");
    }
    let measured=eng_qto::measure_entity_exact(e).net_volume_m3.to_string().parse::<f64>().map_err(|_|"实体净量无效")?;
    let actual=b.volume()/1e9;
    if (measured-actual).abs()>1e-10+(actual.abs()*1e-8){return Err("记录的工程净量与实体层计算不一致");}
    Ok(b)
}
fn custom_properties(e:&EngineeringEntity)->Vec<(&str,&str)>{
    e.property_overrides.iter().filter(|(k,_)|!k.starts_with("cad.")&&k.as_str()!=KEY).map(|(k,v)|(k.as_str(),v.as_str())).collect()
}
fn compatible_classification(a:&TagClassification,b:&TagClassification)->bool {
    match (a.pbs(),b.pbs(),a.cbs(),b.cbs()) {
        (None,None,None,None)=>true,
        (Some(p),Some(q),Some(c),Some(d))=>p.project_code==q.project_code&&p.riba_stage==q.riba_stage
            &&p.zone_level==q.zone_level&&p.uniclass_code==q.uniclass_code&&p.role==q.role&&c==d
            &&p.full_code()!=q.full_code(),
        _=>false,
    }
}
fn same_business_metadata(a:&EngineeringEntity,b:&EngineeringEntity)->bool{
    a.storey==b.storey&&a.assembly_group==b.assembly_group&&a.category==b.category&&
    compatible_classification(&a.classification,&b.classification)&&a.property_id==b.property_id&&a.time==b.time&&custom_properties(a)==custom_properties(b)
}
fn split(src:&EngineeringEntity,z:f64)->Res<Vec<EngineeringEntity>>{
    let b=checked_body(src)?;
    let cut=z-mm(src.origin.z);
    if !cut.is_finite() || cut<0.01 || b.height()-cut<0.01 {return Err("分割标高必须在实体内部，两部分厚度至少0.01mm");}
    let mut lower=Vec::new();let mut upper=Vec::new();
    for l in &b.0 {
        if l.lo<cut {lower.push(Layer{hi:l.hi.min(cut),..l.clone()});}
        if l.hi>cut {upper.push(Layer{lo:l.lo.max(cut)-cut,hi:l.hi-cut,area:l.area.clone()});}
    }
    let mut a=src.clone();let mut c=src.clone();
    c.id=Uuid::new_v4();c.name=format!("{} · 上部",src.name);
    // A PBS code identifies a single physical instance. Do not duplicate its
    // business classification into a distinct upper component.
    c.classification=TagClassification::Draft;
    c.origin.z=FixedLength::from_nm((z*1e6).round() as i128);
    let lo=Body(lower);let hi=Body(upper);
    if (lo.volume()+hi.volume()-b.volume()).abs()>b.volume().max(1.)*1e-10{return Err("分割前后净体积不守恒");}
    lo.store(&mut a)?;hi.store(&mut c)?;
    Ok(vec![a,c])
}
fn merge(a:&EngineeringEntity,b:&EngineeringEntity)->Res<Vec<EngineeringEntity>>{
    if a.id==b.id{return Err("请选择两个不同实体");}
    if !same_business_metadata(a,b){return Err("楼层、分类、材料、工期或自定义属性不同；请先明确统一业务属性");}
    let x=checked_body(a)?;let mut y=checked_body(b)?;
    let dz=mm(b.origin.z)-mm(a.origin.z);let delta=origin(b)-origin(a);
    for l in &mut y.0 {l.lo+=dz;l.hi+=dz;l.area=l.area.map_coords(|q|q+delta);}
    // Require true intersection or a coincident horizontal cap of nonzero
    // area. Pure side contact is conservatively unsupported.
    if !x.0.iter().any(|l|y.0.iter().any(|r|l.lo<=r.hi+1e-8&&r.lo<=l.hi+1e-8&&l.area.intersection(&r.area).unsigned_area()>1e-5)){
        return Err("实体无有效体积交集或重合端面；不支持纯边/点接触");
    }
    let mut cuts:Vec<_>=x.0.iter().chain(y.0.iter()).flat_map(|l|[l.lo,l.hi]).collect();
    cuts.sort_by(f64::total_cmp);cuts.dedup_by(|a,b|(*a-*b).abs()<1e-8);
    let base=cuts[0];let mut layers=Vec::new();let mut overlap=0.;
    for w in cuts.windows(2){
        let mid=(w[0]+w[1])*0.5;
        let area=match(x.0.iter().find(|l|l.lo<=mid&&mid<l.hi),y.0.iter().find(|l|l.lo<=mid&&mid<l.hi)){
            (Some(l),Some(r))=>{overlap+=l.area.intersection(&r.area).unsigned_area()*(w[1]-w[0]);l.area.union(&r.area)},
            (Some(l),None)|(None,Some(l))=>l.area.clone(),
            (None,None)=>return Err("合并实体存在空层"),
        };
        if area.0.len()!=1{return Err("并集存在多区域，暂不支持分离实体");}
        layers.push(Layer{lo:w[0]-base,hi:w[1]-base,area});
    }
    let merged=Body(layers);
    let expected=x.volume()+y.volume()-overlap;
    if (merged.volume()-expected).abs()>expected.max(1.)*1e-9{return Err("并集净体积验证失败");}
    let mut out=a.clone();
    out.origin.z=FixedLength::from_nm(( (mm(a.origin.z)+base)*1e6).round() as i128);
    merged.store(&mut out)?;
    checked_body(&out)?;
    Ok(vec![out])
}
impl Cad {
    pub(in crate::cad) fn body_transaction(&self,target:Option<&EngineeringEntity>,secondary:Option<&EngineeringEntity>)->Res<Vec<EngineeringEntity>> {
        let a=target.ok_or("请选择第一实体")?;
        match self.op{
            Op::Split=>if self.elevation.is_finite()&&self.elevation.abs()<=1e7{split(a,self.elevation)}else{Err("分割标高无效")},
            Op::Merge=>merge(a,secondary.ok_or("请选择第二实体")?),
            _=>Err("请选择分割或合并"),
        }
    }
}
impl EngCraftDesktopApp{
    pub(in crate::cad) fn body_transaction_preview(&self,target:Option<&EngineeringEntity>,secondary:Option<&EngineeringEntity>)->Res<Vec<EngineeringEntity>>{
        if self.cad.op==Op::Merge { if let Some(b)=secondary{
            if self.doc.activity_schedule.references_source(b.id)||self.doc.assembly_instances.layout.references_source(b.id)||self.doc.mates.iter().any(|m|m.entity_a_id==b.id||m.entity_b_id==b.id) || self.doc.entities.iter().any(|e|e.time.predecessors.contains(&b.id)){
                return Err("第二实体仍有装配配合或工期前置引用；请先明确解除或改关联");
            }
            if crate::drawing::has_live_entity_reference(&self.doc,b.id){return Err("第二实体仍有工程图关联；请先处理图纸锚点");}
        }}
        self.cad.body_transaction(target,secondary)
    }
    pub(super) fn confirm_body_transaction(&mut self,preview:EngineeringEntity)->Result<(),String>{
        let op=self.cad.op;
        let primary=self.selected_id.ok_or("请选择实体")?;
        let i=self.doc.entities.iter().position(|v|v.id==primary).ok_or("第一实体不存在")?;
        let j=if op==Op::Merge {Some(self.doc.entities.iter().position(|v|Some(v.id)==self.cad.model.merge_target).ok_or("第二实体不存在")?)}else{None};
        let inputs:Vec<_>=std::iter::once(i).chain(j).map(|k|self.doc.entities[k].clone()).collect();
        let mut outputs=vec![preview];outputs.extend(self.cad.model.copies.iter().cloned());
        let fresh=self.body_transaction_preview(inputs.first(),inputs.get(1))?;
        // Recompute actual union/split at confirmation: even out-of-band
        // changes without revision advancement cannot submit stale geometry.
        if outputs.len()!=fresh.len()||outputs[0].id!=primary||
            outputs.iter().zip(&fresh).any(|(a,b)|{let mut b=b.clone();b.id=a.id;!same_model_history_geometry(a,&b)}) {
            return Err("预览数据已变化；请重新预览".into());
        }
        let mut predecessors=Vec::new();
        for e in &inputs{
            if let Some(raw)=e.property_overrides.get("cad.latest_feature_id"){
                let id=Uuid::parse_str(raw).map_err(|_|"输入特征ID无效")?;
                let f=self.doc.model_features.iter().find(|f|f.id==id&&f.applied&&f.review_reason.is_none()&&f.outputs.iter().any(|o|o.entity_id==e.id&&o.geometry_sha256==eng_bundle::model_geometry_sha256(e))).ok_or("输入几何不匹配前置特征或待复核")?;
                if !predecessors.contains(&id){predecessors.push(f.id);}
            }
        }
        if outputs.iter().skip(1).any(|e|self.doc.entities.iter().any(|v|v.id==e.id)){return Err("输出ID冲突".into());}
        let revision=self.doc.revision.checked_add(1).ok_or("工程修订已达上限")?;
        let id=Uuid::new_v4();
        for e in &mut outputs{e.property_overrides.insert("cad.latest_feature_id".into(),id.to_string());e.property_overrides.remove("cad.feature_dependency_stale");}
        let mut parameters=self.cad.feature_parameters();
        parameters["input_bim"]=serde_json::Value::Array(inputs.iter().map(|e|serde_json::json!({"entity_id":e.id,"name":e.name,"storey":e.storey,"group":e.assembly_group,"category":e.category,"material_id":e.property_id,"classification":e.classification,"time":e.time})).collect());
        parameters["output_bim"]=serde_json::Value::Array(outputs.iter().map(|e|serde_json::json!({"entity_id":e.id,"name":e.name,"storey":e.storey,"group":e.assembly_group,"category":e.category,"material_id":e.property_id,"classification":e.classification})).collect());
        let predecessor_versions=predecessors.iter().map(|id|{let f=self.doc.model_features.iter().find(|f|f.id==*id).unwrap();eng_bundle::ModelFeatureVersionRef{id:*id,version:f.version}}).collect();
        let record=eng_bundle::ModelFeatureRecord{id,version:1,prior_versions:vec![],replay_audit:None,operation:op.code().into(),title:op.title().into(),geometry_engine:"Engos horizontal layered polygons v1 (sampled curves)".into(),parameters,sketch:None,predecessors,predecessor_versions,inputs:inputs.iter().map(feature_geometry).collect(),outputs:outputs.iter().map(feature_geometry).collect(),committed_revision:revision,committed_at:Utc::now(),applied:true,review_reason:None};
        let start=j.map_or(i,|j|i.min(j));let end=j.map_or(i,|j|i.max(j))+1;
        let before=self.doc.entities[start..end].to_vec();
        let mut after=Vec::new();
        for (k,e) in before.iter().enumerate(){
            let index=start+k;
            if index==i{after.extend(outputs.iter().cloned());}
            else if Some(index)!=j{after.push(e.clone());}
        }
        self.doc.entities.splice(start..end,after.iter().cloned());
        self.doc.model_features.push(record);
        self.cad.model.undo.push(Change{start,before,after,previous:self.selected_id,selected:Some(primary),feature_id:Some(id),mate_change:None});
        if self.cad.model.undo.len()>20{self.cad.model.undo.remove(0);}
        self.cad.model.redo.clear();
        self.selected_id=Some(primary);self.hidden_ids.remove(&primary);
        self.cad.op=Op::None;self.cad.preview=None;self.cad.preview_error=None;self.cad.preview_key=None;self.cad.model.copies.clear();
        self.invalidate_model_reports();self.recompute_all();self.vp.fit_next=true;self.left_tab=LeftTab::FeaturePbs;
        self.notify(format!("已完成{} · 特征 {}",op.title(),id),false);
        Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn frame(a:&mut EngCraftDesktopApp,ctx:&egui::Context,confirm:bool){
        let mut input=egui::RawInput::default();
        if confirm{for pressed in [true,false]{input.events.push(egui::Event::Key{key:egui::Key::Enter,physical_key:None,pressed,repeat:false,modifiers:Default::default()});}}
        let _=ctx.run(input,|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.cad_panel(ui));});
    }
    fn confirm(a:&mut EngCraftDesktopApp,ctx:&egui::Context){
        frame(a,ctx,false);
        assert!(a.cad.preview.is_some(),"{:?}",a.cad.preview_error);
        frame(a,ctx,true);
        assert_eq!(a.cad.op.title(),Op::None.title(),"{}",a.cad.message);
    }
    fn add_box(a:&mut EngCraftDesktopApp,ctx:&egui::Context,name:&str,x:f64){
        if a.doc.cad_sketch.is_null(){a.cad_open(Rect);}else{a.new_working_sketch();a.cad.start(Rect);}
        a.cad.place(p(x,0.)).unwrap();a.cad.place(p(x+100.,60.)).unwrap();a.apply_sketch();
        a.cad_feature(Op::Boss);a.cad.elevation=0.;a.cad.depth=100.;a.cad.model.name=name.into();
        a.cad.model.material=Some("mat-steel-s355".into());a.cad.model.category=Some(EntityCategory::BimBeam);
        confirm(a,ctx);
    }
    fn quantity(e:&EngineeringEntity)->Decimal{eng_qto::measure_entity_exact(e).net_volume_m3}
    // Offscreen capture of real egui top bar, model property panel and viewport.
    // The test itself is headless; an optional environment path requests the
    // tessellated paint output and font texture for separate CPU rasterization.
    fn capture(a:&mut EngCraftDesktopApp,name:&str){
        let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE")else{return;};
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);ctx.set_pixels_per_point(1.);
        let render=|a:&mut EngCraftDesktopApp|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1600.,1000.))),..Default::default()},|ctx|{
            a.top_bar(ctx);
            egui::SidePanel::left("acceptance-prop").exact_width(450.).show(ctx,|ui|{
                egui::ScrollArea::vertical().show(ui,|ui|a.cad_panel(ui));
            });
            egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx,|ui|{
                let preview=a.model_scene();
                let items=preview.as_deref().unwrap_or(&a.doc.entities);
                let empty=std::collections::HashSet::new();
                let selection=a.cad_preview().map(|e|e.id).or(a.selected_id);
                show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,items,&empty,&empty,items.len(),selection,None,None,None,None,true);
            });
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
        std::fs::write(dir.join(format!("{name}.json")),serde_json::to_vec(&serde_json::json!({"size":[1600,1000],"atlas_size":font.size,"meshes":meshes})).unwrap()).unwrap();
    }
    #[test]
    fn split_and_merge_exact_volume_identity_history_roundtrip(){
        let mut a=EngCraftDesktopApp::blank();let ctx=egui::Context::default();
        add_box(&mut a,&ctx,"A 100 × 60 × 100 mm",0.);
        let original=a.doc.entities[0].clone();let id=original.id;let base_feature=a.doc.model_features[0].id;
        assert_eq!(quantity(&original),dec!(0.000600000));
        let rev=a.doc.revision;
        a.cad_feature(Op::Split);a.cad.elevation=40.;frame(&mut a,&ctx,false);
        assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.entities.len(),1);
        assert_eq!(a.model_scene().unwrap().len(),2);
        let hi=a.cad.model.copies[0].id;
        assert_eq!(quantity(a.cad.preview.as_ref().unwrap()),dec!(0.000240000));
        assert_eq!(quantity(&a.cad.model.copies[0]),dec!(0.000360000));
        capture(&mut a,"02D_split_preview");
        frame(&mut a,&ctx,true);
        assert_eq!(a.doc.revision,rev+1);assert_eq!(a.doc.entities.len(),2);
        assert_eq!(a.doc.entities[0].id,id);assert_eq!(a.doc.entities[1].id,hi);
        assert_eq!(mm(a.doc.entities[1].origin.z),40.);
        let split=a.doc.model_features[1].clone();assert_eq!(split.predecessors,vec![base_feature]);
        assert_eq!(split.inputs.len(),1);assert_eq!(split.outputs.len(),2);
        assert!(split.review_reason.is_none());
        a.model_history(false);assert_eq!(a.doc.entities.len(),1);assert_eq!(a.doc.entities[0].id,id);assert!(!a.doc.model_features[1].applied);
        a.model_history(true);assert_eq!(a.doc.entities.len(),2);assert_eq!(a.doc.entities[1].id,hi);assert!(a.doc.model_features[1].applied);
        a.selected_id=Some(id);a.cad_feature(Op::Merge);a.cad.model.merge_target=Some(hi);frame(&mut a,&ctx,false);
        assert_eq!(quantity(a.cad.preview.as_ref().unwrap()),dec!(0.000600000));
        let prev=a.doc.revision;frame(&mut a,&ctx,true);
        assert_eq!(a.doc.revision,prev+1);assert_eq!(a.doc.entities.len(),1);assert_eq!(a.doc.entities[0].id,id);
        assert!(a.doc.model_features.iter().all(|f|f.review_reason.is_none()),"{:?}",a.doc.model_features.iter().map(|f|&f.review_reason).collect::<Vec<_>>());
        assert_eq!(a.doc.model_features[2].predecessors,vec![split.id]);assert_eq!(a.doc.model_features[2].inputs.len(),2);
        a.model_history(false);assert_eq!(a.doc.entities.len(),2);assert_eq!(a.doc.entities[1].id,hi);
        a.model_history(true);assert_eq!(a.doc.entities.len(),1);
        let bundle=pack_ecp_bundle(&a.export_snapshot()).unwrap();
        let (_,doc)=unpack_ecp_bundle(&bundle).unwrap();let records=doc.model_features.clone();
        a.replace_document(doc);assert_eq!(a.doc.model_features,records);assert_eq!(quantity(&a.doc.entities[0]),dec!(0.000600000));
        assert!(a.doc.model_features.iter().all(|f|f.review_reason.is_none()));
    }
    #[test]
    fn classified_split_retains_unique_pbs_and_union_requires_compatible_cbs(){
        let mut a=EngCraftDesktopApp::blank();let ctx=egui::Context::default();
        add_box(&mut a,&ctx,"A",0.);
        let pbs=eng_tags::PbsTag::new("ENG",eng_tags::RibaStage::S4TechnicalDesign,"L01","Ss_20","STR",1,"A").unwrap();
        let cbs=eng_tags::CbsTag::new("rics-nrm-intl","CBS-1","NRM2-1","Beam","m3",None).unwrap();
        a.doc.entities[0].classification=TagClassification::Classified{pbs:pbs.clone(),cbs:cbs.clone()};
        let e=a.doc.entities[0].clone();
        let mut parts=split(&e,40.).unwrap();
        assert_eq!(parts[0].classification,e.classification);
        assert!(parts[1].classification.pbs().is_none()&&parts[1].classification.cbs().is_none());
        assert!(merge(&parts[0],&parts[1]).is_err());
        let mut p2=pbs.clone();p2.sequence=2;
        parts[1].classification=TagClassification::Classified{pbs:p2,cbs};
        let union=merge(&parts[0],&parts[1]).unwrap();
        assert_eq!(union[0].classification,e.classification);
        assert_eq!(quantity(&union[0]),dec!(0.000600000));
    }
    #[test]
    fn independent_overlap_union_and_reject_referenced_or_disjoint_inputs(){
        let mut a=EngCraftDesktopApp::blank();let ctx=egui::Context::default();
        add_box(&mut a,&ctx,"A · 100 × 60 × 100",0.);
        add_box(&mut a,&ctx,"B · x=50",50.);
        let first=a.doc.entities[0].clone();let second=a.doc.entities[1].clone();
        let ids=[first.id,second.id];let rev=a.doc.revision;
        a.doc.entities[0].time.predecessors=vec![second.id];
        a.selected_id=Some(first.id);a.cad_feature(Op::Merge);a.cad.model.merge_target=Some(second.id);frame(&mut a,&ctx,false);
        assert!(a.cad.preview.is_none());assert!(a.cad.preview_error.as_ref().unwrap().contains("工期前置"));
        capture(&mut a,"02D_merge_blocked");
        frame(&mut a,&ctx,true);assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.entities.len(),2);
        a.doc.entities[0].time.predecessors.clear();a.cad.preview_key=None;
        a.doc.entities[1].property_id=Some("mat-ss316l".into());frame(&mut a,&ctx,false);
        assert!(a.cad.preview_error.as_ref().unwrap().contains("材料"));
        a.doc.entities[1].property_id=first.property_id.clone();
        let mut far=second.clone();far.origin.x=FixedLength::from_mm(1000);
        assert!(merge(&first,&far).is_err());assert!(split(&first,0.).is_err());assert!(split(&first,100.).is_err());assert!(split(&first,f64::NAN).is_err());
        frame(&mut a,&ctx,false);let key=a.cad.preview_key.unwrap();
        assert_eq!(a.doc.entities.len(),2);
        assert_eq!(quantity(a.cad.preview.as_ref().unwrap()),dec!(0.000900000));
        capture(&mut a,"02D_merge_preview");
        a.doc.entities[1].origin.x=FixedLength::from_mm(60);
        assert!(a.confirm_model_feature(key).is_err());assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.model_features.len(),2);
        a.doc.entities[1]=second.clone();a.cad.preview_key=None;
        confirm(&mut a,&ctx);
        assert_eq!(a.doc.entities.len(),1);assert_eq!(a.doc.entities[0].id,first.id);assert_eq!(a.doc.revision,rev+1);
        let union=&a.doc.model_features[2];assert_eq!(union.predecessors.len(),2);assert_eq!(union.inputs.iter().map(|g|g.entity_id).collect::<Vec<_>>(),ids);
        assert!(a.doc.model_features.iter().all(|f|f.review_reason.is_none()));
        assert_eq!(quantity(&a.doc.entities[0]),dec!(0.000900000));
        a.model_history(false);assert_eq!(a.doc.entities.len(),2);assert_eq!(a.doc.entities[1].id,second.id);
        // Redo must not consume a now-referenced entity, nor create dangling references.
        a.doc.mates.push(eng_bim::AssemblyMate{entity_a_id:first.id,entity_a_name:first.name.clone(),entity_b_id:second.id,entity_b_name:second.name.clone(),kind:eng_bim::MateKind::Distance,distance_mm:Some(dec!(10)),suppressed:false,axis:None});
        a.model_history(true);assert_eq!(a.doc.entities.len(),2);assert!(!a.doc.model_features[2].applied);
        a.doc.mates.clear();a.model_history(true);assert_eq!(a.doc.entities.len(),1);
        assert_eq!(quantity(&a.doc.entities[0]),dec!(0.000900000));
    }
}
