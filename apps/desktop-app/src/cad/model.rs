use super::*;
mod rebuild;
mod body_transaction;
mod circular_pattern;
/// Rotate an actual validated horizontal profile, normalized to local bbox minimum.
pub(super) fn rotated_instance_profile(mut e:EngineeringEntity,turns:u8)->Res<EngineeringEntity>{
    e.origin=FixedPoint3D::ORIGIN;e.locked_by=None;e.param_bindings=Default::default();
    let body=body_transaction::checked_body(&e)?;
    let mut turned=circular_pattern::rotate_world_z(&e,&body,p(0.,0.),f64::from(turns)*90.)?;
    turned.origin=FixedPoint3D::ORIGIN;Ok(turned)
}

#[derive(Default)]
pub(super) struct Model {
    pub axis: usize,
    pub angle: f64,
    pub copies: Vec<EngineeringEntity>,
    pub merge_target: Option<Uuid>,
    pub difference_preview_inputs: Option<[EngineeringEntity;2]>,
    pub midpoint: bool,
    pub merge: bool,
    pub counterbore: bool,
    pub bore_d: f64,
    pub bore_h: f64,
    pub name: String,
    pub level: String,
    pub group: String,
    pub material: Option<String>,
    pub category: Option<EntityCategory>,
    pub context: bool,
    pub(super) rebuild:Option<rebuild::RebuildDraft>,
    undo: Vec<Change>,
    redo: Vec<Change>,
}
impl Model {
    pub(super) fn new() -> Self {
        Self {
            angle: 360.,
            ..Default::default()
        }
    }
}
struct Change {
    start: usize,
    before: Vec<EngineeringEntity>,
    after: Vec<EngineeringEntity>,
    previous: Option<Uuid>,
    selected: Option<Uuid>,
    feature_id: Option<Uuid>,
    mate_change:Option<(Vec<eng_bim::AssemblyMate>,Vec<eng_bim::AssemblyMate>)>,
}
impl Op {
    pub(super) fn copies(self) -> bool {
        matches!(self, Op::Pattern | Op::CircularPattern | Op::Mirror)
    }
}
impl Op {
    fn code(self)->&'static str { match self {
        Self::None=>"none",Self::Boss=>"boss",Self::Revolve=>"revolve",Self::Sweep=>"sweep",Self::Loft=>"loft",Self::Rib=>"rib",Self::Cut=>"cut",Self::Hole=>"hole",Self::Shell=>"shell",Self::Fillet=>"fillet",Self::Chamfer=>"chamfer",Self::Draft=>"draft",Self::Pattern=>"linear_pattern",Self::CircularPattern=>"circular_pattern_z",Self::Mirror=>"mirror",Self::Split=>"split_body_horizontal",Self::Merge=>"merge_bodies",Self::Subtract=>"subtract_bodies",
    }}
    fn uses_sketch(self)->bool {matches!(self,Self::Boss|Self::Revolve|Self::Sweep|Self::Loft|Self::Rib|Self::Cut)}
}
impl Cad {
    pub(super) fn feature_preview_key(&self,target:Option<Uuid>,revision:u32)->FeaturePreviewKey {
        (self.op,target,revision,[self.size,self.depth,self.hole.x,self.hole.y,self.elevation,self.region_index.map_or(-1.,|i|i as f64),self.model.midpoint as u8 as f64,self.model.counterbore as u8 as f64,self.model.bore_d,self.model.bore_h,self.model.axis as f64,self.spacing,self.count as f64,self.model.merge as u8 as f64,self.model.angle].map(f64::to_bits),self.reverse,self.through,self.drawing.id,self.drawing.version,self.model.merge_target)
    }
    pub(super) fn validate_feature_parameters(&self)->Res<()> {
        let pos=|n:f64|n.is_finite()&&(0.01..=1e7).contains(&n);
        let coord=|n:f64|n.is_finite()&&n.abs()<=1e7;
        match self.op {
            Op::None=>return Err("请选择特征"),
            Op::Boss if !pos(self.depth)||!coord(self.elevation)=>return Err("拉伸距离须为有效正值，起始标高须在范围内"),
            Op::Revolve if !self.size.is_finite()||self.size<0.||self.size>1e7||!self.model.angle.is_finite()||!(1. ..=360.).contains(&self.model.angle)=>return Err("旋转轴距须有效，角度须在1–360°"),
            Op::Sweep if !pos(self.size)=>return Err("扫掠直径须为有效正值"),
            Op::Loft if !pos(self.depth)=>return Err("放样截面间距须为有效正值"),
            Op::Rib if !pos(self.depth)||!pos(self.size)=>return Err("筋宽与高度须为有效正值"),
            Op::Cut if !self.through&&!pos(self.depth)=>return Err("盲切深度须为有效正值"),
            Op::Hole if !pos(self.size)||!coord(self.hole.x)||!coord(self.hole.y)||(!self.through&&!pos(self.depth))||(self.model.counterbore&&(!pos(self.model.bore_d)||!pos(self.model.bore_h)))=>return Err("孔径、坐标、孔深或沉孔参数无效"),
            Op::Shell|Op::Fillet|Op::Chamfer if !pos(self.size)=>return Err("壁厚、圆角或倒角尺寸须为有效正值"),
            Op::Draft if !self.size.is_finite()||!(0.01..80.).contains(&self.size)=>return Err("拔模角须大于零且小于80°"),
            Op::Pattern if self.model.axis>2||!(2..=64).contains(&self.count)||!pos(self.spacing)=>return Err("阵列轴、数量或间距无效"),
            Op::CircularPattern if !(2..=64).contains(&self.count)||!coord(self.hole.x)||!coord(self.hole.y)||!self.model.angle.is_finite()||self.model.angle<0.01||self.model.angle*(self.count.saturating_sub(1) as f64)>=360.=>return Err("圆周阵列数量、中心或角度无效；最后一件必须小于整圈"),
            Op::Mirror if self.model.axis>2||!coord(self.elevation)=>return Err("镜像轴或平面坐标无效"),
            _=>{}
        }
        Ok(())
    }
    fn feature_parameters(&self)->serde_json::Value {
        use serde_json::json;
        let axis=["X","Y","Z"].get(self.model.axis).copied().unwrap_or("invalid");
        match self.op {
            Op::Boss=>json!({"depth_mm":self.depth,"elevation_mm":self.elevation,"midpoint":self.model.midpoint,"reverse":self.reverse&&!self.model.midpoint,"merge":self.model.merge,"region_index":self.region_index}),
            Op::Cut=>json!({"through":self.through,"depth_mm":if self.through {None}else{Some(self.depth)},"from_bottom":self.reverse,"region_index":self.region_index,"projection":"world_Z_to_target_face"}),
            Op::Hole=>json!({"diameter_mm":self.size,"center_local_mm":[self.hole.x,self.hole.y],"through":self.through,"depth_mm":if self.through{None}else{Some(self.depth)},"from_bottom":self.reverse,"counterbore":self.model.counterbore,"counterbore_diameter_mm":if self.model.counterbore{Some(self.model.bore_d)}else{None},"counterbore_depth_mm":if self.model.counterbore{Some(self.model.bore_h)}else{None}}),
            Op::Revolve=>json!({"axis_offset_mm":self.size,"angle_deg":self.model.angle,"reverse":self.reverse}),
            Op::Sweep=>json!({"diameter_mm":self.size}),
            Op::Loft=>json!({"section_spacing_mm":self.depth,"reverse_sections":self.reverse}),
            Op::Rib=>json!({"width_mm":self.size,"height_mm":self.depth}),
            Op::Shell=>json!({"wall_thickness_mm":self.size,"open_bottom":self.reverse}),
            Op::Fillet=>json!({"radius_mm":self.size}),
            Op::Chamfer=>json!({"distance_mm":self.size}),
            Op::Draft=>json!({"angle_deg":self.size,"outward":self.reverse}),
            Op::Pattern=>json!({"axis":axis,"spacing_mm":self.spacing,"count_including_source":self.count,"reverse":self.reverse}),
            Op::CircularPattern=>json!({"axis":"world_Z","center_xy_mm":[self.hole.x,self.hole.y],"step_angle_deg":self.model.angle,"count_including_source":self.count,"clockwise":self.reverse,"require_non_interfering_members":true}),
            Op::Mirror=>json!({"normal_axis":axis,"plane_coordinate_mm":self.elevation}),
            Op::Split=>json!({"world_z_mm":self.elevation,"retain_lower_id":true}),
            Op::Merge=>json!({"secondary_entity_id":self.model.merge_target,"retain_primary_id":true,"union":"layered_boolean"}),
            Op::Subtract=>json!({"consumed_tool_id":self.model.merge_target,"retain_primary_id":true,"difference":"horizontal_layer_boolean"}),
            Op::None=>serde_json::Value::Null,
        }
    }
}
fn feature_geometry(e:&EngineeringEntity)->eng_bundle::ModelFeatureGeometry {
    eng_bundle::ModelFeatureGeometry {
        entity_id:e.id,geometry_sha256:eng_bundle::model_geometry_sha256(e),
        origin_mm:[e.origin.x,e.origin.y,e.origin.z].map(|v|v.to_decimal_mm().to_string()),
        dimensions_mm:[e.dims.length,e.dims.width,e.dims.height].map(|v|v.to_decimal_mm().to_string()),
        net_volume_m3:eng_qto::measure_entity_exact(e).net_volume_m3.to_string(),
    }
}
fn same_model_history_geometry(a:&EngineeringEntity,b:&EngineeringEntity)->bool {
    let mut a=a.clone();let mut b=b.clone();
    for key in ["cad.source_sketch_stale","cad.feature_dependency_stale"] {a.property_overrides.remove(key);b.property_overrides.remove(key);}
    a==b
}
impl Body {
    fn flip_z(&mut self) {
        let height = self.height();
        self.0.reverse();
        for l in &mut self.0 {
            (l.lo, l.hi) = (height - l.hi, height - l.lo);
        }
    }
    pub(super) fn directed_cut(&self, tool: &Region, depth: f64, bottom: bool) -> Res<Self> {
        if !bottom {
            return self.cut(tool, depth);
        }
        let mut b = self.clone();
        b.flip_z();
        let mut result = b.cut(tool, depth)?;
        result.flip_z();
        Ok(result)
    }
}
impl Cad {
    pub(super) fn copies(&self, source: Option<&EngineeringEntity>) -> Res<Vec<EngineeringEntity>> {
        self.validate_feature_parameters()?;
        let src = source.ok_or("请选择要复制的构件")?;
        if src.is_reference_geometry(){return Err("参照几何不得生成实体阵列或镜像");}
        if self.op==Op::CircularPattern{return self.circular_copies(src);}
        if src.param_bindings!=Default::default(){return Err("构件有外部几何参数绑定，暂不支持阵列/镜像");}
        let axis = self.model.axis;
        let mirror = self.op == Op::Mirror;
        let n = if mirror { 2 } else { self.count };
        if !(2..=64).contains(&n) || (!mirror && self.spacing < 0.01) {
            return Err("检查数量和间距");
        }
        if mirror
            && (!src.openings.is_empty() || src.property_overrides.contains_key(exchange::MESH))
        {
            return Err("带原生洞口或参照网格的构件暂不支持镜像");
        }
        let size = [src.dims.length, src.dims.width, src.dims.height][axis];
        let mut result = Vec::new();
        for i in 1..n {
            let mut item = src.clone();
            item.id = Uuid::new_v4();
            item.locked_by = None;
            item.classification=TagClassification::Draft;
            item.name = format!("{} · {} {}", src.name, self.op.title(), i + 1);
            let coord = match axis {
                0 => &mut item.origin.x,
                1 => &mut item.origin.y,
                _ => &mut item.origin.z,
            };
            let offset = if mirror {
                2. * self.elevation - 2. * mm(*coord) - mm(size)
            } else {
                self.spacing * i as f64 * if self.reverse { -1. } else { 1. }
            };
            if !offset.is_finite() || offset.abs() > 1e10 {
                return Err("偏移量超出支持范围");
            }
            *coord = FixedLength::from_nm(coord.as_nm() + (offset * 1e6).round() as i128);
            if mirror && item.property_overrides.contains_key(KEY) {
                let mut body = Body::load(&item)?;
                if axis == 2 {
                    body.flip_z();
                } else {
                    for layer in &mut body.0 {
                        layer.area = layer.area.map_coords(|q| {
                            if axis == 0 {
                                p(mm(size) - q.x, q.y)
                            } else {
                                p(q.x, mm(size) - q.y)
                            }
                        });
                    }
                }
                body.store(&mut item)?;
            }
            result.push(item);
        }
        Ok(result)
    }
    pub(super) fn copy_controls(&mut self, ui: &mut Ui) {
        if self.op==Op::CircularPattern {
            ui.label(crate::localize::tr(ui.ctx(),"旋转轴：世界 Z"));
            number(ui,"中心 X mm",&mut self.hole.x,-1e7);
            number(ui,"中心 Y mm",&mut self.hole.y,-1e7);
            number(ui,"步进角 °",&mut self.model.angle,0.01);
            ui.add(egui::Slider::new(&mut self.count,2..=64).text(crate::localize::tr(ui.ctx(),"总数（含原件）")));
            ui.checkbox(&mut self.reverse,crate::localize::tr(ui.ctx(),"顺时针"));
            ui.small(crate::localize::tr(ui.ctx(),"实际旋转水平实体；保留原件，新副本独立赋码。"));
            return;
        }
        ui.horizontal(|ui| {
            ui.label(crate::localize::tr(ui.ctx(),if self.op == Op::Pattern {
                "方向"
            } else {
                "法向"
            }));
            for (i, key) in ["X", "Y", "Z"].iter().enumerate() {
                ui.selectable_value(&mut self.model.axis, i, *key);
            }
        });
        if self.op == Op::Pattern {
            number(ui, "中心间距 mm", &mut self.spacing, 0.01);
            ui.add(egui::Slider::new(&mut self.count, 2..=64).text(crate::localize::tr(ui.ctx(),"总数（含原件）")));
            ui.checkbox(&mut self.reverse, crate::localize::tr(ui.ctx(),"反向"));
        } else {
            number(ui, "镜像平面坐标 mm", &mut self.elevation, -1e7);
        }
        ui.small(crate::localize::tr(ui.ctx(),"保留材料、楼层、专业类别、工期和自定义属性；新独立构件待PBS/CBS赋码。"));
    }
}
impl EngCraftDesktopApp {
    pub(super) fn bim_controls(&mut self, ui: &mut Ui) {
        let m = &mut self.cad.model;
        ui.collapsing(crate::localize::tr(ui.ctx(),"BIM · 名称、楼层、分组、材料"), |ui| {
            for (label, v) in [
                ("名称", &mut m.name),
                ("楼层", &mut m.level),
                ("分组", &mut m.group),
            ] {
                ui.horizontal(|ui| {
                    ui.label(crate::localize::tr(ui.ctx(),label));
                    ui.add(egui::TextEdit::singleline(v).desired_width(145.));
                });
            }
            let kinds = [
                (EntityCategory::SketchExtrusion, "常规模型"),
                (EntityCategory::BimWall, "墙"),
                (EntityCategory::BimSlab, "板"),
                (EntityCategory::BimBeam, "梁"),
                (EntityCategory::BimColumn, "柱"),
                (EntityCategory::BimCurtainWall, "幕墙"),
                (EntityCategory::MepEquipment, "设备"),
                (EntityCategory::MepDuct, "风管"),
                (EntityCategory::MepPipe, "管道"),
            ];
            egui::ComboBox::from_id_salt("bim-kind")
                .selected_text(
                    kinds
                        .iter()
                        .find(|k| Some(k.0) == m.category)
                        .map_or("常规模型", |k| k.1),
                )
                .show_ui(ui, |ui| {
                    for (kind, label) in kinds {
                        ui.selectable_value(&mut m.category, Some(kind), label);
                    }
                });
            let lib = &self.doc.property_library;
            egui::ComboBox::from_id_salt("bim-material")
                .selected_text(
                    m.material
                        .as_ref()
                        .and_then(|id| lib.get(id))
                        .map_or("未绑定材料", |p| p.name.as_str()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut m.material, None, crate::localize::tr(ui.ctx(),"未绑定材料"));
                    for (id, mat) in &lib.profiles {
                        ui.selectable_value(&mut m.material, Some(id.clone()), &mat.name);
                    }
                });
            ui.small(crate::localize::tr(ui.ctx(),"构件保留草稿状态，在属性模块完成 PBS / CBS 赋码后计价。"));
        });
    }
    pub(crate) fn model_scene(&self) -> Option<Vec<EngineeringEntity>> {
        if let Some(scene)=self.ve_scene(){return Some(scene);}
        let e = self.cad_preview()?;
        let mut items = if self.cad.model.context {
            self.doc
                .entities
                .iter()
                .filter(|v| v.id != e.id && !(matches!(self.cad.op,Op::Merge|Op::Subtract) && Some(v.id)==self.cad.model.merge_target) && !self.hidden_ids.contains(&v.id))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        if self.cad.op.copies() && !self.cad.model.context {
            if let Some(src) = self
                .doc
                .entities
                .iter()
                .find(|x| Some(x.id) == self.selected_id)
            {
                items.push(src.clone());
            }
        }
        items.push(e.clone());
        items.extend(self.cad.model.copies.iter().cloned());
        Some(items)
    }
    pub(super) fn confirm_model_feature(&mut self, key:FeaturePreviewKey)->Result<(),String> {
        if self.cad.preview_key!=Some(key)||key!=self.cad.feature_preview_key(self.selected_id,self.doc.revision) {
            return Err(self.cad.preview_error.clone().unwrap_or_else(||"预览无效或输入已变，请重新预览".into()));
        }
        self.cad.validate_feature_parameters().map_err(str::to_string)?;
        if self.sketch_has_draft()||self.pending_sketch_edit(){return Err("草图有未应用修改".into());}
        let preview=self.cad.preview.clone().ok_or_else(||self.cad.preview_error.clone().unwrap_or_else(||"没有可提交的有效预览".into()))?;
        let op=self.cad.op;let adds=self.cad.adds_body();let copies=op.copies();
        if matches!(op,Op::Split|Op::Merge|Op::Subtract){return self.confirm_body_transaction(preview);}
        let mut outputs=vec![preview]; if copies {outputs.extend(self.cad.model.copies.iter().cloned());}
        let previous=self.selected_id;
        let target=if adds {None}else{Some(self.doc.entities.iter().find(|e|Some(e.id)==previous).ok_or("请选择有效目标构件")?.clone())};
        if op==Op::CircularPattern {
            let expected=self.cad.circular_copies(target.as_ref().ok_or("请选择有效目标构件")?).map_err(str::to_string)?;
            if expected.len()!=outputs.len()||expected.iter().zip(&outputs).any(|(a,b)|{
                let mut a=a.clone();a.id=b.id;a!=*b
            }){return Err("圆周阵列来源或预览已变；请重新预览".into());}
        }
        let mut predecessors=Vec::new();
        if let Some(t)=&target {
            if !copies && (outputs.len()!=1||outputs[0].id!=t.id){return Err("预览目标身份已变化，禁止覆盖".into());}
            if let Some(raw)=t.property_overrides.get("cad.latest_feature_id") {
                let id=Uuid::parse_str(raw).map_err(|_|"目标特征ID无效")?;
                let record=self.doc.model_features.iter().find(|f|f.id==id&&f.applied&&f.outputs.iter().any(|o|o.entity_id==t.id)).ok_or("目标特征历史缺失或不匹配，禁止误绑定")?;
                let expected=record.outputs.iter().find(|o|o.entity_id==t.id).unwrap();
                if expected.geometry_sha256!=eng_bundle::model_geometry_sha256(t){return Err("目标几何已在特征记录之外变更；请先复核，禁止错误建立依赖".into());}
                predecessors.push(record.id);
            }
        }
        if adds||copies {
            let mut ids=std::collections::HashSet::new();
            if outputs.iter().any(|e|!ids.insert(e.id)||self.doc.entities.iter().any(|v|v.id==e.id)){return Err("新增实体ID冲突，禁止重复提交".into());}
        }
        let sketch=if op.uses_sketch() {
            if self.doc.cad_sketch.is_null() || self.cad.needs_id_migration || self.doc.cad_sketch.get("id").and_then(|v|v.as_str())!=Some(self.cad.drawing.id.to_string().as_str()) || self.doc.cad_sketch.get("version").and_then(|v|v.as_u64())!=Some(self.cad.drawing.version) {
                return Err("特征必须使用已应用的草图及其确切版本".into());
            }
            Some(eng_bundle::ModelSketchSource{sketch_id:self.cad.drawing.id,version:self.cad.drawing.version,snapshot:self.doc.cad_sketch.clone()})
        }else{None};
        if adds && outputs.iter().any(|e|e.name.trim().is_empty()||e.storey.trim().is_empty()||e.assembly_group.trim().is_empty()){return Err("构件名称、楼层和分组不能为空".into());}
        let revision=self.doc.revision.checked_add(1).ok_or("工程修订已达上限")?;
        let id=Uuid::new_v4();
        for entity in &mut outputs {
            entity.property_overrides.insert("cad.latest_feature_id".into(),id.to_string());
            entity.property_overrides.remove("cad.feature_dependency_stale");
        }
        let mut parameters=self.cad.feature_parameters();
        parameters["output_bim"]=serde_json::Value::Array(outputs.iter().map(|e|serde_json::json!({"entity_id":e.id,"name":e.name,"storey":e.storey,"group":e.assembly_group,"category":e.category,"material_id":e.property_id,"classification":e.classification})).collect());
        let predecessor_versions=predecessors.iter().filter_map(|id|self.doc.model_features.iter().find(|f|f.id==*id).map(|f|eng_bundle::ModelFeatureVersionRef{id:*id,version:f.version})).collect();
        let record=eng_bundle::ModelFeatureRecord{
            id,version:1,prior_versions:Vec::new(),replay_audit:None,operation:op.code().into(),title:op.title().into(),geometry_engine:"Engos horizontal layered polygons v1 (sampled curves)".into(),
            parameters,sketch,predecessors,predecessor_versions,inputs:target.iter().map(feature_geometry).collect(),outputs:outputs.iter().map(feature_geometry).collect(),
            committed_revision:revision,committed_at:Utc::now(),applied:true,review_reason:None,
        };
        let selected=outputs[0].id;
        let (start,before)=if adds||copies {
            let start=self.doc.entities.len();self.doc.entities.extend(outputs);(start,vec![])
        }else{
            let Some(i)=self.doc.entities.iter().position(|v|v.id==selected)else{return Err("目标实体不存在".into());};
            (i,vec![std::mem::replace(&mut self.doc.entities[i],outputs.remove(0))])
        };
        self.doc.model_features.push(record);
        self.selected_id=Some(selected);self.hidden_ids.remove(&selected);
        self.remember_model_record(start,before,previous,Some(id));
        self.cad.op=Op::None;self.cad.preview=None;self.cad.preview_error=None;self.cad.preview_key=None;self.cad.model.copies.clear();
        self.left_tab=LeftTab::FeaturePbs;self.recompute_all();self.vp.fit_next=true;
        self.notify(format!("已完成{} · 特征 {}",op.title(),id),false);
        Ok(())
    }
    pub(crate) fn refresh_model_feature_reviews(&mut self) {
        use std::collections::{HashMap,HashSet};
        let versions:HashMap<Uuid,u64>=std::iter::once(&self.doc.cad_sketch).chain(self.doc.cad_sketch_archive.iter()).filter_map(|v|Some((Uuid::parse_str(v.get("id")?.as_str()?).ok()?,v.get("version")?.as_u64()?))).collect();
        let mut latest=HashMap::new();let mut consumed=HashMap::new();let mut unique=HashSet::new();let mut duplicate=HashSet::new();
        for f in &self.doc.model_features {
            if !unique.insert(f.id){duplicate.insert(f.id);}
            if f.applied {
                if matches!(f.operation.as_str(),"merge_bodies"|"subtract_bodies") {for i in &f.inputs{if !f.outputs.iter().any(|o|o.entity_id==i.entity_id){latest.remove(&i.entity_id);consumed.insert(i.entity_id,f.id);}}}
                for o in &f.outputs{latest.insert(o.entity_id,f.id);consumed.remove(&o.entity_id);}
            }
        }
        // Only recorded outputs need a geometry digest; ordinary large projects
        // without feature history pay no per-entity serialization cost.
        let circular_sources:HashSet<_>=self.doc.model_features.iter().filter(|f|f.applied&&f.operation=="circular_pattern_z").flat_map(|f|f.inputs.iter().map(|i|i.entity_id)).collect();
        let current:HashMap<_,_>=self.doc.entities.iter().filter(|e|latest.contains_key(&e.id)||circular_sources.contains(&e.id)).map(|e|(e.id,(eng_bundle::model_geometry_sha256(e),e.property_overrides.get("cad.latest_feature_id").cloned()))).collect();
        let mut prior:HashMap<Uuid,(bool,Option<String>,Vec<eng_bundle::ModelFeatureGeometry>,u64)>=HashMap::new();
        for f in &mut self.doc.model_features {
            let mut reason=if duplicate.contains(&f.id){Some("特征ID重复，历史不可信".into())}else{None};
            if reason.is_none(){if let Some(sk)=&f.sketch {
                if versions.get(&sk.sketch_id)!=Some(&sk.version){reason=Some(format!("来源草图 {} v{} 已变更或缺失",sk.sketch_id,sk.version));}
            }}
            if reason.is_none(){for id in &f.predecessors {
                match prior.get(id){
                    None=>{reason=Some(format!("前置特征 {id} 缺失或顺序无效"));break;}
                    Some((active,issue,outputs,version))=>{
                        if !f.predecessor_versions.is_empty()&&!f.predecessor_versions.iter().any(|r|r.id==*id&&r.version==*version){reason=Some(format!("前置特征 {id} 版本不匹配"));break;}
                        if f.applied&&!*active{reason=Some(format!("前置特征 {id} 已撤销"));break;}
                        if issue.is_some(){reason=Some(format!("前置特征 {id} 待复核"));break;}
                        if !f.inputs.iter().any(|i|outputs.iter().any(|o|o.entity_id==i.entity_id&&o.geometry_sha256==i.geometry_sha256)){reason=Some(format!("输入几何与前置特征 {id} 输出不一致"));break;}
                    }
                }
            }}
            if f.applied&&reason.is_none()&&f.operation=="circular_pattern_z"&&f.inputs.iter().any(|i|current.get(&i.entity_id).is_none_or(|(digest,_)|digest!=&i.geometry_sha256)){reason=Some("圆周阵列原件几何已变化或缺失；副本须重新复核".into());}
            if f.applied&&reason.is_none()&&matches!(f.operation.as_str(),"merge_bodies"|"subtract_bodies")&&self.doc.entities.iter().any(|e|consumed.get(&e.id)==Some(&f.id)){reason=Some(if f.operation=="merge_bodies"{"已消耗的合并输入被重新引入"}else{"已消耗的实体输入被重新引入"}.into());}
            if f.applied&&reason.is_none()&&f.operation=="subtract_bodies"&&!body_transaction::difference_history_valid(f){reason=Some("实体差集历史输入快照缺失或不一致".into());}
            if f.applied&&reason.is_none(){for o in &f.outputs{
                if latest.get(&o.entity_id)!=Some(&f.id){continue;}
                match current.get(&o.entity_id){
                    Some((digest,link)) if digest==&o.geometry_sha256&&link.as_deref()==Some(f.id.to_string().as_str())=>{},
                    Some(_)=>{reason=Some(format!("输出实体 {} 在特征记录之外变化",o.entity_id));break;},
                    None=>{reason=Some(format!("输出实体 {} 缺失",o.entity_id));break;},
                }
            }}
            f.review_reason=reason.clone();prior.insert(f.id,(f.applied,reason,f.outputs.clone(),f.version));
        }
        for e in &mut self.doc.entities {
            if let Some(raw)=e.property_overrides.get("cad.source_sketch_id") {
                if let (Ok(id),Some(version))=(Uuid::parse_str(raw),e.property_overrides.get("cad.source_sketch_version").and_then(|v|v.parse::<u64>().ok())){
                    e.property_overrides.insert("cad.source_sketch_stale".into(),(versions.get(&id)!=Some(&version)).to_string());
                }
            }
            let link=e.property_overrides.get("cad.latest_feature_id");
            let stale=if let Some(id)=latest.get(&e.id) {
                prior.get(id).is_none_or(|(active,reason,_,_)|!*active||reason.is_some())||link.is_none_or(|raw|Uuid::parse_str(raw).ok()!=Some(*id))
            }else{link.is_some()};
            if stale{e.property_overrides.insert("cad.feature_dependency_stale".into(),"true".into());}
            else{e.property_overrides.remove("cad.feature_dependency_stale");}
        }
    }
    fn locate_feature_source(&mut self,feature:Uuid){
        if !self.can_leave_cad(){return;}
        let source=self.doc.model_features.iter().find(|f|f.id==feature).and_then(|f|f.sketch.clone());
        let Some(source)=source else{self.notify("该特征没有独立来源草图",true);return;};
        if self.cad.drawing.id!=source.sketch_id{self.select_committed_sketch(source.sketch_id);}
        if self.cad.drawing.id!=source.sketch_id||self.doc.cad_sketch.is_null(){self.notify("来源草图不存在，不会替换为其他草图",true);return;}
        self.cad_open(Pick);
        self.notify(format!("当前草图 v{}；历史特征使用 v{}，不自动覆盖历史几何",self.cad.drawing.version,source.version),self.cad.drawing.version!=source.version);
    }
    pub(crate) fn model_feature_history_ui(&mut self,ui:&mut Ui,entity:Option<Uuid>) {
        let rows:Vec<_>=self.doc.model_features.iter().filter(|r|entity.is_none_or(|id|r.outputs.iter().any(|o|o.entity_id==id)||r.inputs.iter().any(|v|v.entity_id==id))).cloned().collect();
        ui.label(crate::localize::tr_message(ui.ctx(),format!("{} 项持久特征记录；历史未自动重建",rows.len())));
        if rows.is_empty(){ui.small(crate::localize::tr(ui.ctx(),"没有已记录特征；旧构件不伪造历史"));}
        egui::ScrollArea::vertical().max_height(380.).show(ui,|ui|{
            for f in rows.iter().rev(){
                ui.collapsing(format!("{} · v{} · R{} · {}",crate::localize::tr(ui.ctx(),&f.title),f.version,f.committed_revision,crate::localize::tr(ui.ctx(),if !f.applied{"已撤销"}else if f.review_reason.is_some(){"待复核"}else{"已提交"})),|ui|{
                    ui.small(format!("ID: {} · {}",f.id,f.geometry_engine));
                    if let Some(a)=&f.replay_audit{ui.small(crate::localize::tr_message(ui.ctx(),format!("版本操作 {} · 触发特征 {} · 历史源版本 {:?}",a.action,a.trigger_feature_id,a.restored_from_version)));}
                    if f.applied&&matches!(f.operation.as_str(),"boss"|"cut"|"hole")&&crate::icons::action_button(ui,crate::icons::SwIcon::RebuildTrafficLight,"编辑参数 / 重建特征链",true,false).clicked(){self.start_model_rebuild(f.id);ui.close_menu();}
                    if !f.prior_versions.is_empty(){ui.collapsing(crate::localize::tr(ui.ctx(),"历史版本（保留，受控还原）"),|ui|for v in &f.prior_versions{ui.label(crate::localize::tr_message(ui.ctx(),format!("v{} · 工程R{} · 净量 {} m³",v.version,v.committed_revision,v.outputs.first().map(|o|o.net_volume_m3.as_str()).unwrap_or("—"))));if let Some(source)=&v.sketch{ui.small(crate::localize::tr_message(ui.ctx(),format!("来源 {} v{}",source.sketch_id,source.version)));}if let Some(a)=&v.replay_audit{ui.small(crate::localize::tr_message(ui.ctx(),format!("版本操作 {} · 历史源 {:?}",a.action,a.restored_from_version)));}ui.small(v.parameters.to_string());if f.applied&&matches!(f.operation.as_str(),"boss"|"cut"|"hole")&&crate::icons::action_button_target(ui,SwIcon::Reopen,"预览还原",&format!("v{}",v.version),&crate::localize::tr_message(ui.ctx(),format!("预览还原 v{}",v.version)),true,false).clicked(){self.start_historical_restore(f.id,v.version);ui.close_menu();}});}
                    if let Some(ref r)=f.review_reason{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),r));}
                    if let Some(ref sk)=f.sketch{ui.label(crate::localize::tr_message(ui.ctx(),format!("来源草图 {} / v{}",sk.sketch_id,sk.version)));if crate::icons::action_button(ui,crate::icons::SwIcon::SearchGlass,"定位此特征来源草图",true,false).clicked(){self.locate_feature_source(f.id);}}
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("前置特征：{}",f.predecessors.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "))));
                    if let Some(params)=f.parameters.as_object(){for(k,v)in params{if f.operation=="subtract_bodies"&&k=="input_snapshots"{ui.small(crate::localize::tr(ui.ctx(),"两个输入完整快照保存在ECP，不展开大型层体数据。"));for i in &f.inputs{ui.small(format!("{} · {} m³ · SHA256 {}",i.entity_id,i.net_volume_m3,i.geometry_sha256));}}else{ui.small(format!("{k}: {v}"));}}}
                    for o in &f.outputs{ui.small(crate::localize::tr_message(ui.ctx(),format!("输出 {} · 体积 {} m³",o.entity_id,o.net_volume_m3)));}
                });
            }
        });
    }
    pub(crate) fn remember_model(
        &mut self,
        start: usize,
        before: Vec<EngineeringEntity>,
        previous: Option<Uuid>,
    ) {
        self.remember_model_record(start,before,previous,None);
    }
    pub(crate) fn remember_model_and_mates(&mut self,start:usize,before:Vec<EngineeringEntity>,previous:Option<Uuid>,mates_before:Vec<eng_bim::AssemblyMate>){
        self.remember_model_record(start,before,previous,None);
        if let Some(c)=self.cad.model.undo.last_mut(){c.mate_change=Some((mates_before,self.doc.mates.clone()));}
    }
    fn remember_model_record(&mut self,start:usize,before:Vec<EngineeringEntity>,previous:Option<Uuid>,feature_id:Option<Uuid>) {
        let end = if before.is_empty() {
            self.doc.entities.len()
        } else {
            start + before.len()
        };
        if end <= start {
            return;
        }
        let m = &mut self.cad.model;
        m.undo.push(Change {
            start,
            before,
            after: self.doc.entities[start..end].to_vec(),
            previous,
            selected: self.selected_id,
            feature_id,mate_change:None,
        });
        if m.undo.len() > 20 {
            m.undo.remove(0);
        }
        m.redo.clear();
        self.invalidate_model_reports();
    }
    pub(crate) fn pick_model_target(&mut self, id: Uuid) {
        if self.cad.adds_body() {
            return;
        }
        if let Some(e) = self.doc.entities.iter().find(|e| e.id == id) {
            self.selected_id = Some(id);
            self.cad.hole = p(mm(e.dims.length) / 2., mm(e.dims.width) / 2.);
            self.cad.preview_key = None;
            self.left_tab = LeftTab::PropertyMgr;
            self.left_pane_visible = true;
        }
    }
    fn invalidate_model_reports(&mut self) {
        self.sim_result = None;
        self.pareto_report = None;
        self.vo_report = None;
        // Preserve any shared proposal; its bound source is now stale and
        // it must be cancelled or explicitly replaced, not silently discarded.
    }
    pub(super) fn model_history(&mut self, redo: bool) {
        if self.proposal_has_pending(){self.notify("请先确认或取消候选，再撤销或重做",true);return;}
        if !self.can_leave_cad() { return; }
        let m = &mut self.cad.model;
        let (from, to) = if redo {
            (&mut m.redo, &mut m.undo)
        } else {
            (&mut m.undo, &mut m.redo)
        };
        let Some(change) = from.last() else {
            self.notify("没有可用的特征记录", true);
            return;
        };
        let (expected, replace, sel) = if redo {
            (&change.before, &change.after, change.selected)
        } else {
            (&change.after, &change.before, change.previous)
        };
        let range = change.start..change.start + expected.len();
        if let Some((before,after))=&change.mate_change{
            let expected_mates=if redo{before}else{after};
            if &self.doc.mates!=expected_mates||expected.iter().any(|e|e.locked_by.is_some())||expected_mates.iter().chain(if redo{after}else{before}).filter(|m|m.axis.is_some()).any(|m|self.doc.entities.iter().any(|e|(e.id==m.entity_a_id||e.id==m.entity_b_id)&&e.locked_by.is_some())){
                self.notify("配合或锁定状态已变化，禁止覆盖后续装配修改",true);return;
            }
        }
        if self.doc.entities.get(range.clone()).is_none_or(|current|current.len()!=expected.len()||current.iter().zip(expected).any(|(a,b)|!same_model_history_geometry(a,b)))
            || (expected.is_empty()
                && (change.start != self.doc.entities.len()
                    || replace
                        .iter()
                        .any(|e| self.doc.entities.iter().any(|v| v.id == e.id))))
        {
            self.notify("构件已经变更，无法覆盖后续修改", true);
            return;
        }
        let removed:Vec<_>=expected.iter().filter(|e|!replace.iter().any(|r|r.id==e.id)).map(|e|e.id).collect();
        if replace.iter().any(|r|self.doc.entities.iter().enumerate().any(|(i,e)|!range.contains(&i)&&e.id==r.id))
            || removed.iter().any(|id|self.doc.activity_schedule.references_source(*id)||self.doc.assembly_instances.layout.references_source(*id)||self.doc.mates.iter().any(|m|m.entity_a_id==*id||m.entity_b_id==*id)
                ||self.doc.entities.iter().enumerate().any(|(i,e)|!range.contains(&i)&&e.time.predecessors.contains(id))
                ||crate::drawing::has_live_entity_reference(&self.doc,*id)) {
            self.notify("撤销/重做将造成重复ID或断开装配、工期、图纸引用，未修改",true);
            return;
        }
        if let Some(id)=change.feature_id {
            let Some(feature)=self.doc.model_features.iter_mut().find(|f|f.id==id&&f.applied!=redo)else{self.notify("特征历史状态不一致，撤销/重做被拒绝",true);return;};
            feature.applied=redo;
        }
        let mates_changed=change.mate_change.is_some();
        self.doc.entities.splice(range, replace.iter().cloned());
        if let Some((before,after))=&change.mate_change{self.doc.mates=if redo{after.clone()}else{before.clone()};}
        self.selected_id = sel.filter(|id| self.doc.entities.iter().any(|e| e.id == *id));
        to.push(from.pop().unwrap());
        self.cad_leave();
        self.invalidate_model_reports();
        if mates_changed{self.invalidate_assembly_review();}
        self.recompute_all();
        self.vp.fit_next = true;
        self.left_tab = LeftTab::FeaturePbs;
    }
}

impl Cad {
    pub(super) fn adds_body(&self) -> bool {
        self.op.new_body() && !(self.op == Op::Boss && self.model.merge)
    }
}
impl Body {
    // Split at both sets of Z boundaries. Shared caps join only with nonzero contact area.
    pub(super) fn fuse(&self, add: &Region, base: f64, depth: f64) -> Res<Self> {
        let end = base + depth;
        let mut cuts = vec![base, end];
        for l in &self.0 {
            cuts.extend([l.lo, l.hi]);
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-8);
        for poly in &add.0 {
            if !self.0.iter().any(|l| {
                l.lo <= end + 1e-8
                    && l.hi >= base - 1e-8
                    && l.area
                        .intersection(&MultiPolygon(vec![poly.clone()]))
                        .unsigned_area()
                        > 1e-6
            }) {
                return Err("各区域须与目标实体相交或贴合端面，可取消合并以新建实体");
            }
        }
        let offset = base.min(0.);
        let mut layers = Vec::new();
        for pair in cuts.windows(2) {
            let z = (pair[0] + pair[1]) * 0.5;
            let old = self.0.iter().find(|l| z >= l.lo && z < l.hi);
            let area = match (old, z >= base && z < end) {
                (Some(l), true) => l.area.union(add),
                (Some(l), false) => l.area.clone(),
                (None, true) => add.clone(),
                (None, false) => continue,
            };
            layers.push(Layer {
                lo: pair[0] - offset,
                hi: pair[1] - offset,
                area,
            });
        }
        let body = Self(layers);
        if body.volume() <= self.volume() + 1e-5 {
            return Err("拉伸完全位于原实体内，没有新增体积");
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn base() -> Cad {
        let mut c = Cad::default();
        c.op = Op::Boss;
        c.depth = 100.;
        c.elevation = 0.;
        c.drawing.curves = vec![Curve::new(Rect, vec![p(0., 0.), p(200., 100.)])];
        c
    }
    #[test]
    fn sector_revolve_and_outward_draft() {
        let mut c = base();
        c.op = Op::Revolve;
        c.size = 0.;
        let full = Body::load(&c.operation(None).unwrap()).unwrap().volume();
        c.model.angle = 90.;
        for reverse in [true, false] {
            c.reverse = reverse;
            let quarter = Body::load(&c.operation(None).unwrap()).unwrap().volume();
            assert!((quarter * 4. - full).abs() < 0.01);
        }
        let e = base().operation(None).unwrap();
        c.op = Op::Draft;
        c.reverse = true;
        c.size = 3.;
        assert!(
            Body::load(&c.operation(Some(&e)).unwrap())
                .unwrap()
                .volume()
                > 2e6
        );
    }
    #[test]
    fn merge_midplane_reverse_hole_mirror_and_roundtrip() {
        let mut c = base();
        let mut e = c.operation(None).unwrap();
        e.property_overrides
            .insert("custom.code".into(), "B-01".into());
        c.drawing.curves = vec![Curve::new(Rect, vec![p(0., 0.), p(100., 50.)])];
        c.model.merge = true;
        c.model.midpoint = true;
        c.elevation = 100.;
        let fused = c.operation(Some(&e)).unwrap();
        assert_eq!(fused.id, e.id);
        assert_eq!(Body::load(&fused).unwrap().volume(), 2250000.);
        c.elevation = 300.;
        assert!(c.operation(Some(&e)).is_err());
        c.elevation = 0.;
        let down = c.operation(Some(&e)).unwrap();
        assert_eq!(mm(down.origin.z), -50.);
        c.op = Op::Hole;
        c.hole = p(40., 40.);
        c.size = 10.;
        c.reverse = true;
        c.through = false;
        c.depth = 30.;
        c.model.counterbore = true;
        c.model.bore_h = 5.;
        c.model.bore_d = 20.;
        let drilled = c.operation(Some(&e)).unwrap();
        let body = Body::load(&drilled).unwrap();
        assert_eq!(body.0.len(), 3);
        assert!((body.volume() - (2000000. - PI * (5. * 100. + 25. * 25.))).abs() < 4.);
        assert_eq!(body.0[0].hi, 5.);
        c.model.bore_d = 100.;
        assert!(c.operation(Some(&e)).is_err());
        c.op = Op::Mirror;
        c.elevation = 0.;
        for axis in 0..3 {
            c.model.axis = axis;
            let copy = c.copies(Some(&drilled)).unwrap().remove(0);
            assert_ne!(copy.id, e.id);
            assert_eq!(copy.property_overrides["custom.code"], "B-01");
            let reflected = Body::load(&copy).unwrap();
            assert!((reflected.volume() - body.volume()).abs() < 1e-4);
            if axis == 2 {
                assert_eq!(reflected.0.last().unwrap().lo, 95.);
            }
        }
    }
    #[test]
    fn confirm_pattern_history_and_bim_bundle() {
        let mut a = EngCraftDesktopApp::initial();
        a.cad_open(Rect);a.cad.place(p(0.,0.)).unwrap();a.cad.place(p(200.,100.)).unwrap();a.apply_sketch();
        a.cad_feature(Op::Boss);a.cad.depth=100.;
        let ctx = egui::Context::default();
        let frame = |a: &mut EngCraftDesktopApp, key: Option<egui::Key>| {
            let mut input = egui::RawInput::default();
            if let Some(key) = key {
                for pressed in [true, false] {
                    input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Default::default(),
                    });
                }
            }
            let _ = ctx.run(input, |ctx| {
                egui::SidePanel::left("model").show(ctx, |ui| a.cad_panel(ui));
            });
        };
        let n = a.doc.entities.len();
        a.cad.model.name = "B1".into();
        a.cad.model.level = "L02".into();
        a.cad.model.material = Some("mat-ss316l".into());
        a.cad.model.category = Some(EntityCategory::BimBeam);
        frame(&mut a,None);
        frame(&mut a, Some(egui::Key::Enter));
        assert_eq!(a.doc.entities.len(), n + 1);
        a.cad_feature(Op::Pattern);
        a.cad.model.axis = 2;
        a.cad.spacing = 250.;
        a.cad.count = 4;
        frame(&mut a, None);
        assert_eq!(a.model_scene().unwrap().len(), 4);
        assert_eq!(a.doc.entities.len(), n + 1);
        frame(&mut a, Some(egui::Key::Enter));
        assert_eq!(a.doc.entities.len(), n + 4);
        let last = a.doc.entities.last().unwrap().clone();
        assert_eq!(mm(last.origin.z) - mm(a.doc.entities[n].origin.z), 750.);
        assert_eq!(last.storey, "L02");
        assert_eq!(last.category, EntityCategory::BimBeam);
        assert_eq!(last.property_id.as_deref(), Some("mat-ss316l"));
        for redo in [false, false, true, true] {
            a.model_history(redo);
        }
        assert_eq!(a.doc.entities.last().unwrap(), &last);
        let bytes = pack_ecp_bundle(&a.export_snapshot()).unwrap();
        let (_, doc) = eng_bundle::unpack_ecp_bundle(&bytes).unwrap();
        assert_eq!(doc.entities.last().unwrap(), &last);
        a.cad_feature(Op::Mirror);
        frame(&mut a, Some(egui::Key::Escape));
        assert_eq!(a.doc.entities.len(), n + 4);
        a.doc.entities.last_mut().unwrap().name = "edited".into();
        a.model_history(false);
        assert_eq!(a.doc.entities.len(), n + 4);
    }
    #[test]
    fn persistent_feature_transactions_capture_dependency_and_stale_chain() {
        let mut a=EngCraftDesktopApp::initial();
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let frame=|a:&mut EngCraftDesktopApp,key:Option<egui::Key>|{
            let mut input=egui::RawInput::default();
            if let Some(key)=key{for pressed in [true,false]{input.events.push(egui::Event::Key{key,physical_key:None,pressed,repeat:false,modifiers:Default::default()});}}
            let _=ctx.run(input,|ctx|{egui::SidePanel::left("model-02A").show(ctx,|ui|a.cad_panel(ui));});
        };
        let confirm=|a:&mut EngCraftDesktopApp|{frame(a,None);assert!(a.cad.preview.is_some(),"{:?}",a.cad.preview_error);frame(a,Some(egui::Key::Enter));};
        a.cad_open(Rect);a.cad.place(p(0.,0.)).unwrap();a.cad.place(p(100.,60.)).unwrap();a.apply_sketch();let sk_a=a.cad.drawing.id;
        let rev=a.doc.revision;let n=a.doc.entities.len();
        a.cad_feature(Op::Boss);a.cad.depth=90.;frame(&mut a,None);let old_key=a.cad.preview_key.unwrap();
        a.cad.depth=100.;assert!(a.confirm_model_feature(old_key).is_err());
        frame(&mut a,Some(egui::Key::Enter));assert!(a.doc.model_features.is_empty());
        frame(&mut a,None);
        assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.entities.len(),n);assert!(a.doc.model_features.is_empty());
        frame(&mut a,Some(egui::Key::Enter));assert_eq!(a.doc.revision,rev+1);assert_eq!(a.doc.entities.len(),n+1);
        let boss=a.doc.model_features[0].clone();let target=a.doc.entities.last().unwrap().id;
        assert_eq!(boss.committed_revision,rev+1);assert_eq!(boss.parameters["depth_mm"],100.);assert_eq!(boss.sketch.as_ref().unwrap().sketch_id,sk_a);
        assert_eq!(boss.outputs[0].net_volume_m3.parse::<Decimal>().unwrap(),dec!(0.0006));assert!(boss.review_reason.is_none());
        a.new_working_sketch();a.cad.start(Rect);a.cad.place(p(20.,10.)).unwrap();a.cad.place(p(40.,30.)).unwrap();a.apply_sketch();let sk_b=a.cad.drawing.id;
        a.selected_id=Some(target);a.cad_feature(Op::Cut);a.cad.through=true;confirm(&mut a);
        let cut=a.doc.model_features[1].clone();assert_eq!(cut.predecessors,vec![boss.id]);assert_eq!(cut.sketch.as_ref().unwrap().sketch_id,sk_b);
        assert_eq!(cut.inputs[0].geometry_sha256,boss.outputs[0].geometry_sha256);assert_ne!(cut.inputs[0].geometry_sha256,cut.outputs[0].geometry_sha256);
        assert_eq!(cut.outputs[0].entity_id,target);assert_eq!(cut.outputs[0].net_volume_m3.parse::<Decimal>().unwrap(),dec!(0.00056));assert!(cut.review_reason.is_none());
        a.cad_feature(Op::Pattern);a.cad.model.axis=0;a.cad.spacing=250.;a.cad.count=3;confirm(&mut a);
        let pattern=a.doc.model_features[2].clone();assert_eq!(pattern.predecessors,vec![cut.id]);assert!(pattern.sketch.is_none());assert_eq!(pattern.outputs.len(),2);assert_ne!(pattern.outputs[0].entity_id,pattern.outputs[1].entity_id);
        assert!(pattern.outputs.iter().all(|o|o.net_volume_m3.parse::<Decimal>().unwrap()==dec!(0.00056)));
        let feature_count=a.doc.model_features.len();let count=a.doc.entities.len();let rev=a.doc.revision;
        a.selected_id=Some(target);a.cad_feature(Op::Cut);a.cad.through=true;frame(&mut a,None);assert!(a.cad.preview.is_none());assert!(a.cad.preview_error.is_some());
        frame(&mut a,Some(egui::Key::Enter));assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.entities.len(),count);assert_eq!(a.doc.model_features.len(),feature_count);a.discard_feature();
        a.model_history(false);assert!(!a.doc.model_features[2].applied);assert_eq!(a.doc.entities.len(),count-2);
        a.model_history(true);assert!(a.doc.model_features[2].applied);assert_eq!(a.doc.entities.len(),count);assert_eq!(a.doc.model_features.len(),feature_count);
        // Metadata-only edit is not geometric invalidation.
        a.doc.entities.iter_mut().find(|e|e.id==target).unwrap().name="Renamed only".into();a.recompute_all();
        assert!(a.doc.model_features.iter().all(|f|f.review_reason.is_none()));
        // Locate cut source, not the base sketch currently carried by the entity.
        a.locate_feature_source(cut.id);assert_eq!(a.cad.drawing.id,sk_b);let mut b=a.cad.drawing.clone();b.curves[0].resize(30.);a.cad.change(b).unwrap();a.apply_sketch();
        assert!(a.doc.model_features[0].review_reason.is_none());assert!(a.doc.model_features[1].review_reason.is_some());assert!(a.doc.model_features[2].review_reason.is_some());
        assert!(pattern.outputs.iter().all(|o|a.doc.entities.iter().find(|e|e.id==o.entity_id).unwrap().property_overrides.get("cad.feature_dependency_stale").is_some_and(|v|v=="true")));
        assert_eq!(eng_qto::measure_entity_exact(a.doc.entities.iter().find(|e|e.id==target).unwrap()).net_volume_m3,dec!(0.00056));
        let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();assert_eq!(doc.model_features,a.doc.model_features);
        a.replace_document(doc);assert_eq!(a.doc.model_features[0].id,boss.id);assert_eq!(a.doc.model_features[1].id,cut.id);assert!(a.doc.model_features[2].review_reason.is_some());
        // Old feature record is inspectable after reopen, not a fake replay.
        a.select_committed_sketch(sk_a);
        let render=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1800.,1000.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.model_feature_history_ui(ui,None));});
        let out=render(&mut a,vec![]);assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("3 项持久特征记录"))));
        let click=|a:&mut EngCraftDesktopApp,label:&str| {let _=render(a,vec![]);let out=render(a,vec![]);let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing history control {label}"));let _=render(a,vec![egui::Event::PointerMoved(pos)]);for pressed in [true,false]{let _=render(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}};
        click(&mut a,&format!("{} · v{} · R{} · 待复核",cut.title,cut.version,cut.committed_revision));
        click(&mut a,"定位此特征来源草图");assert_eq!(a.cad.drawing.id,sk_b);
    }
    #[test]
    fn external_geometry_mutation_blocks_false_predecessor_and_bounds_failures() {
        let mut a=EngCraftDesktopApp::initial();a.cad_open(Rect);a.cad.place(p(0.,0.)).unwrap();a.cad.place(p(100.,60.)).unwrap();a.apply_sketch();a.cad_feature(Op::Boss);a.cad.depth=100.;
        let ctx=egui::Context::default();let draw=|a:&mut EngCraftDesktopApp,confirm:bool|{let mut input=egui::RawInput::default();if confirm{for pressed in [true,false]{input.events.push(egui::Event::Key{key:egui::Key::Enter,physical_key:None,pressed,repeat:false,modifiers:Default::default()});}}let _=ctx.run(input,|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.cad_panel(ui));});};
        draw(&mut a,false);draw(&mut a,true);let id=a.doc.entities.last().unwrap().id;
        let entity=a.doc.entities.iter_mut().find(|e|e.id==id).unwrap();entity.origin.x=FixedLength::from_mm(999);a.recompute_all();
        assert!(a.doc.model_features[0].review_reason.as_ref().unwrap().contains("记录之外变化"));
        a.selected_id=Some(id);a.cad_feature(Op::Pattern);a.cad.count=2;draw(&mut a,false);assert!(a.cad.preview.is_some());let rev=a.doc.revision;draw(&mut a,true);assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.model_features.len(),1);
        a.discard_feature();let mut c=base();c.depth=0.;assert!(c.operation(None).is_err());c.depth=f64::NAN;assert!(c.operation(None).is_err());
        let mut malformed=a.doc.entities.last().unwrap().clone();malformed.property_overrides.insert(KEY.into(),"[]".into());assert!(Body::load(&malformed).is_err());
    }
    #[test]
    fn click_23_feature_entries_and_flyouts() {
        let mut a = EngCraftDesktopApp::initial();
        a.switch_module(ModuleId::Features);
        let dir = std::env::temp_dir().join(format!("engos-feature-{}", Uuid::new_v4()));
        a.export_dir = dir.clone();
        let ctx = egui::Context::default();
        install_solidworks_theme(&ctx);
        let run = |app: &mut EngCraftDesktopApp, events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(2350., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.top_bar(ctx),
            )
        };
        let click = |app: &mut EngCraftDesktopApp, t: &str| {
            run(app, vec![]);
            let out = run(app, vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(txt)
                        if txt.galley.text() == t && shape.clip_rect.contains(txt.pos) =>
                    {
                        Some(txt.pos + txt.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .or_else(||crate::action_help::test_position(&ctx,t)).unwrap_or_else(|| panic!("missing {t}"));
            run(app, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                run(
                    app,
                    vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    }],
                );
            }
        };

        for op in [
            Op::Boss,
            Op::Cut,
            Op::Hole,
            Op::Fillet,
            Op::Chamfer,
            Op::Shell,
            Op::Draft,
            Op::Revolve,
            Op::Sweep,
            Op::Loft,
            Op::Rib,
            Op::Pattern,
            Op::CircularPattern,
            Op::Mirror,
            Op::Split,
            Op::Merge,
            Op::Subtract,
        ] {
            click(&mut a, op.title());
            assert!(a.cad.op == op, "{}", op.title());
            // Explicitly cancel each preview before opening the next feature.
            a.discard_feature();
        }
        click(&mut a, "方程式");
        assert!(a.left_tab == LeftTab::PropertyMgr && !a.cad_active());
        let n = a.doc.entities.len();
        click(&mut a,"预设特征");click(&mut a,"新建立式圆筒罐（Z轴）");assert!(a.vertical_tank_pending());assert_eq!(a.doc.entities.len(),n);a.vertical_tank=Default::default();
        for label in [
            "扫描 · DN200 管道",
            "放样 · 风管",
            "筋 · 斜撑",
        ] {
            click(&mut a, "预设特征");
            click(&mut a, label);
        }
        assert_eq!(a.doc.entities.len(), n + 3);
        click(&mut a, "撤销特征");
        assert_eq!(a.doc.entities.len(), n + 2);
        click(&mut a, "重做特征");
        assert_eq!(a.doc.entities.len(), n + 3);
        let prev = (a.vp.show_ref_planes, a.vp.show_grid, a.vp.show_origin);
        for label in ["基准面", "轴网", "原点"] {
            click(&mut a, "参考几何");
            click(&mut a, label);
        }
        assert_eq!(
            (a.vp.show_ref_planes, a.vp.show_grid, a.vp.show_origin),
            (!prev.0, !prev.1, !prev.2)
        );
        let project_file = a.project_file.clone();
        for (label, file) in [
            ("保存 .ecp", project_file.as_str()),
            ("模型包络预览 JSON（非脚本）", "model_envelope_preview.json"),
        ] {
            click(&mut a, "导出模型");
            click(&mut a, label);
            let path = dir.join(file);
            assert!(path.metadata().unwrap().len() > 10);
            std::fs::remove_file(path).unwrap();
        }
        click(&mut a, "草图曲线");
        assert!(a.cad.tool == Spline);
        a.switch_module(ModuleId::Features);
        click(&mut a, "编辑草图");
        assert!(a.active_module == ModuleId::Sketch && a.cad.editing);
    }
}
