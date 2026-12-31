use super::*;
use eng_bim::EntityCategory;
use eng_core::OpeningOrientation;
use eng_qto::{MeasurementTrace,measurement_trace};
use std::collections::BTreeSet;

#[derive(Debug,Clone,serde::Serialize)]
struct Draft{target:Option<Uuid>,rule:String,threshold:String,basis:String,slab_confirm:BTreeSet<String>}
impl Default for Draft{fn default()->Self{Self{target:None,rule:"net-all".into(),threshold:"0.50".into(),basis:String::new(),slab_confirm:BTreeSet::new()}}}
#[derive(Debug,Clone)]
struct Review{revision:u32,sha:String,old:Result<MeasurementTrace,String>,new:MeasurementTrace,candidate:EngineeringEntity,old_lines:Vec<eng_qto::QtoLineItem>,new_lines:Vec<eng_qto::QtoLineItem>,old_cost:Decimal,new_cost:Decimal}
#[derive(Debug,Clone,Default)]
pub(super) struct OpeningUi{draft:Draft,preview:Option<Review>,error:Option<String>}
impl OpeningUi{pub(super) fn single_pending(&self)->bool{self.preview.is_some()}}
fn sha<T:serde::Serialize>(v:&T)->String{eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).unwrap()).unwrap())}
fn shown(q:Option<Decimal>)->String{q.map(|d|d.to_string()).unwrap_or("未知/未核定".into())}
fn apply(e:&EngineeringEntity,d:&Draft)->Result<EngineeringEntity,String>{
    if e.locked_by.is_some(){return Err("锁定构件不得变更计量规则/洞口证据".into())}
    if !matches!(e.category,EntityCategory::BimWall|EntityCategory::BimSlab)||e.openings.is_empty(){return Err("本入口用于有矩形原生洞口的墙或板".into())}
    if d.basis.trim().is_empty()||d.basis.chars().count()>500{return Err("请填写项目依据/复核证据（1–500字）；不得视为通用NRM2".into())}
    let mut c=e.clone();c.property_overrides.insert("qto.opening_rule".into(),d.rule.clone());
    c.property_overrides.insert("qto.opening_rule_source".into(),d.basis.trim().into());
    if d.rule=="custom-area"{c.property_overrides.insert("qto.opening_threshold_m2".into(),d.threshold.trim().into());}else{c.property_overrides.remove("qto.opening_threshold_m2");}
    if e.category==EntityCategory::BimSlab{
        for op in &mut c.openings{
            if op.orientation.is_none()&&d.slab_confirm.contains(&op.id){op.orientation=Some(OpeningOrientation::SlabXyThroughZ);}
        }
    }
    eng_qto::opening::opening_measure(&c)?;Ok(c)
}
impl EngCraftDesktopApp{
    fn qto_select_opening(&mut self,id:Uuid){
        let Some(e)=self.doc.entities.iter().find(|e|e.id==id)else{return};
        let u=&mut self.qto_cost_state.opening;u.preview=None;u.error=None;
        let rule=e.property_overrides.get("qto.opening_rule").cloned().unwrap_or_else(||if e.category==EntityCategory::BimWall{"legacy-wall-0.50".into()}else{"net-all".into()});
        u.draft=Draft{target:Some(id),rule,threshold:e.property_overrides.get("qto.opening_threshold_m2").cloned().unwrap_or("0.50".into()),basis:e.property_overrides.get("qto.opening_rule_source").cloned().unwrap_or_default(),slab_confirm:BTreeSet::new()};
        self.selected_id=Some(id);self.sidebar.pages[7]=1;
    }
    fn qto_rule_signature(&self)->String{sha(&(&self.doc.entities,&self.doc.property_library,&self.doc.costing_config,&self.fx,&self.qto_cost_state.opening.draft))}
    fn qto_preview_rule(&mut self)->Result<(),String>{
        if self.nrm2_pending(){return Err("先取消或确认NRM2候选".into());}
        if self.fee_pending()||self.price_basis_pending(){return Err("请先确认或取消当前费用/计价依据草稿".into());}
        if self.manual_pending()||self.composite_pending()||self.precision_pending(){return Err("先确认或取消人工/复合计量候选".into())}
        if self.cad_active(){return Err("先确认或取消CAD草稿".into())}
        self.refresh_document();
        let u=&self.qto_cost_state.opening;let id=u.draft.target.ok_or("请选择墙/板")?;let e=self.doc.entities.iter().find(|e|e.id==id).ok_or("构件不存在")?;
        if self.doc.entities.iter().filter(|e|e.id==id).count()!=1{return Err("构件UUID重复".into())}
        let c=apply(e,&u.draft)?;let new=measurement_trace(&c)?;let old=measurement_trace(e);
        let mut candidate=self.doc.entities.clone();candidate.iter_mut().filter(|e|e.id==id).for_each(|e|*e=c.clone());
        let q=eng_qto::run_qto_with_policy(&candidate,&self.doc.property_library,self.doc.costing_config.quantity_precision.as_ref());let cost=eng_costing::evaluate_costing(&q,&self.doc.property_library,&self.doc.costing_config,&self.fx);
        let new_lines=q.lines.iter().filter(|l|l.entity_id==id).cloned().collect::<Vec<_>>();let old_lines=self.qto.lines.iter().filter(|l|l.entity_id==id).cloned().collect();
        if new_lines.is_empty(){return Err("规则已验证但缺正式PBS/CBS/类别可适用计量单位；先补分类或材料".into())}
        let old_cost=self.cost.boq_lines.iter().filter(|l|l.entity_id==id).map(|l|l.line_total).sum();let new_cost=cost.boq_lines.iter().filter(|l|l.entity_id==id).map(|l|l.line_total).sum();
        self.qto_cost_state.opening.preview=Some(Review{revision:self.doc.revision,sha:self.qto_rule_signature(),old,new,candidate:c,old_lines,new_lines,old_cost,new_cost});
        Ok(())
    }
    fn qto_rule_valid(&self)->bool{self.qto_cost_state.opening.preview.as_ref().is_some_and(|p|p.revision==self.doc.revision&&p.sha==self.qto_rule_signature())}
    pub(crate) fn opening_pending(&self)->bool{self.qto_cost_state.opening.preview.is_some()||self.nrm2_pending()}
    pub(crate) fn qto_rule_pending(&self)->bool{self.opening_pending()||self.manual_pending()||self.composite_pending()||self.precision_pending()}
    fn qto_commit_rule(&mut self)->Result<(),String>{
        if !self.qto_rule_valid(){return Err("原始输入/工程修订已变，重新预览".into())}
        if self.doc.qto_audit.len()>=4096{return Err("计量审计已达容量上限，未覆盖旧记录".into())}
        let p=self.qto_cost_state.opening.preview.take().unwrap();let id=p.candidate.id;let e=self.doc.entities.iter_mut().find(|e|e.id==id).ok_or("目标构件已删除")?;
        if e.locked_by.is_some(){return Err("目标已经锁定".into())}
        let old=e.clone();*e=p.candidate;
        let before=self.doc.revision;self.recompute_all();
        for i in [6,7,8,9,10]{if self.doc.workflow.steps[i]==eng_bundle::StepStatus::Done{self.doc.workflow.steps[i]=eng_bundle::StepStatus::Pending;self.doc.workflow.needs_review[i]=true;}}
        self.doc.qto_audit.push(serde_json::json!({"id":Uuid::new_v4(),"entity_id":id,"revision_before":before,"revision_after":self.doc.revision,"input_sha256":p.sha,"source_geometry_before":eng_bundle::model_geometry_sha256(&old),"source_geometry_after":eng_bundle::model_geometry_sha256(self.doc.entities.iter().find(|e|e.id==id).unwrap()),"old_trace":p.old,"new_trace":p.new,"old_lines":p.old_lines,"new_lines":p.new_lines,"old_priced_subtotal":p.old_cost,"new_priced_subtotal":p.new_cost}));
        Ok(())
    }
    pub(super) fn qto_opening_panel(&mut self,ui:&mut Ui){
        let candidates=self.doc.entities.iter().filter(|e|matches!(e.category,EntityCategory::BimWall|EntityCategory::BimSlab)&&!e.openings.is_empty()).cloned().collect::<Vec<_>>();
        let mut pick=None;let mut preview=false;let mut commit=false;let mut cancel=false;
        Self::group_box(ui,crate::localize::tr(ui.ctx(),"洞口规则"),|ui|{
            ui.small(crate::localize::tr(ui.ctx(),"墙 / 板 · 贯通洞口"));
            let u=&mut self.qto_cost_state.opening;
            egui::ComboBox::from_id_salt("qto_opening_target").selected_text(u.draft.target.and_then(|id|candidates.iter().find(|e|e.id==id)).map(|e|e.name.as_str()).unwrap_or(crate::localize::tr(ui.ctx(),"选择墙或板（含待核构件）"))).show_ui(ui,|ui|{
                for e in &candidates{if ui.selectable_label(u.draft.target==Some(e.id),format!("{} · {:.8}",e.name,e.id.to_string())).clicked(){pick=Some(e.id);}}
            });
            if let Some(e)=u.draft.target.and_then(|id|candidates.iter().find(|e|e.id==id)){
                ui.label(crate::localize::tr_message(ui.ctx(),format!("宿主 {} · {}×{}×{} m",crate::localize::tr(ui.ctx(),if e.category==EntityCategory::BimWall{"墙体"}else{"楼板"}),e.dims.length.to_decimal_m(),e.dims.width.to_decimal_m(),e.dims.height.to_decimal_m())));
                match measurement_trace(e){Ok(t)=>draw_trace(ui,&t),Err(err)=>{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),short_error(&err))).on_hover_text(crate::localize::tr_message(ui.ctx(),err));}}
                ui.separator();ui.label(crate::localize::tr(ui.ctx(),"商业规则"));
                ui.horizontal_wrapped(|ui|{
                    ui.selectable_value(&mut u.draft.rule,"net-all".into(),crate::localize::tr(ui.ctx(),"全洞口扣减"));
                    if e.category==EntityCategory::BimWall{ui.selectable_value(&mut u.draft.rule,"legacy-wall-0.50".into(),crate::localize::tr(ui.ctx(),"旧墙≥0.50m²"));}
                    ui.selectable_value(&mut u.draft.rule,"custom-area".into(),crate::localize::tr(ui.ctx(),"自定义阈值"));
                });
                if u.draft.rule=="custom-area"{ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"阈值 m²"));ui.text_edit_singleline(&mut u.draft.threshold);});}
                if e.category==EntityCategory::BimSlab{
                    for op in e.openings.iter().filter(|op|op.orientation.is_none()){
                        let mut checked=u.draft.slab_confirm.contains(&op.id);
                        if ui.checkbox(&mut checked,format!("{} · XY→Z",op.id)).on_hover_text(crate::localize::tr(ui.ctx(),"确认矩形贯通Z，第二偏移为Y")).changed(){if checked{u.draft.slab_confirm.insert(op.id.clone());}else{u.draft.slab_confirm.remove(&op.id);}}
                    }
                }
                ui.label(crate::localize::tr(ui.ctx(),"依据"));
                ui.add(egui::TextEdit::multiline(&mut u.draft.basis).desired_rows(2).desired_width(ui.available_width()));
                preview=crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"预览计量",true,false).clicked();
            }
            if let Some(err)=&u.error{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),short_error(&err))).on_hover_text(crate::localize::tr_message(ui.ctx(),err));}
        });
        if let Some(id)=pick{self.qto_select_opening(id)}
        if preview{self.qto_cost_state.opening.preview=None;let result=self.qto_preview_rule();self.qto_cost_state.opening.error=result.err();}
        if let Some(p)=self.qto_cost_state.opening.preview.clone(){
            let valid=self.qto_rule_valid();
            Self::group_box(ui,crate::localize::tr(ui.ctx(),"候选 / 未确认"),|ui|{
                ui.label(crate::localize::tr_message(ui.ctx(),format!("物理净量 {} → {} m³",p.old.as_ref().ok().map(|t|shown(t.physical_net_volume_m3)).unwrap_or_else(||crate::localize::tr(ui.ctx(),"待核").into()),shown(p.new.physical_net_volume_m3))));
                ui.label(crate::localize::tr_message(ui.ctx(),format!("商业净量 {} → {} m³",p.old.as_ref().ok().map(|t|shown(t.contractual_net_volume_m3)).unwrap_or_else(||crate::localize::tr(ui.ctx(),"待核").into()),shown(p.new.contractual_net_volume_m3))));
                for l in &p.new_lines{ui.label(crate::localize::tr_message(ui.ctx(),format!("原量 {} {} · 计费 {}",l.raw_quantity,l.unit,l.billable_quantity))).on_hover_text(format!("{} · {}",l.line_id,super::qty_status_ui(ui.ctx(),&l.quantity_status)));}
                ui.small(crate::localize::tr_message(ui.ctx(),format!("已计直费 {} → {} {}",p.old_cost,p.new_cost,self.cost.currency.code())));
                ui.collapsing(crate::localize::tr(ui.ctx(),"候选明细"),|ui|draw_trace(ui,&p.new));

                if !valid{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"来源/规则/输入或修订变化，须重新预览"));}
                ui.horizontal_wrapped(|ui|{commit=crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"确认计量",valid,false).clicked();cancel=crate::icons::action_button_target(ui,SwIcon::ClearX,"取消洞口预览","",crate::localize::tr(ui.ctx(),"取消预览"),true,false).clicked();});
            });
        }
        if commit{let r=self.qto_commit_rule();self.qto_cost_state.opening.error=r.err();}
        if cancel{self.qto_cost_state.opening.preview=None;self.qto_cost_state.opening.error=None;}
        if crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"导出QTO计量依据 JSON",true,false).clicked(){if let Ok(bytes)=serde_json::to_vec_pretty(&serde_json::json!({"project":self.doc.project_id,"revision":self.doc.revision,"report":self.qto,"audit":self.doc.qto_audit})){self.save_export_file("qto-geometry-rule-trace.json",&bytes);}}
    }
}
fn short_error(s:&str)->&str{
    if s.contains("重叠"){"洞口重叠"}else if s.contains("缺少明确 XY"){"楼板方向待核"}else if s.contains("越界"){"洞口越界"}else if s.contains("锁定"){"构件已锁定"}else if s.contains("输入")||s.contains("修订"){"预览已过期"}else if s.contains("依据"){"缺少依据"}else{"计量待核"}
}
pub(super) fn draw_trace(ui:&mut Ui,t:&MeasurementTrace){
    let label=match t.rule_id.as_str(){"net-all"=>"全扣减","legacy-wall-0.50"=>"旧墙阈值","custom-area"=>"自定义阈值","cad-committed-net-v1"=>"CAD净量","native-rect-solid-v1"=>"原生实体","native-envelope-v1"=>"外包几何",_=>"原生几何"};
    ui.strong(format!("{} · v{}",crate::localize::tr(ui.ctx(),label),t.rule_version)).on_hover_text(format!("{} · {}",t.rule_id,if t.opening_rule.as_ref().is_some_and(|r|!r.confirmed){crate::localize::tr_message(ui.ctx(),&t.source)}else{t.source.clone()}));
    egui::Grid::new(("qto_trace",t.entity_id,t.rule_id.as_str())).num_columns(2).striped(true).show(ui,|ui|{
        for (k,v) in [("物理毛量 m³",shown(t.physical_gross_volume_m3)),("物理净量 m³",shown(t.physical_net_volume_m3)),("商业净量 m³",shown(t.contractual_net_volume_m3)),("商业净面积 m²",shown(t.contractual_net_area_m2))]{ui.label(crate::localize::tr(ui.ctx(),k));ui.monospace(v);ui.end_row();}
        if let Some(r)=&t.opening_rule{ui.label(crate::localize::tr(ui.ctx(),"阈值 m²"));ui.monospace(r.threshold_m2.to_string());ui.end_row();}
    });
    if t.opening_rule.as_ref().is_some_and(|r|!r.confirmed){ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"规则待确认"));}
    if !t.openings.is_empty(){ui.collapsing(crate::localize::tr(ui.ctx(),"洞口明细"),|ui|{
        for o in &t.openings{
            ui.strong(&o.opening_id);
            egui::Grid::new(("opening",o.opening_id.as_str(),t.entity_id)).num_columns(2).show(ui,|ui|{
                for (k,v) in [("面积 m²",o.area_m2),("贯通深度 m",o.actual_depth_m),("物理扣减 m³",o.actual_volume_m3),("商业扣减 m³",o.commercial_volume_m3)]{ui.label(crate::localize::tr(ui.ctx(),k));ui.monospace(v.to_string());ui.end_row();}
            });
        }
    });}
    // Genuine 2D measurement view: face coordinates, not B-rep hole rendering.
    if !t.openings.is_empty(){
        let w=t.host_length_m;let h=if t.category=="BimSlab"{t.host_width_m}else{t.host_height_m};
        use rust_decimal::prelude::ToPrimitive;
        let width=ui.available_width().min(600.).max(100.);let height=120.;
        let (r,_)=ui.allocate_exact_size(egui::vec2(width,height),egui::Sense::hover());let p=ui.painter();
        let k=(width-22.)/w.to_f32().unwrap_or(1.);let k=k.min((height-22.)/h.to_f32().unwrap_or(1.));
        let base=egui::pos2(r.left()+11.,r.bottom()-11.);let pt=|x:Decimal,y:Decimal|base+egui::vec2(x.to_f32().unwrap_or(0.)*k,-y.to_f32().unwrap_or(0.)*k);
        let face=egui::Rect::from_two_pos(pt(Decimal::ZERO,Decimal::ZERO),pt(w,h));p.rect_filled(face,0.,egui::Color32::from_rgb(206,221,238));p.rect_stroke(face,0.,egui::Stroke::new(1.0_f32,SW_BLUE));
        for o in &t.openings{let hole=egui::Rect::from_two_pos(pt(o.x_offset_m,o.face_offset_m),pt(o.x_offset_m+o.width_m,o.face_offset_m+o.face_height_or_width_m));p.rect_filled(hole,0.,Color32::WHITE);p.rect_stroke(hole,0.,Stroke::new(2.0_f32,if o.commercial_volume_m3==Decimal::ZERO{SW_MUTED}else{SW_ERR}));}
        ui.small(crate::localize::tr(ui.ctx(),if t.category=="BimSlab"{"XY→Z · 红边商业扣减"}else{"XZ→Y · 红边商业扣减"}));
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use eng_core::ExactOpening;
    fn op(id:&str,w:i128,h:i128,x:i128,y:i128)->ExactOpening{ExactOpening{id:id.into(),label:id.into(),orientation:None,width:FixedLength::from_mm(w),height:FixedLength::from_mm(h),offset_x:FixedLength::from_mm(x),sill_height:FixedLength::from_mm(y)}}
    fn fixture()->EngCraftDesktopApp{
        let mut a=EngCraftDesktopApp::blank();let seed=seed::build_seed_project();
        let base=seed.entities.iter().find(|e|e.category==EntityCategory::BimWall).unwrap().clone();
        let mut mat=seed.property_library.get("mat-concrete-c35").unwrap().clone();mat.id="synthetic-qto".into();mat.name="验收合成密度及费率（非供应商报价）".into();mat.physical.density_kg_m3=dec!(2000);
        mat.cost.unit="m3".into();mat.cost.currency=eng_core::Currency::USD;mat.cost.labor_rate=Decimal::ZERO;mat.cost.material_rate=dec!(100);mat.cost.plant_rate=Decimal::ZERO;mat.cost.subcontract_rate=Decimal::ZERO;mat.cost.wastage_pct=Decimal::ZERO;mat.custom.insert("engos.source.reference".into(),"合成验收输入：2000kg/m³，100美元/m³，无损耗".into());
        a.doc.property_library.profiles.insert(mat.id.clone(),mat);
        let mut wall=base.clone();wall.id=Uuid::new_v4();wall.name="W1 墙体10×4×0.2m".into();wall.origin=FixedPoint3D::ORIGIN;wall.dims=ExactDimension3D::from_mm(10000,200,4000);wall.openings=vec![op("W-small",600,600,1000,2000),op("W-large",2000,2000,4000,0)];
        let mut slab=base;slab.id=Uuid::new_v4();slab.name="S1 楼板6×4×0.3m".into();slab.origin=FixedPoint3D::from_mm(0,6000,0);slab.category=EntityCategory::BimSlab;slab.dims=ExactDimension3D::from_mm(6000,4000,300);slab.openings=vec![op("S-small",500,500,1000,1000),op("S-large",1000,1000,3000,2000)];
        for (i,e) in [&mut wall,&mut slab].into_iter().enumerate(){e.property_id=Some("synthetic-qto".into());e.param_bindings=Default::default();e.property_overrides.clear();if let TagClassification::Classified{ref mut pbs,ref mut cbs}=e.classification{pbs.sequence+=i as u32;cbs.unit="m3".into();cbs.composite_recipe=None;}}
        a.doc.entities=vec![wall,slab];a.recompute_all();a.switch_module(ModuleId::Qto);a
    }
    fn click(a:&mut EngCraftDesktopApp,label:&str){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,2150.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.qto_panel(ui));});
        let _=run(a,vec![]);let out=run(a,vec![]);
        let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing control {label}"));
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    fn capture(a:&mut EngCraftDesktopApp,name:&str){
        let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE")else{return};
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);ctx.set_pixels_per_point(1.);
        let render=|a:&mut EngCraftDesktopApp|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,1100.))),..Default::default()},|ctx|{
            a.top_bar(ctx);egui::SidePanel::left("qto-capture").exact_width(276.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|a.qto_panel(ui));});
            egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx,|ui|{
                ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"原生洞口按左侧二维计量截面复核。三维原生包络不是CAD布尔洞口证明。"));
                show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,&a.doc.entities,&a.hidden_ids,&a.transparent_ids,a.doc.entities.len(),a.selected_id,None,None,None,None,true);
            });
        });
        for _ in 0..10{let _=render(a);}let out=render(a);
        let mesh=ctx.tessellate(out.shapes,out.pixels_per_point);let font=ctx.fonts(|f|f.image());let pixels:Vec<u8>=font.srgba_pixels(None).flat_map(|c|c.to_array()).collect();
        let meshes:Vec<_>=mesh.into_iter().map(|m|{let egui::epaint::Primitive::Mesh(v)=m.primitive else{panic!("capture requires vector mesh");};assert_eq!(v.texture_id,egui::TextureId::Managed(0));let vertices:Vec<_>=v.vertices.iter().map(|v|serde_json::json!([v.pos.x,v.pos.y,v.uv.x,v.uv.y,v.color.to_array()])).collect();serde_json::json!({"clip":[m.clip_rect.min.x,m.clip_rect.min.y,m.clip_rect.max.x,m.clip_rect.max.y],"vertices":vertices,"indices":v.indices})}).collect();let dir=std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();std::fs::write(dir.join(format!("{name}.rgba")),pixels).unwrap();std::fs::write(dir.join(format!("{name}.json")),serde_json::to_vec(&serde_json::json!({"size":[1440,1100],"atlas_size":font.size,"meshes":meshes})).unwrap()).unwrap();
    }
    #[test]
    fn quantities_i18n_actual_wall_slab_preview_and_commit(){
        let mut a=fixture();let wall=a.doc.entities[0].id;let slab=a.doc.entities[1].id;
        a.qto_select_opening(wall);click(&mut a,"全洞口扣减");a.qto_cost_state.opening.draft.basis="项目原文依据 A-17".into();
        click(&mut a,"预览计量");assert!(a.qto_rule_valid());capture(&mut a,"UI02C_08_zh_wall");
        let before=serde_json::to_value(&a.doc).unwrap();a.ui_lang=UiLang::EnUs;assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
        let p=a.qto_cost_state.opening.preview.as_ref().unwrap();assert_eq!(p.new.physical_net_volume_m3,Some(dec!(7.128)));assert_eq!(p.new.contractual_net_volume_m3,Some(dec!(7.128)));
        capture(&mut a,"UI02C_08_en_wall");click(&mut a,"Confirm quantities");assert_eq!(a.doc.qto_audit.len(),1);assert_eq!(a.qto.lines[0].raw_quantity,dec!(7.128));assert_eq!(a.qto.measurement_traces[0].source,"项目原文依据 A-17");
        a.qto_select_opening(slab);click(&mut a,"Custom threshold");let u=&mut a.qto_cost_state.opening;u.draft.threshold="0.50".into();u.draft.basis="合成阈值0.50m²，非规范".into();
        click(&mut a,"Preview quantities");assert!(a.qto_cost_state.opening.error.as_ref().unwrap().contains("缺少明确 XY"));capture(&mut a,"UI02C_08_en_unverified");
        click(&mut a,"S-small · XY→Z");click(&mut a,"S-large · XY→Z");click(&mut a,"Preview quantities");
        let p=a.qto_cost_state.opening.preview.as_ref().unwrap();assert_eq!(p.new.physical_net_volume_m3,Some(dec!(6.825)));assert_eq!(p.new.contractual_net_volume_m3,Some(dec!(6.9)));assert_eq!(p.new.openings[0].actual_depth_m,dec!(0.3));capture(&mut a,"UI02C_08_en_slab");
        click(&mut a,"Confirm quantities");assert_eq!(a.doc.qto_audit.len(),2);assert_eq!(a.qto.total_mass_kg,dec!(27906));assert_eq!(a.cost.direct_cost_total,dec!(1402.8));capture(&mut a,"UI02C_08_en_slab_confirmed");
    }
    #[test]
    fn actual_wall_slab_rule_orientation_and_cost_preview_roundtrip(){
        let mut a=fixture();let wall=a.doc.entities[0].id;let slab=a.doc.entities[1].id;
        assert_eq!(a.qto.lines.len(),1);let t=&a.qto.measurement_traces[0];
        assert_eq!(t.physical_net_volume_m3,Some(dec!(7.128)));assert_eq!(t.contractual_net_volume_m3,Some(dec!(7.2)));assert_eq!(t.contractual_net_area_m2,Some(dec!(36)));
        assert_eq!(a.qto.total_mass_kg,dec!(14256));assert!(a.qto.geometry_issues.iter().any(|e|e.contains("楼板洞口")));
        assert!(a.qto.lines[0].line_id.contains(&wall.to_string()));
        a.qto_select_opening(wall);capture(&mut a,"08A_wall_legacy");
        let u=&mut a.qto_cost_state.opening;u.draft.rule="net-all".into();u.draft.basis="合成验收：全部贯通洞口按项目计量协议扣除".into();
        let before=a.doc.entities.clone();let rev=a.doc.revision;click(&mut a,"预览计量");assert!(a.qto_rule_valid(),"{:?}",a.qto_cost_state.opening.error);
        let p=a.qto_cost_state.opening.preview.as_ref().unwrap();assert_eq!(p.new.physical_net_volume_m3,Some(dec!(7.128)));assert_eq!(p.new.contractual_net_volume_m3,Some(dec!(7.128)));assert_eq!(p.new.contractual_net_area_m2,Some(dec!(35.64)));assert_eq!(p.new_lines[0].raw_quantity,dec!(7.128));assert_eq!(p.old_cost,dec!(720));assert_eq!(p.new_cost,dec!(712.8));assert_eq!(a.doc.revision,rev);assert_eq!(a.doc.entities,before);capture(&mut a,"08A_wall_preview");
        click(&mut a,"确认计量");assert_eq!(a.doc.qto_audit.len(),1);assert_eq!(a.qto.lines[0].raw_quantity,dec!(7.128));
        a.qto_select_opening(slab);capture(&mut a,"08A_slab_unverified");
        let u=&mut a.qto_cost_state.opening;u.draft.rule="custom-area".into();u.draft.threshold="0.50".into();u.draft.basis="合成验收：楼板施工洞口平面轴向/商业0.50m²阈值，项目假设".into();
        click(&mut a,"预览计量");assert!(a.qto_cost_state.opening.error.as_ref().unwrap().contains("缺少明确 XY"));assert_eq!(a.doc.qto_audit.len(),1);
        click(&mut a,"S-small · XY→Z");click(&mut a,"S-large · XY→Z");
        click(&mut a,"预览计量");assert!(a.qto_rule_valid(),"{:?}",a.qto_cost_state.opening.error);
        let p=a.qto_cost_state.opening.preview.as_ref().unwrap();assert_eq!(p.new.physical_net_volume_m3,Some(dec!(6.825)));assert_eq!(p.new.contractual_net_volume_m3,Some(dec!(6.9)));assert_eq!(p.new.contractual_net_area_m2,Some(dec!(23)));assert_eq!(p.new.openings[0].actual_depth_m,dec!(0.3));assert_eq!(p.new.openings[1].commercial_volume_m3,dec!(0.3));assert_eq!(p.new_cost,dec!(690));capture(&mut a,"08A_slab_preview");
        a.qto_cost_state.opening.draft.threshold="0.7".into();assert!(a.qto_commit_rule().is_err());a.qto_cost_state.opening.draft.threshold="0.50".into();
        click(&mut a,"确认计量");assert_eq!(a.doc.qto_audit.len(),2);assert_eq!(a.qto.lines.len(),2);assert_eq!(a.qto.total_mass_kg,dec!(27906));assert_eq!(a.cost.direct_cost_total,dec!(1402.8));assert!(a.qto.geometry_issues.is_empty());capture(&mut a,"08A_slab_confirmed");
        let previous=a.doc.qto_audit.clone();let archive=pack_ecp_bundle(&a.export_snapshot()).unwrap();a.replace_document(unpack_ecp_bundle(&archive).unwrap().1);assert_eq!(a.doc.qto_audit,previous);assert_eq!(a.qto.total_mass_kg,dec!(27906));assert_eq!(a.qto.lines[1].raw_quantity,dec!(6.9));assert_eq!(a.cost.direct_cost_total,dec!(1402.8));assert!(a.qto.lines[1].line_id.contains(&slab.to_string()));a.switch_module(ModuleId::Qto);a.qto_select_opening(slab);
        // overlap/bounds invalidation must exclude the entire unsupported entity, not double subtract.
        a.doc.entities[1].openings[1].offset_x=FixedLength::from_mm(1000);a.doc.entities[1].openings[1].sill_height=FixedLength::from_mm(1000);a.recompute_all();
        assert_eq!(a.qto.lines.len(),1);assert!(a.qto.geometry_issues.iter().any(|e|e.contains("重叠")));assert_eq!(a.cost.boq_lines.len(),1);capture(&mut a,"08A_overlap_rejected");
        a.doc.entities[0].locked_by=Some("fixture".into());a.qto_select_opening(wall);assert!(a.qto_preview_rule().unwrap_err().contains("锁定"));
    }
    #[test]fn numerical_cad_net_void_composite_and_envelope_validation(){
        let mut a=fixture();let mut e=a.doc.entities[0].clone();e.category=EntityCategory::SketchExtrusion;e.dims=ExactDimension3D::from_mm(1000,1000,100);e.openings.clear();
        e.property_overrides.insert("engcraft.profile.v1".into(),r#"[{"lo":0,"hi":100,"area":[{"exterior":[{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":1000},{"x":0,"y":1000},{"x":0,"y":0}],"interiors":[[{"x":200,"y":200},{"x":200,"y":800},{"x":800,"y":800},{"x":800,"y":200},{"x":200,"y":200}]]}]}]"#.into());
        for (k,v) in [("cad.volume_m3","0.064"),("cad.area_m2","0.64"),("cad.surface_m2","1.92")]{e.property_overrides.insert(k.into(),v.into());}
        let trace=measurement_trace(&e).unwrap();assert_eq!(trace.physical_gross_volume_m3,None);assert_eq!(trace.physical_net_volume_m3,Some(dec!(0.064)));assert_eq!(trace.contractual_net_volume_m3,Some(dec!(0.064)));
        let q=eng_qto::run_qto(&[e.clone()],&a.doc.property_library);assert_eq!(q.lines[0].raw_quantity,dec!(0.064));assert_eq!(q.total_mass_kg,dec!(128));
        a.doc.entities=vec![e.clone()];a.selected_id=Some(e.id);a.recompute_all();a.sidebar.pages[7]=3;capture(&mut a,"08A_CAD_net_profile");
        let mut mixed=e.clone();mixed.openings.push(op("mixed",100,100,0,0));assert!(measurement_trace(&mixed).unwrap_err().contains("重复扣减"));
        e.property_overrides.insert("cad.volume_m3".into(),"0.065".into());let q=eng_qto::run_qto(&[e],&a.doc.property_library);assert!(q.lines.is_empty());assert!(q.geometry_issues[0].contains("缓存数量不一致"));
        let seed=seed::build_seed_project();let q=eng_qto::run_qto(&seed.entities,&seed.property_library);
        assert!(q.geometry_issues.iter().any(|v|v.contains("复合配方尚未逐项确认")));assert!(q.lines.iter().all(|l|l.subitem_rate_override.is_none()));
        let duct=q.measurement_traces.iter().find(|t|t.category=="MepDuct").unwrap();assert_eq!(duct.contractual_net_area_m2,Some(dec!(35.2)));assert!(duct.physical_net_volume_m3.is_none());
        let skid=seed.entities.iter().find(|e|e.category==EntityCategory::MepSkidFrame).unwrap();assert!(!q.lines.iter().any(|l|l.entity_id==skid.id));
    }
}
