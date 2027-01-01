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
    let b=super::super::inspection::editable_body(e)?;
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
// Only geometry independently supported by current spatial/export kernels is
// eligible. In particular, never infer a solid from an equipment envelope.
fn difference_source(e:&EngineeringEntity)->Res<Body>{
    if e.property_overrides.contains_key(eng_bim::BOX_GIRDER_KEY)||e.property_overrides.contains_key(eng_bim::VERTICAL_TANK_KEY)||e.is_reference_geometry()||["cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|e.property_overrides.get(*k).is_some_and(|v|v=="true")) || (!eng_constraints::is_plain_solid_box(e)&&(!e.property_overrides.contains_key(KEY)||!eng_constraints::valid_spatial_source(e))) {
        return Err("差集仅支持已核实心矩形或连续水平层体；参照、过期、专用截面或未知实体拒绝");
    }
    checked_body(e)
}
fn subtract(a:&EngineeringEntity,b:&EngineeringEntity)->Res<Vec<EngineeringEntity>>{
    if a.id==b.id||a.id.is_nil()||b.id.is_nil(){return Err("请选择两个不同实体");}
    if b.classification.is_classified()||b.property_id.is_some()||b.time!=Default::default()||!custom_properties(b).is_empty(){return Err("差集刀具必须是未赋码、未关联材料、工期或自定义业务属性的草稿");}
    let x=difference_source(a)?;let mut y=difference_source(b)?;
    if serde_json::to_vec(&[a,b]).map_err(|_|"差集输入快照无效")?.len()>16_000_000{return Err("差集输入快照过大");}
    let dz=mm(b.origin.z)-mm(a.origin.z);let delta=origin(b)-origin(a);
    if [delta.x,delta.y,dz].iter().any(|v|!v.is_finite()||v.abs()>1e7){return Err("差集相对坐标超出数值层体范围");}
    for l in &mut y.0 {l.lo+=dz;l.hi+=dz;l.area=l.area.map_coords(|q|q+delta);}
    let mut cuts:Vec<_>=x.0.iter().flat_map(|l|[l.lo,l.hi]).chain(y.0.iter().flat_map(|l|[l.lo,l.hi]).filter(|z|0.<*z&&*z<x.height())).collect();
    cuts.sort_by(f64::total_cmp);cuts.dedup_by(|a,b|(*a-*b).abs()<1e-8);
    if cuts.len()>129{return Err("差集层数超过128，需独立几何内核");}
    let mut layers=Vec::new();let mut overlap=0.;
    for w in cuts.windows(2){
        let mid=(w[0]+w[1])*0.5;
        let l=x.0.iter().find(|l|l.lo<=mid&&mid<l.hi).ok_or("差集目标存在空层")?;
        let area=if let Some(r)=y.0.iter().find(|l|l.lo<=mid&&mid<l.hi){
            overlap+=l.area.intersection(&r.area).unsigned_area()*(w[1]-w[0]);l.area.difference(&r.area)
        }else{l.area.clone()};
        // No empty layer or multiple disjoint polygons: no implicit deletion,
        // splitting or identity reassignment. Existing Split handles full slices.
        if area.0.len()!=1||!area.is_valid()||area.unsigned_area()<=1e-5{return Err("差集将完全移除或分离实体/截面；请用明确分割或修改刀具");}
        layers.push(Layer{lo:w[0],hi:w[1],area});
    }
    if overlap<=1e-3{return Err("刀具体与目标无有效体积交集");}
    let body=Body(layers);let expected=x.volume()-overlap;
    if expected<=1e-5||(body.volume()-expected).abs()>expected.max(1.)*1e-9{return Err("差集净体积守恒校验失败");}
    let mut out=a.clone();body.store(&mut out)?;
    difference_source(&out)?; // prove downstream layer topology and quantities
    let removed=eng_qto::measure_entity_exact(a).net_volume_m3-eng_qto::measure_entity_exact(&out).net_volume_m3;
    if removed<=Decimal::ZERO||removed>eng_qto::measure_entity_exact(b).net_volume_m3+dec!(0.000000001){return Err("差集净体积守恒校验失败");}
    Ok(vec![out])
}
fn intersect(a:&EngineeringEntity,b:&EngineeringEntity)->Res<Vec<EngineeringEntity>>{
    if a.id==b.id||a.id.is_nil()||b.id.is_nil(){return Err("请选择两个不同实体");}
    if b.classification.is_classified()||b.property_id.is_some()||b.time!=Default::default()||!custom_properties(b).is_empty(){
        return Err("交集第二实体必须是未赋码、无材料及业务绑定的草稿");
    }
    let verified=|e:&EngineeringEntity|difference_source(e).map_err(|why|if why.starts_with("差集仅支持"){"交集仅支持已核实心矩形或连续水平层体；参照、过期、专用截面或未知实体拒绝"}else{why});
    let x=verified(a)?;let mut y=verified(b)?;
    if serde_json::to_vec(&[a,b]).map_err(|_|"交集输入快照无效")?.len()>16_000_000{return Err("交集输入快照过大");}
    let dz=mm(b.origin.z)-mm(a.origin.z);let delta=origin(b)-origin(a);
    if [delta.x,delta.y,dz].iter().any(|v|!v.is_finite()||v.abs()>1e7){return Err("交集相对坐标超出数值层体范围");}
    for l in &mut y.0{l.lo+=dz;l.hi+=dz;l.area=l.area.map_coords(|q|q+delta);}
    let mut cuts:Vec<_>=x.0.iter().chain(y.0.iter()).flat_map(|l|[l.lo,l.hi]).collect();
    cuts.sort_by(f64::total_cmp);cuts.dedup_by(|a,b|(*a-*b).abs()<1e-8);
    if cuts.len()>257{return Err("交集层数超过当前容量");}
    let mut layers=Vec::new();let mut expected=0.;
    for w in cuts.windows(2){
        let mid=(w[0]+w[1])*0.5;
        let (Some(l),Some(r))=(x.0.iter().find(|l|l.lo<=mid&&mid<l.hi),y.0.iter().find(|l|l.lo<=mid&&mid<l.hi))else{continue;};
        let area=l.area.intersection(&r.area);
        if area.0.is_empty(){continue;}
        if area.0.len()!=1||!area.is_valid()||!area.unsigned_area().is_finite()||area.unsigned_area()<=1e-5{
            return Err("交集存在分离、无效或精度不足的截面");
        }
        expected+=area.unsigned_area()*(w[1]-w[0]);layers.push(Layer{lo:w[0],hi:w[1],area});
    }
    if expected<=1e-3||layers.is_empty(){return Err("两实体不存在有效正体积交集");}
    if layers.len()>128||layers.windows(2).any(|w|(w[0].hi-w[1].lo).abs()>1e-8||w[0].area.intersection(&w[1].area).unsigned_area()<=1e-5){
        return Err("交集分离或层数超限；不自动重组实体身份");
    }
    if x.volume()-expected<=1e-3||expected>y.volume()+y.volume().max(1.)*1e-9{return Err("交集无目标裁减或体积校验失败");}
    let base=layers[0].lo;for l in &mut layers{l.lo-=base;l.hi-=base;}
    let result=Body(layers);
    let mut out=a.clone();
    out.origin.z=FixedLength::from_nm(((mm(a.origin.z)+base)*1e6).round() as i128);
    result.store(&mut out)?;
    let checked=verified(&out)?;
    if (checked.volume()-expected).abs()>expected.max(1.)*1e-9{return Err("交集无目标裁减或体积校验失败");}
    Ok(vec![out])
}
/// Verify frozen exact inputs against the geometry digests and recompute the
/// actual intersection; stored amounts cannot substitute for the result.
pub(super) fn intersection_history_valid(f:&eng_bundle::ModelFeatureRecord)->bool{
    let Some(raw)=f.parameters.get("input_snapshots")else{return false;};
    let Ok(bytes)=serde_json::to_vec(raw)else{return false;};
    if bytes.len()>16_000_000||f.parameters.get("input_snapshots_sha256").and_then(|v|v.as_str())!=Some(eng_bundle::sha256_bytes(&bytes).as_str()){return false;}
    let Ok(items)=serde_json::from_value::<Vec<EngineeringEntity>>(raw.clone())else{return false;};
    if items.len()!=2||f.inputs.len()!=2||f.outputs.len()!=1||f.parameters.get("consumed_tool_id")!=Some(&serde_json::json!(items[1].id))||
        !items.iter().zip(&f.inputs).all(|(e,i)|feature_geometry(e)==*i){return false;}
    let Ok(out)=intersect(&items[0],&items[1])else{return false;};
    let v=eng_qto::measure_entity_exact(&out[0]).net_volume_m3;
    let removed=eng_qto::measure_entity_exact(&items[0]).net_volume_m3-v;
    f.outputs[0]==feature_geometry(&out[0])&&
        f.parameters.get("retained_volume_m3").and_then(|v|v.as_str()).and_then(|v|v.parse::<Decimal>().ok())==Some(v)&&
        f.parameters.get("removed_volume_m3").and_then(|v|v.as_str()).and_then(|v|v.parse::<Decimal>().ok())==Some(removed)
}
/// Persist both original input objects (one will leave the live project), and
/// detect tampering or invalid identity/digests when reading the ECP history.
pub(super) fn difference_history_valid(f:&eng_bundle::ModelFeatureRecord)->bool{
    let Some(raw)=f.parameters.get("input_snapshots")else{return false;};
    let Ok(bytes)=serde_json::to_vec(raw)else{return false;};
    if bytes.len()>16_000_000||f.parameters.get("input_snapshots_sha256").and_then(|v|v.as_str())!=Some(eng_bundle::sha256_bytes(&bytes).as_str()){return false;}
    let Ok(items)=serde_json::from_value::<Vec<EngineeringEntity>>(raw.clone())else{return false;};
    if !(items.len()==2&&f.inputs.len()==2&&f.outputs.len()==1&&items[0].id!=items[1].id&&f.outputs[0].entity_id==items[0].id&&f.parameters.get("consumed_tool_id")==Some(&serde_json::json!(items[1].id))&&items.iter().zip(&f.inputs).all(|(e,i)|feature_geometry(e)==*i)){return false;}
    let (Ok(before),Ok(tool),Ok(after))=(f.inputs[0].net_volume_m3.parse::<Decimal>(),f.inputs[1].net_volume_m3.parse::<Decimal>(),f.outputs[0].net_volume_m3.parse::<Decimal>())else{return false;};
    let removed=before-after;
    after>Decimal::ZERO&&removed>Decimal::ZERO&&removed<=tool+dec!(0.000000001)&&f.parameters.get("removed_volume_m3").and_then(|v|v.as_str()).and_then(|v|v.parse::<Decimal>().ok())==Some(removed)
}
impl Cad {
    pub(in crate::cad) fn body_transaction(&self,target:Option<&EngineeringEntity>,secondary:Option<&EngineeringEntity>)->Res<Vec<EngineeringEntity>> {
        let a=target.ok_or("请选择第一实体")?;
        match self.op{
            Op::Split=>if self.elevation.is_finite()&&self.elevation.abs()<=1e7{split(a,self.elevation)}else{Err("分割标高无效")},
            Op::Merge=>merge(a,secondary.ok_or("请选择第二实体")?),
            Op::Subtract=>subtract(a,secondary.ok_or("选择草稿刀具体")?),
            Op::Intersect=>intersect(a,secondary.ok_or("选择草稿刀具体")?),
            _=>Err("请选择分割或合并"),
        }
    }
}
impl EngCraftDesktopApp{
    pub(in crate::cad) fn body_transaction_preview(&self,target:Option<&EngineeringEntity>,secondary:Option<&EngineeringEntity>)->Res<Vec<EngineeringEntity>>{
        if matches!(self.cad.op,Op::Subtract|Op::Intersect)&&target.into_iter().chain(secondary).any(|e|self.doc.entities.iter().filter(|v|v.id==e.id).count()!=1){return Err(if self.cad.op==Op::Intersect{"交集输入身份重复或缺失"}else{"差集输入身份重复或缺失"});}
        if matches!(self.cad.op,Op::Merge|Op::Subtract|Op::Intersect) { if let Some(b)=secondary{
            if self.doc.activity_schedule.references_source(b.id)||self.doc.assembly_instances.layout.references_source(b.id)||self.doc.mates.iter().any(|m|m.entity_a_id==b.id||m.entity_b_id==b.id) || self.doc.entities.iter().any(|e|e.time.predecessors.contains(&b.id)){
                return Err("第二实体仍有装配配合或工期前置引用；请先明确解除或改关联");
            }
            if crate::drawing::has_live_entity_reference(&self.doc,b.id){return Err("第二实体仍有工程图关联；请先处理图纸锚点");}
            if matches!(self.cad.op,Op::Subtract|Op::Intersect)&&self.doc.model_features.iter().any(|f|f.applied&&f.inputs.iter().any(|i|i.entity_id==b.id)&&f.outputs.iter().any(|o|o.entity_id!=b.id)){
                return Err("刀具体仍是其它实体的前置来源；不可消耗");
            }
        }}
        self.cad.body_transaction(target,secondary)
    }
    pub(super) fn confirm_body_transaction(&mut self,preview:EngineeringEntity)->Result<(),String>{
        let op=self.cad.op;
        let primary=self.selected_id.ok_or("请选择实体")?;
        let i=self.doc.entities.iter().position(|v|v.id==primary).ok_or("第一实体不存在")?;
        let j=if matches!(op,Op::Merge|Op::Subtract|Op::Intersect) {Some(self.doc.entities.iter().position(|v|Some(v.id)==self.cad.model.merge_target).ok_or("第二实体不存在")?)}else{None};
        let inputs:Vec<_>=std::iter::once(i).chain(j).map(|k|self.doc.entities[k].clone()).collect();
        if matches!(op,Op::Subtract|Op::Intersect)&&self.cad.model.difference_preview_inputs.as_ref().is_none_or(|old|old.as_slice()!=inputs.as_slice()){return Err(if op==Op::Intersect{"交集输入已变化；请重新预览"}else{"差集输入已变化；请重新预览"}.into());}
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
        if matches!(op,Op::Subtract|Op::Intersect){parameters["input_snapshots"]=serde_json::to_value(&inputs).map_err(|_|"差集输入快照无效")?;let bytes=serde_json::to_vec(&parameters["input_snapshots"]).map_err(|_|"差集输入快照无效")?;if bytes.len()>16_000_000{return Err("差集输入快照过大".into());}parameters["input_snapshots_sha256"]=serde_json::json!(eng_bundle::sha256_bytes(&bytes));parameters["removed_volume_m3"]=serde_json::json!((eng_qto::measure_entity_exact(&inputs[0]).net_volume_m3-eng_qto::measure_entity_exact(&outputs[0]).net_volume_m3).to_string());}
        if op==Op::Intersect{parameters["retained_volume_m3"]=serde_json::json!(eng_qto::measure_entity_exact(&outputs[0]).net_volume_m3.to_string());}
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
        self.cad.op=Op::None;self.cad.preview=None;self.cad.preview_error=None;self.cad.preview_key=None;self.cad.model.copies.clear();self.cad.model.difference_preview_inputs=None;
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

#[test]
fn r17c_actual_solid_difference_ribbon_and_history(){
    use crate::compact_ui_tests::{full_click,capture,capture_context,click};
    fn quantity(e:&EngineeringEntity)->Decimal{eng_qto::measure_entity_exact(e).net_volume_m3}
    fn create_box(a:&mut EngCraftDesktopApp,name:&str,lo:P,hi:P,z:f64,depth:f64,target:bool){
        if a.doc.cad_sketch.is_null(){a.cad_open(Rect);}else{a.new_working_sketch();a.cad.start(Rect);}
        a.cad.place(lo).unwrap();a.cad.place(hi).unwrap();let mut d=a.cad.drawing.clone();d.z=z;a.cad.change(d).unwrap();
        click(a,"应用草图");click(a,"拉伸");a.cad.depth=depth;a.cad.elevation=z;a.cad.model.name=name.into();
        if target{a.cad.model.category=Some(EntityCategory::BimBeam);a.cad.model.material=Some("mat-steel-s355".into());}
        capture(a,if target{"R17C_zh_stock"}else{"R17C_zh_tool"});assert!(a.cad_preview().is_some());click(a,"✓ 确认特征  Enter");assert!(a.cad.op==Op::None);
    }
    let mut a=EngCraftDesktopApp::blank();create_box(&mut a,"STOCK 2000×2000×2000",p(0.,0.),p(2000.,2000.),0.,2000.,true);
    create_box(&mut a,"TOOL 1000×1000×2000",p(500.,500.),p(1500.,1500.),500.,2000.,false);
    // Explicit synthetic classification of target, not a real project BOQ.
    a.doc.entities[0].classification=TagClassification::Classified{pbs:eng_tags::PbsTag::new("EPC01",eng_tags::RibaStage::S4TechnicalDesign,"L01","Ss_30_10_30_25","STR",1,"Synthetic stock").unwrap(),cbs:eng_tags::CbsTag::new("rics-nrm-intl","CBS-02.2.1","NRM2-11.2.1","Synthetic stock","m3",None).unwrap()};
    a.selected_id=Some(a.doc.entities[0].id);a.recompute_all();
    let before=a.doc.entities.clone();let (target,tool)=(before[0].id,before[1].id);let tool_label=format!("{} · {}",before[1].name,&tool.to_string()[..8]);
    assert_eq!(quantity(&before[0]),dec!(8));assert_eq!(quantity(&before[1]),dec!(2));assert!(before[0].classification.is_classified());assert!(before[1].property_id.is_none());
    let base=a.doc.model_features.iter().map(|f|f.id).collect::<Vec<_>>();let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    full_click(&mut a,&ctx,"实体差集");assert!(a.cad.op==Op::Subtract);assert!(a.cad.preview.is_none());
    full_click(&mut a,&ctx,"选择草稿刀具体");full_click(&mut a,&ctx,&tool_label);capture_context(&mut a,&ctx,"R17C_zh_preview");assert_eq!(a.cad.model.merge_target,Some(tool));assert_eq!(quantity(a.cad_preview().unwrap()),dec!(6.5));assert_eq!(a.doc.entities,before);
    assert_eq!(a.model_scene().unwrap().len(),1);assert_eq!(a.cad_preview().unwrap().id,target);
    // Out-of-band input identity/metadata modification with same geometry must
    // not consume a tool under an earlier shown preview even at same revision.
    let key=a.cad.preview_key.unwrap();a.doc.entities[1].name.push_str(" changed");assert!(a.confirm_model_feature(key).unwrap_err().contains("输入已变化"));a.doc.entities[1].name=before[1].name.clone();
    click(&mut a,"取消  Esc");assert!(a.cad.op==Op::None);assert_eq!(a.doc.entities,before);assert_eq!(a.doc.model_features.len(),2);
    a.ui_lang=UiLang::EnUs;let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"Solid difference");full_click(&mut a,&ctx,"Select draft cutting solid");full_click(&mut a,&ctx,&tool_label);capture_context(&mut a,&ctx,"R17C_en_preview");
    assert_eq!(quantity(a.cad_preview().unwrap()),dec!(6.5));assert_eq!(a.doc.entities,before);full_click(&mut a,&ctx,"Confirm difference and consume tool");
    assert!(a.cad.op==Op::None);assert_eq!(a.doc.entities.len(),1);let result=a.doc.entities[0].clone();assert_eq!(result.id,target);assert_eq!(result.classification,before[0].classification);assert_eq!(result.property_id,before[0].property_id);assert_eq!(quantity(&result),dec!(6.5));
    let body=Body::load(&result).unwrap();assert_eq!(body.0.len(),2);assert!((body.0[0].area.unsigned_area()-4_000_000.).abs()<0.001);assert!((body.0[1].area.unsigned_area()-3_000_000.).abs()<0.001);assert_eq!(body.0[1].area.0[0].interiors().len(),1);assert_eq!((body.0[1].lo,body.0[1].hi),(500.,2000.));
    let f=a.doc.model_features.last().unwrap().clone();assert_eq!(f.operation,"subtract_bodies");assert_eq!(f.predecessors,base);assert_eq!(f.inputs.len(),2);assert_eq!(f.outputs[0].entity_id,target);assert_eq!(f.parameters["consumed_tool_id"],serde_json::json!(tool));assert_eq!(f.parameters["removed_volume_m3"].as_str().unwrap().parse::<Decimal>().unwrap(),dec!(1.5));assert!(difference_history_valid(&f));assert!(f.review_reason.is_none(),"{:?}",f.review_reason);assert!(!result.property_overrides.contains_key("cad.feature_dependency_stale"));
    a.ui_lang=UiLang::ZhCn;capture(&mut a,"R17C_zh_committed");
    let qto=eng_qto::run_qto(&a.doc.entities,&a.doc.property_library);assert_eq!(qto.total_classified_entities,1);assert!(qto.unclassified_draft_ids.is_empty());assert_eq!(qto.measurement_traces[0].physical_net_volume_m3,Some(dec!(6.5)));
    let ifc=eng_interop::export_ifc43("R17C synthetic",std::slice::from_ref(&result)).unwrap();assert_eq!(ifc.evidence.len(),1);assert_eq!(ifc.evidence[0].entity_id,target);assert!((ifc.evidence[0].net_volume_m3-dec!(6.5)).abs()<dec!(0.00000001));assert_eq!(ifc.evidence[0].solid_items,2);
    let dxf=eng_interop::export_dxf_sections(std::slice::from_ref(&result),&[]).unwrap();assert_eq!(dxf.evidence.len(),2);assert_eq!(dxf.evidence[0].area_mm2.unwrap().round_dp(3),dec!(4000000));assert_eq!(dxf.evidence[1].area_mm2.unwrap().round_dp(3),dec!(3000000));
    let boundary=eng_constraints::spatial_pair(&result,&before[1]);assert_eq!(boundary.basis,eng_constraints::SpatialBasis::BoundsOnly);assert!(boundary.detail.contains("容差"));
    let mut probe=before[1].clone();probe.id=Uuid::new_v4();probe.property_overrides.clear();probe.origin=FixedPoint3D::from_mm(600,600,600);probe.dims=ExactDimension3D::from_mm(800,800,1000);
    let cp=eng_constraints::spatial_pair(&result,&probe);assert_eq!(cp.basis,eng_constraints::SpatialBasis::LayeredPolygon);assert_eq!(cp.overlap_volume_m3,Decimal::ZERO);assert!((cp.clearance_mm-dec!(100)).abs()<dec!(0.002),"{:?}",cp);
    // Separate slender beam proves genuine geometry ineligibility, not merely
    // the cube's unsupported span-to-depth ratio.
    let mut stock=before[0].clone();stock.id=Uuid::new_v4();stock.property_overrides.clear();stock.dims=ExactDimension3D::from_mm(4000,200,200);
    let mut cutter=before[1].clone();cutter.id=Uuid::new_v4();cutter.property_overrides.clear();cutter.origin=FixedPoint3D::from_mm(1000,50,100);cutter.dims=ExactDimension3D::from_mm(1000,100,200);
    let cut_beam=subtract(&stock,&cutter).unwrap().remove(0);assert_eq!(quantity(&stock),dec!(0.16));assert_eq!(quantity(&cut_beam),dec!(0.15));
    let req=eng_sim::SimulationRequest{entity_id:stock.id,domain:eng_sim::SimulationDomain::PhysicalStructural,load_param:dec!(10),secondary_param:dec!(250),structural_load_kind:Default::default(),structural_point_kn:Decimal::ZERO,structural_screen_factor:dec!(1.5),plate:None};
    assert!(eng_sim::run_case(&stock,&a.doc.property_library,&req,eng_sim::Support::Simple,false,10).is_ok());let sim=eng_sim::run_case(&cut_beam,&a.doc.property_library,&req,eng_sim::Support::Simple,false,10).unwrap_err();assert!(sim.contains("孔洞")||sim.contains("外轮廓"),"{sim}");
    let request=eng_phase4::MaterialScreeningRequest{entity_id:stock.id,materials:vec![eng_phase4::MaterialEvidence{material_id:"mat-steel-s355".into(),physical_basis:"Synthetic".into(),price_basis:"Synthetic".into(),price_date:"2026-12-31".into(),carbon_basis:"Synthetic".into()}],depths_mm:vec![dec!(200)],valuation_currency:eng_core::Currency::USD,support:eng_sim::Support::Simple,load_kind:Default::default(),uniform_load:dec!(10),point_load_kn:Decimal::ZERO,gravity:false,deflection_denominator:dec!(250),screen_factor:dec!(1.5),engineering_basis:"Synthetic".into(),budget_cap:None,carbon_cap_kg:None,limits_basis:String::new()};
    let cfg=eng_costing::CostingConfig::default();let fx=eng_core::FxRates::default();let review=eng_phase4::run_pareto_optimization(&cut_beam,&a.doc.property_library,&cfg,&fx,&request).unwrap();assert!(!review.candidates[0].structural_passed&&!review.candidates[0].feasible);
    if let Some(dir)=std::env::var_os("ENGOS_R17C_EXPORT_DIR"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();std::fs::write(dir.join("R17C_difference.ifc"),ifc.text).unwrap();std::fs::write(dir.join("R17C_difference.dxf"),dxf.text).unwrap();std::fs::write(dir.join("R17C_feature.json"),serde_json::to_vec_pretty(&f).unwrap()).unwrap();}
    let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.doc).unwrap()).unwrap();let mut restored=EngCraftDesktopApp::blank();restored.doc=doc;restored.cad.restore(&restored.doc);restored.refresh_model_feature_reviews();assert!(restored.doc.model_features.last().unwrap().review_reason.is_none());assert_eq!(restored.doc.entities[0].id,target);assert_eq!(quantity(&restored.doc.entities[0]),dec!(6.5));
    let rec=restored.doc.model_features.last_mut().unwrap();rec.parameters["input_snapshots"][1]["id"]=serde_json::json!(Uuid::new_v4());restored.refresh_model_feature_reviews();assert!(restored.doc.model_features.last().unwrap().review_reason.is_some());assert_eq!(restored.doc.entities[0].property_overrides["cad.feature_dependency_stale"],"true");
    a.model_history(false);assert_eq!(a.doc.entities.len(),2);assert_eq!(quantity(&a.doc.entities[0]),dec!(8));assert_eq!(a.doc.entities[1].id,tool);assert!(!a.doc.model_features.last().unwrap().applied);a.model_history(true);assert_eq!(a.doc.entities.len(),1);assert_eq!(quantity(&a.doc.entities[0]),dec!(6.5));assert!(a.doc.model_features.last().unwrap().applied);
    let source_tool=a.doc.model_features[1].sketch.as_ref().unwrap().sketch_id;a.select_committed_sketch(source_tool);a.cad_open(Pick);let mut d=a.cad.drawing.clone();d.curves[0].resize(1100.);a.cad.change(d).unwrap();click(&mut a,"应用草图");assert_eq!(quantity(&a.doc.entities[0]),dec!(6.5));assert_eq!(a.doc.entities[0].property_overrides["cad.feature_dependency_stale"],"true");assert!(a.doc.model_features.last().unwrap().review_reason.is_some());
    println!("R17C target=8.0 m3 tool=2.0 m3 intersection=1.5 m3 remaining=6.5 m3; cross sections 4.0/3.0 m2; cavity probe clearance=100mm, former cutter boundary remains conservative candidate; IFC/DXF true layers; slender notched beam 0.16→0.15m3, 05/11 rejected unsupported screening; ECP/source edit and undo/redo verified");
}

#[test]
fn r17c_actual_difference_rejects_nonmaterial_or_destructive_candidates(){
    let mut a=seed::build_seed_project().entities[1].clone();a.category=EntityCategory::BimBeam;a.id=Uuid::new_v4();a.origin=FixedPoint3D::ORIGIN;a.dims=ExactDimension3D::from_mm(2000,2000,2000);a.param_bindings=Default::default();a.property_overrides.clear();a.openings.clear();a.cylinder=None;a.locked_by=None;
    let mut b=a.clone();b.id=Uuid::new_v4();b.classification=TagClassification::Draft;b.property_id=None;b.time=Default::default();b.origin=FixedPoint3D::from_mm(500,500,500);b.dims=ExactDimension3D::from_mm(1000,1000,2000);
    assert!(subtract(&a,&b).is_ok());assert!(subtract(&a,&a).is_err());
    let mut no=b.clone();no.origin=FixedPoint3D::from_mm(2000,500,500);assert!(subtract(&a,&no).unwrap_err().contains("无有效体积交集"));
    let mut tiny=b.clone();tiny.dims=ExactDimension3D{length:FixedLength::from_nm(50_000),width:FixedLength::from_nm(50_000),height:FixedLength::from_nm(50_000)};assert!(subtract(&a,&tiny).is_err());
    let mut all=b.clone();all.origin=FixedPoint3D::ORIGIN;all.dims=a.dims;assert!(subtract(&a,&all).is_err());
    let mut split=b.clone();split.origin=FixedPoint3D::from_mm(500,0,0);split.dims=ExactDimension3D::from_mm(1000,2000,2000);assert!(subtract(&a,&split).is_err());
    let mut bad=b.clone();bad.property_id=Some("mat-steel-s355".into());assert!(subtract(&a,&bad).is_err());bad=b.clone();bad.classification=a.classification.clone();assert!(subtract(&a,&bad).is_err());bad=b.clone();bad.category=EntityCategory::MepEquipment;assert!(subtract(&a,&bad).is_err());bad=b.clone();bad.property_overrides.insert("cad.source_sketch_stale".into(),"true".into());assert!(subtract(&a,&bad).is_err());
    let mut bad=b.clone();bad.locked_by=Some("reviewer".into());assert!(subtract(&a,&bad).is_err());let mut bad=b.clone();bad.time.start_day=2;assert!(subtract(&a,&bad).is_err());
    let mut app=EngCraftDesktopApp::blank();app.doc.entities=vec![a.clone(),b.clone()];app.selected_id=Some(a.id);app.switch_module(ModuleId::Features);let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::compact_ui_tests::full_click(&mut app,&ctx,"实体差集");app.cad.model.merge_target=Some(b.id);
    // Duplicate stable IDs must never select or consume an ambiguous input.
    app.doc.entities.push(b.clone());assert_eq!(app.body_transaction_preview(Some(&app.doc.entities[0]),Some(&app.doc.entities[1])).unwrap_err(),"差集输入身份重复或缺失");app.doc.entities.pop();
    // Actual app preview is refused if the tool has an incoming project reference.
    app.doc.entities[0].time.predecessors.push(b.id);crate::compact_ui_tests::capture(&mut app,"R17C_zh_referenced_tool_refused");assert!(app.cad.preview.is_none());assert!(app.cad.preview_error.as_deref().unwrap().contains("引用"));assert_eq!(app.doc.entities.len(),2);
    app.doc.entities[0].time.predecessors.clear();app.doc.entities[1].origin=FixedPoint3D::from_mm(2000,500,500);crate::compact_ui_tests::capture(&mut app,"R17C_zh_no_intersection_refused");assert!(app.cad.preview.is_none());assert!(app.cad.preview_error.as_deref().unwrap().contains("无有效体积交集"));assert_eq!(app.doc.entities.len(),2);
    crate::compact_ui_tests::click(&mut app,"取消  Esc");assert_eq!(app.doc.entities.len(),2);assert!(app.cad.op==Op::None);
}

#[test]
fn r18d_actual_solid_intersection_ribbon_consume_history_and_exchange(){
    use crate::compact_ui_tests::{full_click,capture,capture_context,click};
    fn create_box(a:&mut EngCraftDesktopApp,name:&str,lo:P,hi:P,z:f64,depth:f64,target:bool){
        if a.doc.cad_sketch.is_null(){a.cad_open(Rect);}else{a.new_working_sketch();a.cad.start(Rect);}
        a.cad.place(lo).unwrap();a.cad.place(hi).unwrap();let mut d=a.cad.drawing.clone();d.z=z;a.cad.change(d).unwrap();
        click(a,"应用草图");click(a,"拉伸");a.cad.depth=depth;a.cad.elevation=z;a.cad.model.name=name.into();
        if target{a.cad.model.category=Some(EntityCategory::BimBeam);a.cad.model.material=Some("mat-steel-s355".into());}
        capture(a,if target{"R18D_zh_primary"}else{"R18D_zh_second"});
        assert!(a.cad_preview().is_some(),"{:?}",a.cad.preview_error);click(a,"✓ 确认特征  Enter");assert!(a.cad.op==Op::None);
    }
    let mut a=EngCraftDesktopApp::blank();create_box(&mut a,"PRIMARY 2000×2000×2000",p(0.,0.),p(2000.,2000.),0.,2000.,true);
    create_box(&mut a,"SECOND 1000×1000×2000",p(500.,500.),p(1500.,1500.),500.,2000.,false);
    // Explicit synthetic classified target, not a claimed reviewed NRM2 work item.
    a.doc.entities[0].classification=TagClassification::Classified{pbs:eng_tags::PbsTag::new("EPC01",eng_tags::RibaStage::S4TechnicalDesign,"L01","Ss_30_10_30_25","STR",1,"Synthetic primary").unwrap(),cbs:eng_tags::CbsTag::new("rics-nrm-intl","CBS-LOCAL.WS11-05","NRM2-11.5","Synthetic primary","m3",None).unwrap()};
    a.selected_id=Some(a.doc.entities[0].id);a.recompute_all();
    let before=a.doc.entities.clone();let (target,tool)=(before[0].id,before[1].id);let tool_label=format!("{} · {}",before[1].name,&tool.to_string()[..8]);
    let quantity=|e:&EngineeringEntity|eng_qto::measure_entity_exact(e).net_volume_m3;
    assert_eq!(quantity(&before[0]),dec!(8));assert_eq!(quantity(&before[1]),dec!(2));
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    full_click(&mut a,&ctx,"实体交集");assert!(a.cad.op==Op::Intersect);assert!(a.cad.preview.is_none());
    full_click(&mut a,&ctx,"选择草稿刀具体");full_click(&mut a,&ctx,&tool_label);capture_context(&mut a,&ctx,"R18D_zh_preview");
    assert_eq!(quantity(a.cad_preview().unwrap()),dec!(1.5));assert_eq!(a.doc.entities,before);assert_eq!(a.model_scene().unwrap().len(),1);assert_eq!(a.cad_preview().unwrap().id,target);
    // A changed source with same geometry must invalidate consumption authorization.
    let key=a.cad.preview_key.unwrap();a.doc.entities[1].name.push_str(" changed");assert!(a.confirm_model_feature(key).unwrap_err().contains("输入已变化"));a.doc.entities[1].name=before[1].name.clone();
    click(&mut a,"取消  Esc");assert!(a.cad.op==Op::None);assert_eq!(a.doc.entities,before);
    a.ui_lang=UiLang::EnUs;let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    full_click(&mut a,&ctx,"Solid intersection");full_click(&mut a,&ctx,"Select draft cutting solid");full_click(&mut a,&ctx,&tool_label);capture_context(&mut a,&ctx,"R18D_en_preview");
    assert_eq!(quantity(a.cad_preview().unwrap()),dec!(1.5));full_click(&mut a,&ctx,"Confirm intersection and consume second draft");
    assert!(a.cad.op==Op::None);assert_eq!(a.doc.entities.len(),1);let result=a.doc.entities[0].clone();
    assert_eq!(result.id,target);assert_eq!(result.classification,before[0].classification);assert_eq!(result.property_id,before[0].property_id);
    assert_eq!(quantity(&result),dec!(1.5));assert_eq!(result.origin,FixedPoint3D::from_mm(500,500,500));assert_eq!(result.dims,ExactDimension3D::from_mm(1000,1000,1500));
    let body=Body::load(&result).unwrap();assert_eq!(body.0.len(),1);assert_eq!(body.0[0].area.unsigned_area(),1_000_000.);assert_eq!(body.0[0].hi,1500.);
    let f=a.doc.model_features.last().unwrap().clone();assert_eq!(f.operation,"intersect_bodies");assert_eq!(f.inputs.len(),2);assert_eq!(f.outputs[0].entity_id,target);
    assert_eq!(f.parameters["retained_volume_m3"].as_str().unwrap().parse::<Decimal>().unwrap(),dec!(1.5));assert_eq!(f.parameters["removed_volume_m3"].as_str().unwrap().parse::<Decimal>().unwrap(),dec!(6.5));
    assert!(intersection_history_valid(&f));assert!(f.review_reason.is_none(),"{:?}",f.review_reason);
    let qto=eng_qto::run_qto(&a.doc.entities,&a.doc.property_library);assert_eq!(qto.total_classified_entities,1);assert_eq!(qto.measurement_traces[0].physical_net_volume_m3,Some(dec!(1.5)));
    a.ui_lang=UiLang::ZhCn;capture(&mut a,"R18D_zh_committed");
    let ecp=pack_ecp_bundle(&a.doc).unwrap();let (_,doc)=unpack_ecp_bundle(&ecp).unwrap();let mut restored=EngCraftDesktopApp::blank();restored.doc=doc;restored.cad.restore(&restored.doc);restored.refresh_model_feature_reviews();
    assert!(restored.doc.model_features.last().unwrap().review_reason.is_none());assert_eq!(restored.doc.entities[0].id,target);
    restored.doc.model_features.last_mut().unwrap().parameters["retained_volume_m3"]=serde_json::json!("2");restored.refresh_model_feature_reviews();assert!(restored.doc.model_features.last().unwrap().review_reason.is_some());assert_eq!(restored.doc.entities[0].property_overrides["cad.feature_dependency_stale"],"true");
    a.export_dir=std::env::temp_dir().join(format!("engos-r18d-{}",Uuid::new_v4()));
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"导出");full_click(&mut a,&ctx,"IFC 4.3 · 当前构件");
    assert_eq!(a.manager.report.as_ref().unwrap().0,"IFC 4.3 实体导出");let ifc=a.export_dir.join("model_ifc43.ifc");assert!(ifc.exists());a.manager.report=None;
    full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"导出");full_click(&mut a,&ctx,"模型水平截面 DXF（源坐标）");
    assert_eq!(a.manager.report.as_ref().unwrap().0,"模型水平截面DXF导出");let dxf=a.export_dir.join("model_horizontal_sections.dxf");
    let raw=std::fs::read_to_string(&dxf).unwrap();let meta=raw.lines().filter_map(|s|s.strip_prefix("ENGOS_SECTION ")).map(|s|serde_json::from_str::<eng_interop::DxfSectionEvidence>(s).unwrap()).collect::<Vec<_>>();
    assert_eq!(meta.len(),3);let solids=meta.iter().filter(|m|m.area_mm2.is_some()).collect::<Vec<_>>();assert_eq!(solids.len(),1);
    assert_eq!(solids[0].area_mm2.unwrap().round_dp(3),dec!(1000000));assert_eq!(solids[0].segments,4);assert_eq!(solids[0].sample_z_mm,dec!(1250));assert_eq!(solids[0].source_id,target.to_string());
    if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let dir=std::path::PathBuf::from(dir);std::fs::copy(ifc,dir.join("R18D_common.ifc")).unwrap();std::fs::copy(dxf,dir.join("R18D_common.dxf")).unwrap();std::fs::write(dir.join("R18D_common.ecp"),ecp).unwrap();}
    std::fs::remove_dir_all(&a.export_dir).unwrap();a.manager.report=None;
    a.model_history(false);assert_eq!(a.doc.entities.len(),2);assert_eq!(quantity(&a.doc.entities[0]),dec!(8));assert_eq!(a.doc.entities[1].id,tool);a.model_history(true);assert_eq!(a.doc.entities.len(),1);assert_eq!(quantity(&a.doc.entities[0]),dec!(1.5));
    let source_tool=a.doc.model_features[1].sketch.as_ref().unwrap().sketch_id;a.select_committed_sketch(source_tool);a.cad_open(Pick);let mut d=a.cad.drawing.clone();d.curves[0].resize(1100.);a.cad.change(d).unwrap();click(&mut a,"应用草图");assert_eq!(quantity(&a.doc.entities[0]),dec!(1.5));assert_eq!(a.doc.entities[0].property_overrides["cad.feature_dependency_stale"],"true");
    println!("R18D primary8m3, draft2m3, retain1.5m3 (1000x1000x1500mm at world 500/500/500), remove6.5 from primary; true IFC/DXF and frozen input validation.");
}
#[test]
fn r18d_true_hole_intersection_rejects_bbox_and_unsupported_cases(){
    let mut a=seed::build_seed_project().entities[1].clone();a.category=EntityCategory::BimBeam;a.id=Uuid::new_v4();a.origin=FixedPoint3D::ORIGIN;a.dims=ExactDimension3D::from_mm(4000,4000,2000);a.param_bindings=Default::default();a.property_overrides.clear();a.openings.clear();a.cylinder=None;a.locked_by=None;
    let hole=box_region(1000.,1000.).map_coords(|q|q+p(1500.,1500.));
    Body(vec![Layer{lo:0.,hi:2000.,area:box_region(4000.,4000.).difference(&hole)}]).store(&mut a).unwrap();
    let mut b=a.clone();b.id=Uuid::new_v4();b.classification=TagClassification::Draft;b.property_id=None;b.time=Default::default();b.property_overrides.clear();b.origin=FixedPoint3D::from_mm(1000,1000,500);b.dims=ExactDimension3D::from_mm(2500,2500,3000);
    let q=|x:&EngineeringEntity|eng_qto::measure_entity_exact(x).net_volume_m3;
    assert_eq!(q(&a),dec!(30));assert_eq!(q(&b),dec!(18.75));
    let out=intersect(&a,&b).unwrap().remove(0);assert_eq!(q(&out),dec!(7.875));assert_eq!(out.origin,FixedPoint3D::from_mm(1000,1000,500));
    let body=Body::load(&out).unwrap();assert_eq!(body.0[0].area.0[0].interiors().len(),1);assert_eq!(body.0[0].area.unsigned_area(),5_250_000.);
    let mut edge=b.clone();edge.origin=FixedPoint3D::from_mm(4000,0,0);assert!(intersect(&a,&edge).is_err());
    let mut all=b.clone();all.origin=FixedPoint3D::ORIGIN;all.dims=ExactDimension3D::from_mm(5000,5000,3000);assert!(intersect(&a,&all).is_err());
    let mut locked=b.clone();locked.locked_by=Some("locked".into());assert!(intersect(&a,&locked).is_err());
    let mut priced=b.clone();priced.property_id=Some("mat-steel-s355".into());assert!(intersect(&a,&priced).is_err());
    let mut false_bounds=b.clone();false_bounds.dims.width=FixedLength::from_mm(0);assert!(intersect(&a,&false_bounds).is_err());
    let mut app=EngCraftDesktopApp::blank();app.doc.entities=vec![a.clone(),b.clone()];app.cad.op=Op::Intersect;app.doc.entities[0].time.predecessors.push(b.id);
    assert!(app.body_transaction_preview(Some(&app.doc.entities[0]),Some(&app.doc.entities[1])).unwrap_err().contains("工期前置"));
    if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
        let ifc=eng_interop::export_ifc43("R18D hole fixture",std::slice::from_ref(&out)).unwrap();std::fs::write(dir.join("R18D_hole.ifc"),ifc.text).unwrap();
        let dxf=eng_interop::export_dxf_sections(std::slice::from_ref(&out),&[]).unwrap();std::fs::write(dir.join("R18D_hole.dxf"),dxf.text).unwrap();}
    println!("R18D hole fixture primary30m3, second18.75m3, common7.875m3, actual5.25m2 with one inner hole ×1.5m");
}
