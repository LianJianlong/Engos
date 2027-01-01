//! Independent assembly graph and bounded world-Z instance orientation.
//! Never writes design-source entities or QTO/BOQ lines.
use super::*;
use eng_bim::{AssemblyLayout,AssemblyGroupNode,AssemblyOccurrence,AssemblyAuditRecord,AssemblyInstanceDocument};
use eng_constraints::{detect_clashes,valid_spatial_source,ClashPair};
use std::collections::{BTreeMap,BTreeSet};
mod pattern;
mod kernel;
mod clearance;
use pattern::PatternDraft;

#[derive(Clone,Debug)]
pub(crate) struct InstanceState{
    pub mode:bool,selected:Option<Uuid>,group:Option<Uuid>,source:Option<Uuid>,partner:Option<Uuid>,
    name:String,coords:[String;3],turns:u8,face:usize,gap:String,plan:Option<Plan>,pattern:Option<PatternDraft>,kernel:Option<kernel::Draft>,clearance:Option<clearance::Draft>,
    undo:Vec<LayoutChange>,redo:Vec<LayoutChange>,error:Option<String>,cache:std::cell::RefCell<Option<(String,Report)>>,
}
impl Default for InstanceState{
    fn default()->Self{Self{mode:false,selected:None,group:None,source:None,partner:None,name:String::new(),coords:["0".into(),"0".into(),"0".into()],turns:0,face:0,gap:"0".into(),plan:None,pattern:None,kernel:None,clearance:None,undo:vec![],redo:vec![],error:None,cache:Default::default()}}
}
#[derive(Clone,Debug)]
struct LayoutChange{before:AssemblyLayout,after:AssemblyLayout,sources:String}
#[derive(Clone,Debug,serde::Serialize)]
enum Op{Group,MoveGroup,DeleteGroup,Insert,Duplicate,LinearPattern,MirrorY,Move,MoveLinked,Rotate,Rebind,Fix,Suppress,Delete,Mate,ToggleMate(Uuid),DeleteMate(Uuid),KernelFixed,KernelRelease(Uuid)}
impl Op{fn label(&self)->&'static str{match self{Self::Group=>"建立装配组",Self::MoveGroup=>"调整组局部原点",Self::DeleteGroup=>"删除空组",Self::Insert=>"插入源构件实例",Self::Duplicate=>"复制独立实例",Self::LinearPattern=>"独立实例线性阵列",Self::MirrorY=>"对称长方体镜像",Self::Move=>"移动实例",Self::MoveLinked=>"联动平移配合实例",Self::Rotate=>"旋转实例朝向",Self::Rebind=>"更新源版本绑定",Self::Fix=>"切换实例固定",Self::Suppress=>"切换实例抑制",Self::Delete=>"删除实例",Self::Mate=>"建立轴向实例配合",Self::ToggleMate(_)=>"暂停/恢复实例配合",Self::DeleteMate(_)=>"删除实例配合",Self::KernelFixed=>"FreeCAD固定框架配合",Self::KernelRelease(_)=>"释放FreeCAD固定配合"}}}
#[derive(Clone,Debug)]
struct Plan{rev:u32,source:String,input:String,layout:AssemblyLayout,op:Op,selected:Option<Uuid>,group:Option<Uuid>,blockers:Vec<String>,before:Report,after:Report}
#[derive(Clone,Debug,serde::Serialize)]
struct InstanceRow{id:Uuid,source_id:Uuid,name:String,group:Option<Uuid>,local:FixedPoint3D,world:Option<FixedPoint3D>,quarter_turns:u8,source_revision:u32,source_hash:String,status:String,volume_m3:Option<Decimal>}
#[derive(Clone,Debug,Default,serde::Serialize)]
struct Report{
    #[serde(skip)] entities:Vec<EngineeringEntity>,
    rows:Vec<InstanceRow>,issues:BTreeMap<String,String>,mates:BTreeMap<Uuid,String>,clashes:Vec<ClashPair>,
    resolved:usize,suppressed:usize,unique_sources:usize,source_known_volume_m3:Decimal,instance_known_volume_m3:Decimal,unknown_volume_instances:usize,
}
fn sha<T:serde::Serialize>(v:&T)->String{
    eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value(v).expect("serializable assembly data")).expect("serializable assembly data"))
}
fn local_source_hash(e:&EngineeringEntity)->String{
    let mut local=e.clone();local.origin=FixedPoint3D::ORIGIN;
    eng_bundle::model_geometry_sha256(&local)
}
fn source_valid(e:&EngineeringEntity)->Result<(),String>{
    if ["cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|e.property_overrides.get(*k).is_some_and(|v|v=="true")){return Err("源几何无效/陈旧或无法核验原始轮廓".into());}
    let mut local=e.clone();if eng_bim::KernelBrepEvidence::from_entity(e)?.is_some(){local.property_overrides.remove(eng_bim::KERNEL_BREP_KEY);}local.origin=FixedPoint3D::ORIGIN;
    if !valid_spatial_source(&local){return Err("源几何无效/陈旧或无法核验原始轮廓".into());}
    if e.category==EntityCategory::SiteEarthworks||e.is_reference_geometry(){return Err("场地土方/参考网格未验证实例坐标，不能作为本阶段可复用装配实体".into());}
    Ok(())
}
fn materialize(i:&AssemblyOccurrence,l:&AssemblyLayout,sources:&[EngineeringEntity])->Result<EngineeringEntity,String>{
    let mut matched=sources.iter().filter(|e|e.id==i.source_id);
    let e=matched.next().ok_or("源构件不存在")?;
    if matched.next().is_some(){return Err("源构件ID重复，不能选择任一记录代替".into());}
    source_valid(e)?;
    if local_source_hash(e)!=i.source_geometry_sha256{return Err("源几何版本变化，须独立复核并更新绑定".into());}
    let mut e=crate::cad::quarter_turn_instance_shape(e,i.quarter_turns)?;e.id=i.id;e.name=i.name.clone();e.origin=l.world_pose(i)?;e.param_bindings=Default::default();
    e.assembly_group=i.group.map(|g|g.to_string()).unwrap_or("ROOT".into());
    // Occurrence scene is simultaneous assembly; project source schedule is not copied.
    e.time=Default::default();e.locked_by=None;
    // A materialized scene occurrence is not a classified design entity. Keep only
    // trusted geometry payload, not inherited commercial or CAD-feature identity.
    e.classification=TagClassification::Draft;e.property_id=None;e.storey="ASSEMBLY".into();
    e.property_overrides.retain(|k,_|matches!(k.as_str(),"engcraft.profile.v1"|"cad.volume_m3"|"cad.area_m2"|"cad.surface_m2"));
    e.property_overrides.insert("assembly.scene_occurrence".into(),"true".into());
    // Private scene metadata: preserve old zero-turn scene digests, while
    // orientation changes invalidate an imported motion scene even for symmetric boxes.
    e.property_overrides.remove("assembly.scene_quarter_turns");
    if i.quarter_turns!=0{e.property_overrides.insert("assembly.scene_quarter_turns".into(),i.quarter_turns.to_string());}
    if !valid_spatial_source(&e){return Err("实例世界坐标/几何超出验证范围".into());}
    Ok(e)
}
fn report(l:&AssemblyLayout,sources:&[EngineeringEntity])->Report{
    let mut out=Report::default();
    if let Err(e)=l.validate_references(&sources.iter().map(|e|e.id).collect::<Vec<_>>()){
        out.issues.insert("graph".into(),e);return out;
    }
    let mut volumes:BTreeMap<Uuid,Option<Decimal>>=BTreeMap::new();
    for i in &l.instances{
        let mut row=InstanceRow{id:i.id,source_id:i.source_id,name:i.name.clone(),group:i.group,local:i.local_origin,world:l.world_pose(i).ok(),quarter_turns:i.quarter_turns,source_revision:i.source_revision,source_hash:i.source_geometry_sha256.clone(),status:String::new(),volume_m3:None};
        if i.suppressed{row.status="已抑制（不参与当前场景）".into();out.suppressed+=1;}
        else{match materialize(i,l,sources){
            Ok(e)=>{
                row.status="已解析".into();
                let volume=*volumes.entry(i.source_id).or_insert_with(||{
                    let p=spatial_pair(&e,&e);
                    if p.basis==SpatialBasis::BoundsOnly{None}else{Some(p.overlap_volume_m3)}
                });
                row.volume_m3=volume;
                if let Some(v)=volume{out.instance_known_volume_m3+=v;}else{out.unknown_volume_instances+=1;}
                out.entities.push(e);out.resolved+=1;
            }
            Err(e)=>{row.status=format!("待复核：{e}");out.issues.insert(i.id.to_string(),e);}
        }}
        out.rows.push(row);
    }
    out.unique_sources=volumes.len();out.source_known_volume_m3=volumes.values().filter_map(|v|*v).sum();
    out.clashes=detect_clashes(&out.entities);
    for m in &l.mates{
        let id=m.axis.as_ref().map(|r|r.id).unwrap_or_default();
        let status=if m.suppressed{"已暂停".into()}else{
            let get=|id|out.entities.iter().find(|e|e.id==id);
            let r=match (get(m.entity_a_id),get(m.entity_b_id)){(Some(a),Some(b))=>mate_status(a,b,m),_=>Err("活跃配合端点抑制、缺失或源过期".into())};
            match r{Ok(s)=>s,Err(e)=>{out.issues.insert(format!("mate:{id}"),e.clone());format!("待复核：{e}")}}
        };
        out.mates.insert(id,status);
    }
    for j in &l.kernel_joints{
        let status=kernel::check_joint(j,l,sources,&out);
        if let Err(e)=&status{out.issues.insert(format!("kernel:{}",j.id),e.clone());}
        out.mates.insert(j.id,status.unwrap_or_else(|e|format!("待复核：{e}")));
    }
    out
}
fn pair_key(c:&ClashPair)->(Uuid,Uuid){let(a,b)=(c.entity_a_id,c.entity_b_id);if a<b{(a,b)}else{(b,a)}}
fn increased_clash(c:&ClashPair,before:&Report)->bool{
    !before.clashes.iter().any(|b|pair_key(b)==pair_key(c)&&b.basis==c.basis&&b.overlap_volume_m3>=c.overlap_volume_m3)
}
fn validate_audit(doc:&AssemblyInstanceDocument)->Result<(),String>{
    if doc.audit.len()>2048{return Err("实例审计已达容量，请另存受控版本".into());}
    if doc.audit.is_empty(){
        if doc.revision==0&&doc.layout.is_empty(){return Ok(());}
        return Err("装配布局缺少审计记录".into());
    }
    if doc.audit.len() as u32!=doc.revision||doc.audit[0].before_sha256!=sha(&AssemblyLayout::default()){return Err("布局审计版本不连续".into());}
    for (n,a) in doc.audit.iter().enumerate(){
        if a.revision!=n as u32+1||a.input_sha256.len()!=64||a.before_sha256.len()!=64||a.after_sha256.len()!=64||n>0&&a.before_sha256!=doc.audit[n-1].after_sha256{return Err("布局审计摘要断链".into());}
    }
    if doc.audit.last().unwrap().after_sha256!=sha(&doc.layout){return Err("当前布局与审计摘要不符".into());}
    Ok(())
}
fn parse_origin(coords:&[String;3])->Result<FixedPoint3D,String>{
    let mut p=[FixedLength::ZERO;3];
    for (i,s) in coords.iter().enumerate(){
        let d=Decimal::from_str(s.trim()).map_err(|_|"局部坐标须为精确十进制毫米")?;
        if d.abs()>dec!(1000000000){return Err("局部坐标超出±10^9 mm".into());}
        p[i]=FixedLength::from_decimal_mm(d).map_err(|e|e.to_string())?;
        if p[i].to_decimal_mm()!=d{return Err("坐标必须可精确表达为整数纳米".into());}
    }
    Ok(FixedPoint3D{x:p[0],y:p[1],z:p[2]})
}
fn coords_text(p:FixedPoint3D)->String{format!("{} / {} / {} mm",p.x.to_decimal_mm(),p.y.to_decimal_mm(),p.z.to_decimal_mm())}
fn coords_fields(p:FixedPoint3D)->[String;3]{[p.x,p.y,p.z].map(|v|v.to_decimal_mm().to_string())}
fn involved(layout:&AssemblyLayout,id:Uuid)->bool{layout.mates.iter().any(|m|m.entity_a_id==id||m.entity_b_id==id)||layout.kernel_joints.iter().any(|j|j.grounded==id||j.moving==id)}
fn input_signature(s:&InstanceState)->String{sha(&(&s.selected,&s.group,&s.source,&s.partner,&s.name,&s.coords,s.turns,s.face,&s.gap,&s.pattern,s.kernel.as_ref().map(|d|d.signature())))}
fn whole_signature(doc:&ProjectDocument)->String{sha(&(&doc.assembly_instances,&doc.entities))}
fn name(s:&InstanceState)->Result<String,String>{let v=s.name.trim();if v.is_empty()||v.chars().count()>80{return Err("名称须为1–80个字符".into());}Ok(v.into())}

impl EngCraftDesktopApp{
    pub(crate) fn instance_mode(&self)->bool{self.active_module==ModuleId::Assembly&&self.assembly_state.instances.mode}
    pub(crate) fn instance_selected(&self)->Option<Uuid>{let s=&self.assembly_state.instances;if self.instance_pattern_pending()&&self.instance_plan_current(){s.plan.as_ref().and_then(|p|p.selected)}else{s.selected}}
    pub(crate) fn instance_pick(&mut self,id:Uuid){
        if self.clearance_pending(){self.notify("先取消或冻结实例净空检查",true);return;}
        if self.assembly_state.instances.kernel.is_some(){self.notify("先取消或确认FreeCAD固定配合",true);return;}
        if self.assembly_state.instances.plan.as_ref().is_some_and(|p|matches!(p.op,Op::MoveLinked)){self.notify("先取消或确认联动平移预览",true);return;}
        if self.instance_pattern_pending(){self.notify("先取消或确认阵列/镜像",true);return;}
        if let Some(i)=self.doc.assembly_instances.layout.instances.iter().find(|i|i.id==id){
            let s=&mut self.assembly_state.instances;s.selected=Some(id);s.group=i.group;s.source=Some(i.source_id);s.name=i.name.clone();s.coords=coords_fields(i.local_origin);s.turns=i.quarter_turns;s.plan=None;
        }
    }
    fn instance_select_group(&mut self,id:Option<Uuid>){
        if self.clearance_pending(){self.notify("先取消或冻结实例净空检查",true);return;}
        if self.assembly_state.instances.kernel.is_some(){self.notify("先取消或确认FreeCAD固定配合",true);return;}
        if self.assembly_state.instances.plan.as_ref().is_some_and(|p|matches!(p.op,Op::MoveLinked)){self.notify("先取消或确认联动平移预览",true);return;}
        if self.instance_pattern_pending(){self.notify("先取消或确认阵列/镜像",true);return;}
        let s=&mut self.assembly_state.instances;s.group=id;s.plan=None;
        if let Some(g)=self.doc.assembly_instances.layout.groups.iter().find(|g|Some(g.id)==id){s.name=g.name.clone();s.coords=coords_fields(g.local_origin);s.turns=0;}
    }
    fn instance_plan_current(&self)->bool{
        let s=&self.assembly_state.instances;s.plan.as_ref().is_some_and(|p|p.rev==self.doc.revision&&p.source==whole_signature(&self.doc)&&p.input==input_signature(s))
    }
    fn current_instance_report(&self)->Report{
        let key=whole_signature(&self.doc);let cache=&self.assembly_state.instances.cache;
        if let Some((old,r))=cache.borrow().as_ref(){if *old==key{return r.clone();}}
        let mut r=report(&self.doc.assembly_instances.layout,&self.doc.entities);
        if let Err(e)=validate_audit(&self.doc.assembly_instances){
            // Preserve the tree/raw ECP, not a misleading current resolved scene.
            r.issues.insert("audit".into(),e);r.entities.clear();r.clashes.clear();r.resolved=0;r.unique_sources=0;r.unknown_volume_instances=0;r.source_known_volume_m3=Decimal::ZERO;r.instance_known_volume_m3=Decimal::ZERO;
            for row in &mut r.rows{row.status="档案完整性异常，未作为有效实例".into();row.volume_m3=None;}
            for status in r.mates.values_mut(){*status="档案完整性异常，未验证".into();}
        }
        *cache.borrow_mut()=Some((key,r.clone()));r
    }
    pub(crate) fn instance_scene_for_motion(&self)->Result<Vec<EngineeringEntity>,String>{
        let r=self.current_instance_report();
        if !r.issues.is_empty(){return Err("独立装配有未解析/过期来源，先完成实例复核".into())}
        Ok(r.entities)
    }
    pub(crate) fn instance_scene(&self)->Option<Vec<EngineeringEntity>>{
        if !self.instance_mode(){return None;}
        let r=if self.instance_plan_current(){self.assembly_state.instances.plan.as_ref()?.after.clone()}else{self.current_instance_report()};
        let mut scene=r.entities;
        // Presentation only; never change source CAD or authoritative collision geometry.
        for e in &mut scene{
            let mut candidates=r.clashes.iter().filter(|c|c.entity_a_id==e.id||c.entity_b_id==e.id);
            let first=candidates.next();
            if let Some(first)=first{
                let actual=first.basis!=SpatialBasis::BoundsOnly||candidates.any(|c|c.basis!=SpatialBasis::BoundsOnly);
                e.color_hex=if actual{"#dc2626"}else{"#d97706"}.into();
            }
        }
        Some(scene)
    }
    pub(crate) fn kernel_joint_pending(&self)->bool{self.assembly_state.instances.kernel.is_some()}
    pub(crate) fn instance_has_pending_preview(&self)->bool{self.assembly_state.instances.plan.is_some()||self.instance_pattern_pending()||self.assembly_state.instances.kernel.is_some()||self.clearance_pending()}
    pub(crate) fn instance_has_current_preview(&self)->bool{self.instance_mode()&&self.instance_plan_current()}
    pub(crate) fn instance_dispatch(&mut self,action:ViewportAction){
        match action{
            ViewportAction::None=>{},
            ViewportAction::SelectEntity(id)|ViewportAction::EditEntityProperties(id)=>self.instance_pick(id),
            ViewportAction::CancelActiveCommand=>{if self.clearance_pending(){self.cancel_clearance();}else if self.assembly_state.instances.kernel.is_some(){self.cancel_kernel_joint();}else if self.instance_pattern_pending(){self.cancel_instance_pattern();}else{self.assembly_state.instances.plan=None;}}
            _=>self.notify("独立装配实例空间只允许选择、预览与实例操作；编辑源请切回设计构件空间",true),
        }
        self.vp.context_menu_entity=None;
    }
    fn prepare_instance(&mut self,op:Op){
        if self.clearance_pending(){self.notify("先取消或冻结实例净空检查",true);return;}
        if self.assembly_state.instances.kernel.is_some(){self.notify("先取消或确认FreeCAD固定配合",true);return;}
        if self.assembly_state.instances.plan.as_ref().is_some_and(|p|matches!(p.op,Op::MoveLinked))||matches!(op,Op::MoveLinked)&&self.assembly_state.instances.plan.is_some(){self.notify("先取消或确认当前实例预览",true);return;}
        if self.instance_pattern_pending()&&!matches!(op,Op::LinearPattern|Op::MirrorY){self.notify("先取消或确认阵列/镜像",true);return;}
        self.assembly_state.instances.plan=None;self.assembly_state.instances.error=None;
        match self.plan_instance(op){
            Ok(p)=>{self.assembly_state.instances.plan=Some(p);self.vp.fit_next=true;},
            Err(e)=>{self.assembly_state.instances.error=Some(e.clone());self.notify(e,true);}
        }
    }
    fn plan_instance(&self,op:Op)->Result<Plan,String>{
        if self.cad_active(){return Err("先应用或取消CAD草稿".into());}
        if self.doc.revision==u32::MAX{return Err("工程修订已达上限，旧布局保留".into());}
        let doc=&self.doc.assembly_instances;validate_audit(doc)?;
        if doc.audit.len()>=2048{return Err("装配历史达到2048条，不能覆盖旧审计".into());}
        let s=&self.assembly_state.instances;
        let mut l=doc.layout.clone();
        let before=report(&l,&self.doc.entities);
        if before.issues.contains_key("graph"){return Err("布局结构损坏，请先恢复有效版本".into());}
        let ix=||doc.layout.instances.iter().position(|i|Some(i.id)==s.selected).ok_or("请选择独立实例");
        let gx=||doc.layout.groups.iter().position(|g|Some(g.id)==s.group).ok_or("请选择非根装配组");
        let mut selected=s.selected;let mut group=s.group;
        if matches!(&op,Op::Move|Op::MoveLinked|Op::Rotate|Op::Rebind|Op::Fix|Op::Suppress|Op::Delete|Op::Mate)&&s.selected.is_some_and(|id|l.kernel_joints.iter().any(|j|j.grounded==id||j.moving==id)){return Err("须先释放FreeCAD固定配合，再直接调整参与实例".into());}
        if matches!(&op,Op::Mate)&&s.partner.is_some_and(|id|l.kernel_joints.iter().any(|j|j.grounded==id||j.moving==id)){return Err("须先释放FreeCAD固定配合，再建立其他配合".into());}
        match &op{
            Op::Group=>{
                l.group_world(s.group)?;let id=Uuid::new_v4();
                l.groups.push(AssemblyGroupNode{id,name:name(s)?,parent:s.group,local_origin:parse_origin(&s.coords)?});group=Some(id);selected=None;
            }
            Op::MoveGroup=>{
                let i=gx()?;l.groups[i].local_origin=parse_origin(&s.coords)?;selected=None;
            }
            Op::DeleteGroup=>{
                let i=gx()?;let id=l.groups[i].id;
                if l.groups.iter().any(|g|g.parent==Some(id))||l.instances.iter().any(|i|i.group==Some(id)){return Err("组内存在子组或实例，须先清空".into());}
                group=l.groups[i].parent;l.groups.remove(i);selected=None;
            }
            Op::Insert=>{
                let e=self.doc.entities.iter().find(|e|Some(e.id)==s.source).ok_or("请选择源构件")?;
                if e.locked_by.is_some(){return Err("源构件被锁定，不能建立新绑定".into());}
                source_valid(e)?;l.group_world(s.group)?;
                let id=Uuid::new_v4();l.instances.push(AssemblyOccurrence{id,name:name(s)?,group:s.group,source_id:e.id,source_revision:self.doc.revision,source_geometry_sha256:local_source_hash(e),local_origin:parse_origin(&s.coords)?,fixed:false,suppressed:false,quarter_turns:0});selected=Some(id);
            }
            Op::Duplicate=>{
                let mut i=l.instances[ix()?].clone();
                materialize(&i,&l,&self.doc.entities)?;
                if self.doc.entities.iter().any(|e|e.id==i.source_id&&e.locked_by.is_some()){return Err("源被锁定，不能建立新实例".into());}
                i.id=Uuid::new_v4();i.name=name(s)?;i.group=s.group;i.local_origin=parse_origin(&s.coords)?;i.fixed=false;i.suppressed=false;selected=Some(i.id);l.instances.push(i);
            }
            Op::LinearPattern|Op::MirrorY=>{
                let d=s.pattern.as_ref().ok_or("请选择阵列/镜像")?;
                if !pattern::matches_op(d,&op){return Err("阵列/镜像候选类型不一致".into());}
                if self.collaboration_pending().iter().any(|r|*r!="装配事务"){return Err("请先确认或取消其他工作候选".into());}
                let (new,g)=pattern::expand(&self.doc,d,&mut l)?;selected=Some(new);group=g;
            }
            Op::Move=>{
                let i=ix()?;if l.instances[i].fixed{return Err("实例已固定，不能移动".into());}
                materialize(&l.instances[i],&l,&self.doc.entities)?;
                // Move is expressed in target group-local coordinates; group selection
                // is explicit and may change the parent of this instance.
                l.group_world(s.group)?;l.instances[i].group=s.group;l.instances[i].local_origin=parse_origin(&s.coords)?;
            }
            Op::MoveLinked=>{
                if self.collaboration_pending().iter().any(|r|*r!="装配事务"){return Err("请先确认或取消其他工作候选".into());}
                let a=&l.instances[ix()?];
                if a.group!=s.group{return Err("联动平移保留每个实例原父组，不允许改组".into());}
                let delta=parse_origin(&s.coords)?.relative_to(&a.local_origin).map_err(|e|e.to_string())?;
                let mut ids=BTreeSet::from([a.id]);
                // Only active persisted mates propagate. Fixed orientations and every
                // relative world translation remain unchanged; this is not a DOF solver.
                loop{
                    let n=ids.len();
                    for m in l.mates.iter().filter(|m|!m.suppressed){
                        if ids.contains(&m.entity_a_id)||ids.contains(&m.entity_b_id){ids.insert(m.entity_a_id);ids.insert(m.entity_b_id);}
                    }
                    if ids.len()==n{break;}
                }
                if ids.len()<2{return Err("没有活动配合连通实例，请使用单实例移动".into());}
                for m in l.mates.iter().filter(|m|!m.suppressed&&ids.contains(&m.entity_a_id)){
                    let axis=m.axis.as_ref().ok_or("联动仅支持已验证的轴向配合")?;
                    if before.issues.contains_key(&format!("mate:{}",axis.id)){return Err("配合已失效，请先复核后再联动".into());}
                }
                for i in l.instances.iter().filter(|i|ids.contains(&i.id)){
                    if i.fixed||i.suppressed{return Err("联动包含固定或抑制实例，整组拒绝".into());}
                    if self.doc.entities.iter().any(|e|e.id==i.source_id&&e.locked_by.is_some()){return Err("联动包含锁定源，整组拒绝".into());}
                    materialize(i,&l,&self.doc.entities)?;
                }
                for i in l.instances.iter_mut().filter(|i|ids.contains(&i.id)){
                    i.local_origin=i.local_origin.translate(delta.x,delta.y,delta.z).map_err(|e|e.to_string())?;
                    if [i.local_origin.x,i.local_origin.y,i.local_origin.z].iter().any(|v|v.to_decimal_mm().abs()>dec!(1000000000)){return Err("联动局部坐标超界".into());}
                }
            }
            Op::Rotate=>{
                let idx=ix()?;let i=&l.instances[idx];
                if s.turns>3{return Err("实例朝向须为0/90/180/270°".into());}
                if i.fixed||i.suppressed{return Err("固定或抑制实例不可旋转".into());}
                if l.mates.iter().any(|m|!m.suppressed&&(m.entity_a_id==i.id||m.entity_b_id==i.id)){return Err("先暂停活动配合，再调整实例朝向".into());}
                materialize(i,&l,&self.doc.entities)?;
                l.instances[idx].quarter_turns=s.turns;
            }
            Op::Rebind=>{
                let idx=ix()?;let i=&mut l.instances[idx];
                let e=self.doc.entities.iter().find(|e|e.id==i.source_id).ok_or("原源缺失；不能静默换件")?;
                if e.locked_by.is_some(){return Err("源构件被锁定".into());}
                source_valid(e)?;i.source_geometry_sha256=local_source_hash(e);i.source_revision=self.doc.revision;
            }
            Op::Fix=>{let i=ix()?;l.instances[i].fixed=!l.instances[i].fixed;}
            Op::Suppress=>{
                let i=ix()?;if !l.instances[i].suppressed&&l.mates.iter().any(|m|!m.suppressed&&(m.entity_a_id==l.instances[i].id||m.entity_b_id==l.instances[i].id)){return Err("先暂停关联活动配合，再抑制实例".into());}
                l.instances[i].suppressed=!l.instances[i].suppressed;
            }
            Op::Delete=>{
                let i=ix()?;if l.instances[i].fixed{return Err("实例固定，先解除固定".into());}
                if involved(&l,l.instances[i].id){return Err("实例仍被配合引用；先删除对应关系".into());}
                l.instances.remove(i);selected=None;
            }
            Op::Mate=>{
                let i=ix()?;let a=&l.instances[i];if a.fixed||a.suppressed{return Err("实例A固定或抑制".into());}
                let b=l.instances.iter().find(|j|Some(j.id)==s.partner&&j.id!=a.id&&!j.suppressed).ok_or("请选择有效参考实例B")?;
                if s.face>=6{return Err("轴向无效".into());}
                let gap=Decimal::from_str(s.gap.trim()).map_err(|_|"输入非负轴向间隔")?;
                if !(Decimal::ZERO..=dec!(1000000000)).contains(&gap){return Err("间隔超界".into());}
                let g=FixedLength::from_decimal_mm(gap).map_err(|e|e.to_string())?;if g.to_decimal_mm()!=gap{return Err("间隔必须可精确表达为整数纳米".into());}
                let mut aa=materialize(a,&l,&self.doc.entities)?;let bb=materialize(b,&l,&self.doc.entities)?;
                if l.mates.iter().any(|m|m.axis.as_ref().is_some_and(|r|r.face/2==s.face as u8/2)&&((m.entity_a_id==a.id&&m.entity_b_id==b.id)||(m.entity_b_id==a.id&&m.entity_a_id==b.id))){return Err("同对同轴已有关系".into());}
                let axis=s.face/2;let pick=|p:FixedPoint3D|[p.x,p.y,p.z][axis];let x=aa.bbox();let y=bb.bbox();
                let delta=if s.face%2==0{pick(y.max).checked_add(g).and_then(|v|v.checked_sub(pick(x.min)))}else{pick(y.min).checked_sub(g).and_then(|v|v.checked_sub(pick(x.max)))}.map_err(|e|e.to_string())?;
                let mut shift=[FixedLength::ZERO;3];shift[axis]=delta;
                aa.origin=aa.origin.translate(shift[0],shift[1],shift[2]).map_err(|e|e.to_string())?;
                let mate=AxisMate{id:Uuid::new_v4(),face:s.face as u8,gap_mm:gap};
                axis_mate_check(&aa,&bb,&mate)?;
                let parent_world=l.group_world(a.group)?;let local=aa.origin.relative_to(&parent_world).map_err(|e|e.to_string())?;
                let a_id=a.id;let b_id=b.id;let a_name=a.name.clone();let b_name=b.name.clone();
                l.instances[i].local_origin=local;
                l.mates.push(AssemblyMate{entity_a_id:a_id,entity_a_name:a_name,entity_b_id:b_id,entity_b_name:b_name,kind:if gap==Decimal::ZERO{MateKind::Coincident}else{MateKind::Distance},distance_mm:Some(gap),suppressed:false,axis:Some(mate)});
            }
            Op::KernelFixed=>return Err("须真实调用FreeCAD求解".into()),
            Op::KernelRelease(id)=>{let ix=l.kernel_joints.iter().position(|v|v.id==*id).ok_or("固定配合不存在")?;l.kernel_joints.remove(ix);}
            Op::ToggleMate(id)|Op::DeleteMate(id)=>{
                let m=l.mates.iter().position(|m|m.axis.as_ref().is_some_and(|r|r.id==*id)).ok_or("配合已不存在")?;
                if matches!(op,Op::DeleteMate(_)){l.mates.remove(m);}else{l.mates[m].suppressed=!l.mates[m].suppressed;}
            }
        }
        if l==doc.layout{return Err("布局无变化".into());}
        l.validate_references(&self.doc.entities.iter().map(|e|e.id).collect::<Vec<_>>())?;
        let after=report(&l,&self.doc.entities);
        let mut blockers=vec![];
        // Fixed occurrences anchor world positions, even if a parent group is moved.
        for old in doc.layout.instances.iter().filter(|i|i.fixed){
            if let Some(new)=l.instances.iter().find(|i|i.id==old.id){
                if doc.layout.world_pose(old)!=l.world_pose(new){blockers.push(format!("固定实例 {} 的世界坐标会变化",old.name));}
            }
        }
        for joint in &doc.layout.kernel_joints {
            if l.kernel_joints.iter().any(|j|j.id==joint.id){for id in [joint.grounded,joint.moving]{let old=doc.layout.instances.iter().find(|i|i.id==id);let new=l.instances.iter().find(|i|i.id==id);if old.and_then(|i|doc.layout.world_pose(i).ok())!=new.and_then(|i|l.world_pose(i).ok()){blockers.push("固定框架参与实例世界坐标变化；须先释放FreeCAD固定配合".into());}}}
        }
        for(k,v)in &after.issues{if before.issues.get(k)!=Some(v){blockers.push(format!("新引入未解决项：{v}"));}}
        for c in &after.clashes{
            if increased_clash(c,&before){blockers.push(format!("新引入/增加相交或候选：{} ↔ {} · {} · {} m³",c.entity_a_name,c.entity_b_name,c.basis.label(),c.overlap_volume_m3));}
        }
        Ok(Plan{rev:self.doc.revision,source:whole_signature(&self.doc),input:input_signature(s),layout:l,op,selected,group,blockers,before,after})
    }
    fn append_layout(&mut self,layout:AssemblyLayout,action:String,input:String)->Result<(),String>{
        if self.doc.revision==u32::MAX{return Err("工程修订已达上限，旧布局保留".into());}
        validate_audit(&self.doc.assembly_instances)?;
        let d=&mut self.doc.assembly_instances;
        if d.audit.len()>=2048{return Err("装配审计已满".into());}
        let revision=d.revision.checked_add(1).ok_or("装配版本溢出")?;
        let rec=AssemblyAuditRecord{revision,action,input_sha256:input,before_sha256:sha(&d.layout),after_sha256:sha(&layout)};
        d.layout=layout;d.revision=revision;d.audit.push(rec);
        self.invalidate_assembly_review();self.recompute_all();self.vp.fit_next=true;Ok(())
    }
    fn commit_instance(&mut self)->Result<(),String>{
        if !self.instance_plan_current(){return Err("布局、源、输入或修订变化，须重新预览".into());}
        let p=self.assembly_state.instances.plan.clone().ok_or("请选择预览")?;
        if !p.blockers.is_empty(){return Err(format!("未提交：{}",p.blockers.join("；")));}
        let before=self.doc.assembly_instances.layout.clone();
        let h=LayoutChange{before,after:p.layout.clone(),sources:sha(&self.doc.entities)};
        let (action,input)=if matches!(p.op,Op::LinearPattern|Op::MirrorY){
            if self.collaboration_pending().iter().any(|r|*r!="装配事务"){return Err("请先确认或取消其他工作候选".into());}
            let d=self.assembly_state.instances.pattern.as_ref().ok_or("请选择阵列/镜像")?;
            (pattern::audit_action(d),sha(&(&p.source,&p.input)))
        }else if matches!(p.op,Op::KernelFixed){if self.collaboration_pending().iter().any(|r|*r!="装配事务"){return Err("请先确认或取消其他工作候选".into());}(p.op.label().into(),sha(&(&p.source,&p.input,&p.layout.kernel_joints)))}else if matches!(p.op,Op::MoveLinked){
            if self.collaboration_pending().iter().any(|r|*r!="装配事务"){return Err("请先确认或取消其他工作候选".into());}
            (p.op.label().into(),sha(&(&p.source,&p.input)))
        }else{(p.op.label().into(),p.source.clone())};
        self.append_layout(p.layout,action,input)?;
        let s=&mut self.assembly_state.instances;s.plan=None;s.pattern=None;s.kernel=None;s.undo.push(h);s.redo.clear();s.selected=p.selected;s.group=p.group;
        if let Some(i)=self.doc.assembly_instances.layout.instances.iter().find(|i|Some(i.id)==s.selected){
            s.coords=coords_fields(i.local_origin);s.name=i.name.clone();s.source=Some(i.source_id);s.group=i.group;s.turns=i.quarter_turns;
        }
        Ok(())
    }
    pub(crate) fn instance_history(&mut self,redo:bool){
        let r=(||->Result<(),String>{
            let s=&self.assembly_state.instances;
            if s.plan.is_some()||s.pattern.is_some()||s.kernel.is_some()||s.clearance.is_some(){return Err("先取消或确认当前实例预览".into());}
            let h=(if redo{&s.redo}else{&s.undo}).last().ok_or("暂无本会话装配记录")?.clone();
            let(expected,next)=if redo{(&h.before,&h.after)}else{(&h.after,&h.before)};
            if &self.doc.assembly_instances.layout!=expected||sha(&self.doc.entities)!=h.sources{return Err("当前源或布局已经变化，拒绝覆盖后续修改".into());}
            let hash=whole_signature(&self.doc);
            self.append_layout(next.clone(),if redo{"重做"}else{"撤销"}.into(),hash)?;
            let s=&mut self.assembly_state.instances;
            if redo{s.redo.pop();s.undo.push(h);}else{s.undo.pop();s.redo.push(h);}
            s.selected=s.selected.filter(|id|self.doc.assembly_instances.layout.instances.iter().any(|i|i.id==*id));
            s.group=s.group.filter(|id|self.doc.assembly_instances.layout.groups.iter().any(|g|g.id==*id));
            if let Some(i)=self.doc.assembly_instances.layout.instances.iter().find(|i|Some(i.id)==s.selected){s.turns=i.quarter_turns;}
            Ok(())
        })();
        if let Err(e)=r{self.assembly_state.instances.error=Some(e.clone());self.notify(e,true);}
    }
    pub(crate) fn independent_assembly_ready(&self)->Result<(),String>{
        let d=&self.doc.assembly_instances;validate_audit(d)?;
        if self.instance_has_pending_preview(){return Err("先确认或取消独立实例预览".into());}
        let r=report(&d.layout,&self.doc.entities);
        if r.resolved<2{return Err("不足两个有效实例，可明确跳过".into());}
        if !r.issues.is_empty()||!r.clashes.is_empty(){return Err("实例空间存在未解析来源、配合或相交候选，不能标记完成".into());}
        self.clearance_gate()?;Ok(())
    }
    pub(crate) fn instance_review_issues(&self)->Vec<String>{
        let d=&self.doc.assembly_instances;if d.is_empty(){return vec![];}
        let r=self.current_instance_report();let mut result=vec![];
        if let Err(e)=validate_audit(d){result.push(e);}
        result.extend(r.issues.iter().map(|(id,e)|format!("独立实例/配合 {id:.12} · {e}")));
        result.extend(r.clashes.iter().map(|c|format!("独立实例 {} ↔ {} · {} · {} m³",c.entity_a_name,c.entity_b_name,c.basis.label(),c.overlap_volume_m3)));
        if let Err(e)=self.clearance_gate(){result.push(e);}
        result
    }
    pub(crate) fn instance_clearance_report(&mut self){
        let s=&self.assembly_state.instances;let r=self.current_instance_report();
        let a=r.entities.iter().find(|e|Some(e.id)==s.selected);let b=r.entities.iter().find(|e|Some(e.id)==s.partner&&Some(e.id)!=s.selected);
        if let (Some(a),Some(b))=(a,b){let p=spatial_pair(a,b);self.show_report("独立实例净距",format!("{} ↔ {} · {}\n净距或下界 {}mm；相交或上界 {}m³\n{}",a.name,b.name,p.basis.label(),p.clearance_mm,p.overlap_volume_m3,p.detail));}
        else{self.notify("请选择两个有效独立实例 A/B",true);}
    }
    pub(crate) fn instance_interference_report(&mut self){
        let r=self.current_instance_report();let issues=self.instance_review_issues();
        self.show_report("独立实例装配检查",format!("布局R{} · 有效实例 {} · 相交/未证实候选 {} · 未解决项 {}\n{}\n实例同时存在；不等于项目源构件碰撞。",self.doc.assembly_instances.revision,r.resolved,r.clashes.len(),r.issues.len(),issues.join("\n")));
    }
    pub(super) fn export_instances(&mut self){
        if self.clearance_pending(){self.notify("先取消或冻结实例净空检查",true);return;}
        if self.assembly_state.instances.kernel.is_some(){self.notify("先取消或确认FreeCAD固定配合",true);return;}
        if self.instance_pattern_pending(){self.notify("先取消或确认阵列/镜像",true);return;}
        let d=&self.doc.assembly_instances;let r=self.current_instance_report();let digest=whole_signature(&self.doc);
        let data=serde_json::json!({"project":self.doc.project_id,"project_revision":self.doc.revision,"scope":"Independent occurrences, translation and quarter-turn Z orientation anchored at bounding minimum, not project QTO or BOQ; all active occurrences coexist.","source_sha256":digest,"audit_valid":validate_audit(d).is_ok(),"layout":d,"report":r});
        match serde_json::to_vec_pretty(&data){Ok(bytes)=>self.save_export_file(&format!("assembly-instances-r{}-{}.json",d.revision,&digest[..12]),&bytes),Err(e)=>self.notify(e.to_string(),true)}
    }
    pub(crate) fn instance_panel(&mut self,ui:&mut Ui){
        if self.clearance_pending(){self.clearance_panel(ui);return;}
        if self.assembly_state.instances.kernel.is_some(){self.kernel_joint_panel(ui);return;}
        let mut page=if self.sidebar.pages[5]<10{11}else{self.sidebar.pages[5]};
        let nodes=[crate::compact_ui::TreeEntry::new(10,"节点树",SwIcon::TreeAssembly),crate::compact_ui::TreeEntry::new(11,"实例与位姿",SwIcon::TreePart),crate::compact_ui::TreeEntry::new(12,"配合",SwIcon::RuleBolt),crate::compact_ui::TreeEntry::new(13,"事务预览",SwIcon::ProbeSensor),crate::compact_ui::TreeEntry::new(14,"碰撞与计量",SwIcon::CostingBoq),crate::compact_ui::TreeEntry::new(15,"阵列与镜像",SwIcon::LinearPattern)];
        crate::compact_ui::tree(ui,"独立实例",&nodes,&mut page);self.sidebar.pages[5]=page;ui.separator();

        ui.small(crate::localize::tr(ui.ctx(),"独立实例 · 位姿 · 不改变CAD/QTO"));
        let d=self.doc.assembly_instances.clone();let r=self.current_instance_report();
        if let Err(e)=validate_audit(&d){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));}
        ui.horizontal_wrapped(|ui|{
            if crate::icons::action_button(ui,crate::icons::SwIcon::Undo,"撤销实例操作",true,false).clicked(){self.instance_history(false);}
            if crate::icons::action_button(ui,crate::icons::SwIcon::Redo,"重做实例操作",true,false).clicked(){self.instance_history(true);}
            if crate::icons::action_button(ui,crate::icons::SwIcon::ExportArrow,"导出实例装配JSON",true,false).clicked(){self.export_instances();}
        });
        if page==10{
        Self::group_box(ui,crate::localize::tr(ui.ctx(),"1. 稳定装配节点树"),|ui|{
            ui.label(crate::localize::tr_message(ui.ctx(),format!("布局 R{} · {}组 · {}实例 · {}关系",d.revision,d.layout.groups.len(),d.layout.instances.len(),d.layout.mates.len())));
            if ui.selectable_label(self.assembly_state.instances.group.is_none(),crate::localize::tr(ui.ctx(),"根装配坐标 ROOT")).clicked(){self.instance_select_group(None);}
            let mut rows=vec![];tree_rows(&d.layout,None,0,&mut rows,&mut BTreeSet::new(),ui.ctx());
            for (depth,id,is_group,label) in rows{
                ui.horizontal(|ui|{
                    ui.add_space(depth as f32*12.);
                    let state=&self.assembly_state.instances;
                    if ui.selectable_label(if is_group{state.group==Some(id)}else{state.selected==Some(id)},label).clicked(){
                        if is_group{self.instance_select_group(Some(id));}else{self.instance_pick(id);}
                    }
                });
            }
        });
        }
        let mut todo=None;
        if page==11{
        Self::group_box(ui,crate::localize::tr(ui.ctx(),"2. 源、父组、局部位姿（mm）"),|ui|{
            let s=&mut self.assembly_state.instances;
            egui::ComboBox::from_id_salt("inst_group").width(250.).selected_text(crate::localize::tr_message(ui.ctx(),format!("父组/目标组：{}",d.layout.groups.iter().find(|g|Some(g.id)==s.group).map(|g|g.name.as_str()).unwrap_or("ROOT")))).show_ui(ui,|ui|{
                ui.selectable_value(&mut s.group,None,crate::localize::tr(ui.ctx(),"ROOT 全局"));
                for g in &d.layout.groups{ui.selectable_value(&mut s.group,Some(g.id),format!("{} · {:.8}",g.name,g.id.to_string()));}
            });
            egui::ComboBox::from_id_salt("inst_source").width(250.).selected_text(crate::localize::tr_message(ui.ctx(),format!("源：{}",self.doc.entities.iter().find(|e|Some(e.id)==s.source).map(|e|e.name.as_str()).unwrap_or(crate::localize::tr(ui.ctx(),"请选择"))))).show_ui(ui,|ui|{
                for e in &self.doc.entities{ui.selectable_value(&mut s.source,Some(e.id),format!("{} · {:.8}",e.name,e.id.to_string()));}
            });
            Self::inst_field(ui,"名称（新建/复制）",&mut s.name);
            for (i,v) in s.coords.iter_mut().enumerate(){Self::inst_field(ui,["局部 X","局部 Y","局部 Z"][i],v);}
            ui.small(crate::localize::tr(ui.ctx(),"局部坐标锚定旋转后外包最小点"));
            ui.horizontal_wrapped(|ui|{
                ui.label(crate::localize::tr(ui.ctx(),"世界 Z 朝向"));
                for k in 0..4u8{ui.selectable_value(&mut s.turns,k,format!("{}°",u16::from(k)*90));}
            });
            if crate::icons::action_button(ui,crate::icons::SwIcon::Reopen,"预览旋转实例",true,false).clicked(){todo=Some(Op::Rotate);}
            ui.horizontal_wrapped(|ui|{
                for (b,o) in [("预览新组",Op::Group),("预览移动组",Op::MoveGroup),("预览删除空组",Op::DeleteGroup),("预览插入实例",Op::Insert),("预览复制实例",Op::Duplicate),("预览移动实例",Op::Move),("预览联动平移",Op::MoveLinked),("预览更新源绑定",Op::Rebind),("预览固定/解固",Op::Fix),("预览抑制/恢复",Op::Suppress),("预览删除实例",Op::Delete)]{if crate::icons::action_button(ui,match b{"预览新组"=>SwIcon::TreeFolder,"预览移动组"=>SwIcon::Move,"预览删除空组"=>SwIcon::Trash,"预览插入实例"=>SwIcon::InsertComponent,"预览复制实例"=>SwIcon::Copy,"预览移动实例"=>SwIcon::ExplodedView,"预览联动平移"=>SwIcon::AssemblyMates,"预览更新源绑定"=>SwIcon::Chain,"预览固定/解固"=>SwIcon::Lock,"预览抑制/恢复"=>SwIcon::EyeHidden,_=>SwIcon::ClearX},b,true,false).clicked(){todo=Some(o);}}
            });
        });
        }
        if page==12{
        if crate::icons::action_button(ui,SwIcon::PartKernelSolid,"FreeCAD固定框架配合",true,false).clicked(){self.begin_kernel_joint();if self.assembly_state.instances.kernel.is_some(){return;}}
        for j in &d.layout.kernel_joints{ui.label(format!("FreeCAD {} · {} · {}",j.backend_version,&j.grounded.to_string()[..8],&j.moving.to_string()[..8]));ui.small(crate::localize::tr_message(ui.ctx(),r.mates.get(&j.id).map(String::as_str).unwrap_or("待复核")));if !j.verified_prior.is_empty(){ui.small(format!("{} {}",crate::localize::tr(ui.ctx(),"历史同次实算固定关系"),j.verified_prior.len()+1));}if crate::icons::action_button_target(ui,SwIcon::Trash,"释放FreeCAD固定配合",&j.id.to_string(),"",true,false).clicked(){todo=Some(Op::KernelRelease(j.id));}}
        Self::group_box(ui,crate::localize::tr(ui.ctx(),"3. 实例相对面配合"),|ui|{
            let s=&mut self.assembly_state.instances;
            ui.label(format!("A：{}",d.layout.instances.iter().find(|i|Some(i.id)==s.selected).map(|i|i.name.as_str()).unwrap_or(crate::localize::tr(ui.ctx(),"请选择实例"))));
            egui::ComboBox::from_id_salt("inst_partner").selected_text(format!("B：{}",d.layout.instances.iter().find(|i|Some(i.id)==s.partner).map(|i|i.name.as_str()).unwrap_or(crate::localize::tr(ui.ctx(),"请选择")))).show_ui(ui,|ui|for i in &d.layout.instances{if Some(i.id)!=s.selected{ui.selectable_value(&mut s.partner,Some(i.id),format!("{} · {:.8}",i.name,i.id.to_string()));}});
            ui.horizontal(|ui|for(i,label)in ["+X","−X","+Y","−Y","+Z","−Z"].iter().enumerate(){ui.selectable_value(&mut s.face,i,*label);});
            Self::inst_field(ui,"真实轴向间隔 mm",&mut s.gap);
            if crate::icons::action_button(ui,crate::icons::SwIcon::AssemblyMates,"预览实例轴向配合",true,false).clicked(){todo=Some(Op::Mate);}
            for m in &d.layout.mates{if let Some(axis)=&m.axis{
                ui.label(format!("{} ↔ {} · {}mm · ID {:.8}",m.entity_a_name,m.entity_b_name,axis.gap_mm,axis.id.to_string()));
                ui.small(crate::localize::tr_message(ui.ctx(),r.mates.get(&axis.id).map(String::as_str).unwrap_or("待复核")));
                ui.horizontal_wrapped(|ui|{if crate::icons::action_button(ui,if m.suppressed{SwIcon::Play}else{SwIcon::EyeHidden},if m.suppressed{"预览恢复"}else{"预览暂停"},true,false).clicked(){todo=Some(Op::ToggleMate(axis.id));}if crate::icons::action_button(ui,crate::icons::SwIcon::Trash,"预览删除关系",true,false).clicked(){todo=Some(Op::DeleteMate(axis.id));}});
            }}
        });
        }
        if page==15{todo=self.pattern_panel(ui);}
        if let Some(op)=todo{self.prepare_instance(op);if self.assembly_state.instances.plan.is_some(){page=13;self.sidebar.pages[5]=13;}}
        if let Some(e)=&self.assembly_state.instances.error{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));}
        let mut confirm=false;let mut cancel=false;
        if let Some(p)=&self.assembly_state.instances.plan{
            let current=self.instance_plan_current();
            if page==13{
            Self::group_box(ui,crate::localize::tr(ui.ctx(),"4. 实例事务预览（尚未提交）"),|ui|{
                ui.strong(crate::localize::tr(ui.ctx(),p.op.label()));ui.small(crate::localize::tr_message(ui.ctx(),format!("输入SHA {}…",&p.source[..12])));
                if let Some(d)=&self.assembly_state.instances.pattern{pattern::preview_details(ui,d,p);}
                ui.label(crate::localize::tr_message(ui.ctx(),format!("有效实例 {} → {} · 干涉/候选 {} → {}",p.before.resolved,p.after.resolved,p.before.clashes.len(),p.after.clashes.len())));
                ui.label(crate::localize::tr_message(ui.ctx(),format!("实例已知模型体积 {} → {} m³（不入项目BOQ）",p.before.instance_known_volume_m3.round_dp(6),p.after.instance_known_volume_m3.round_dp(6))));
                if let Some(g)=p.layout.groups.iter().find(|g|Some(g.id)==p.group){ui.small(crate::localize::tr_message(ui.ctx(),format!("组 {} 局部 {} | 世界 {}",g.name,coords_text(g.local_origin),p.layout.group_world(Some(g.id)).map(coords_text).unwrap_or_else(|_|crate::localize::tr(ui.ctx(),"无效").into()))));}
                if let Some(row)=p.after.rows.iter().find(|i|Some(i.id)==p.selected){ui.small(crate::localize::tr_message(ui.ctx(),format!("候选局部 {} | 世界 {}",coords_text(row.local),row.world.map(coords_text).unwrap_or_else(||crate::localize::tr(ui.ctx(),"无效").into()))));ui.label(crate::localize::tr_message(ui.ctx(),format!("世界 Z 朝向 {}°",u16::from(row.quarter_turns)*90)));}
                if matches!(p.op,Op::MoveLinked){
                    ui.label(crate::localize::tr(ui.ctx(),"活动配合连通实例同位移，父组与方向不变"));
                    for row in &p.after.rows{if let Some(old)=p.before.rows.iter().find(|r|r.id==row.id){if old.world!=row.world{
                        ui.small(format!("{} | {} → {}",row.name,old.world.map(coords_text).unwrap_or_default(),row.world.map(coords_text).unwrap_or_default()));
                    }}}
                }
                if !p.after.clashes.is_empty(){ui.small(crate::localize::tr(ui.ctx(),"红色相交；橙色未证实候选；蓝色为当前选择。"));}
                for b in p.blockers.iter().filter(|b|!b.starts_with("新引入/增加相交或候选：")){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),b));}
                for c in p.after.clashes.iter().filter(|c|increased_clash(c,&p.before)){
                    // Render typed names and basis independently; names may contain the same
                    // separators as diagnostics and may never be parsed/translated.
                    ui.colored_label(SW_ERR,format!("{}：{} ↔ {} · {} · {} m³",crate::localize::tr(ui.ctx(),"新增/增加相交或候选"),c.entity_a_name,c.entity_b_name,crate::localize::tr(ui.ctx(),c.basis.label()),c.overlap_volume_m3));
                }
                if !current{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),if self.instance_pattern_pending(){"阵列/镜像基准或输入变化；源变更须取消重选"}else{"来源或输入过期，请重新预览"}));}
                ui.horizontal_wrapped(|ui|{confirm=crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"确认实例事务",current&&p.blockers.is_empty(),false).clicked();cancel=crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消实例预览",true,false).clicked();});
            });
            }
        }
        if cancel{if self.instance_pattern_pending(){self.cancel_instance_pattern();}else{self.assembly_state.instances.plan=None;self.assembly_state.instances.error=None;self.vp.fit_next=true;self.sidebar.pages[5]=11;}}
        if confirm{if let Err(e)=self.commit_instance(){self.assembly_state.instances.error=Some(e.clone());self.notify(e,true);}else{self.sidebar.pages[5]=11;}}
        if page==14{
        self.clearance_action_ui(ui);
        Self::group_box(ui,crate::localize::tr(ui.ctx(),"5. 当前实例场景与工程计量边界"),|ui|{
            ui.label(crate::localize::tr_message(ui.ctx(),format!("有效 {} / 抑制 {} · 独立源 {} · 未知实体量 {}",r.resolved,r.suppressed,r.unique_sources,r.unknown_volume_instances)));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("按源去重的已知几何量 {} m³",r.source_known_volume_m3.round_dp(6))));
            ui.label(crate::localize::tr_message(ui.ctx(),format!("按实例计数的已知几何量 {} m³",r.instance_known_volume_m3.round_dp(6))));
            ui.small(crate::localize::tr(ui.ctx(),"只统计可核实体几何，不是NRM2/BOQ；原设计源及项目算量/算价不变。"));
            for (id,e) in &r.issues{ui.colored_label(SW_ERR,format!("{id:.8} · {e}"));}
            ui.label(crate::localize::tr_message(ui.ctx(),format!("当前相交/未证实候选 {} 对（实例同时存在）",r.clashes.len())));
            for c in r.clashes.iter().take(6){ui.colored_label(SW_ERR,format!("{} × {} · {} · {} m³",c.entity_a_name,c.entity_b_name,crate::localize::tr(ui.ctx(),c.basis.label()),c.overlap_volume_m3));}
            for row in r.rows.iter().filter(|row|Some(row.id)==self.assembly_state.instances.selected){
                ui.separator();ui.label(crate::localize::tr_message(ui.ctx(),format!("{} · ID {:.8} · 源 {:.8} R{}",row.name,row.id.to_string(),row.source_id.to_string(),row.source_revision)));
                ui.label(crate::localize::tr_message(ui.ctx(),format!("局部 {} | 世界 {}",coords_text(row.local),row.world.map(coords_text).unwrap_or_else(||crate::localize::tr(ui.ctx(),"无效").into()))));
                ui.label(crate::localize::tr_message(ui.ctx(),format!("世界 Z 朝向 {}°",u16::from(row.quarter_turns)*90)));
                ui.small(crate::localize::tr_message(ui.ctx(),format!("{} · 源几何SHA {:.12}",crate::localize::tr_message(ui.ctx(),&row.status),row.source_hash)));
            }
        });
        }
    }
    fn inst_field(ui:&mut Ui,label:&str,value:&mut String){ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),label));ui.add(egui::TextEdit::singleline(value).desired_width(135.));});}
}
fn tree_rows(l:&AssemblyLayout,parent:Option<Uuid>,depth:usize,out:&mut Vec<(usize,Uuid,bool,String)>,seen:&mut BTreeSet<Uuid>,ctx:&egui::Context){
    if depth>64{return;}
    for g in l.groups.iter().filter(|g|g.parent==parent){if seen.insert(g.id){out.push((depth,g.id,true,crate::localize::tr_message(ctx,format!("组 {} · {:.8}",g.name,g.id.to_string()))));tree_rows(l,Some(g.id),depth+1,out,seen,ctx);}}
    for i in l.instances.iter().filter(|i|i.group==parent){out.push((depth,i.id,false,format!("{} {}{}{} · {:.8}",if crate::localize::english(ctx){"Instance"}else{"实例"},i.name,if i.fixed{crate::localize::tr(ctx," [固定]")}else{""},if i.suppressed{crate::localize::tr(ctx," [抑制]")}else{""},i.id.to_string())));}
}

#[cfg(test)]
mod tests{
    use super::*;
    fn source()->EngineeringEntity{
        let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::new_v4();e.name="合成1m³源构件".into();e.category=EntityCategory::BimSlab;
        e.origin=FixedPoint3D::from_mm(10000,5000,0);e.dims=ExactDimension3D::from_mm(1000,1000,1000);
        e.cylinder=None;e.openings.clear();e.property_overrides.clear();e.param_bindings=Default::default();e.locked_by=None;e
    }
    pub(super) fn app()->EngCraftDesktopApp{
        let mut a=EngCraftDesktopApp::blank();a.doc.entities.push(source());a.recompute_all();a.switch_module(ModuleId::Assembly);a.assembly_state.instances.mode=true;a
    }
    pub(super) fn fields(a:&mut EngCraftDesktopApp,name:&str,x:&str,y:&str,z:&str){
        let s=&mut a.assembly_state.instances;s.name=name.into();s.coords=[x.into(),y.into(),z.into()];
    }
    pub(super) fn click(a:&mut EngCraftDesktopApp,label:&str){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1700.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.assembly_panel(ui));});
        let _=run(a,vec![]);let out=run(a,vec![]);
        let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing control {label}"));
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    pub(super) fn capture(a:&mut EngCraftDesktopApp,name:&str){
        let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE")else{return};
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);ctx.set_pixels_per_point(1.);
        let (ww,hh,side)=if name.starts_with("06C")||name.starts_with("R03") {(1440.,1100.,276.)}else{(1920.,1500.,660.)};
        let render=|a:&mut EngCraftDesktopApp|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(ww,hh))),..Default::default()},|ctx|{
            a.top_bar(ctx);
            egui::SidePanel::left("instance-capture").exact_width(side).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|a.assembly_panel(ui));});
            egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx,|ui|{
                let items=a.instance_scene().unwrap_or_default();
                ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),if a.instance_has_current_preview(){"独立实例预览（未提交；源几何不变）"}else{"独立实例装配空间（不计入项目BOQ）"}));
                let selected=a.instance_selected();
                show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,&items,&a.hidden_ids,&a.transparent_ids,items.len(),selected,None,None,None,None,true);
            });
        });
        for _ in 0..10{let _=render(a);}let out=render(a);
        let mesh=ctx.tessellate(out.shapes,out.pixels_per_point);let font=ctx.fonts(|f|f.image());
        let pixels:Vec<u8>=font.srgba_pixels(None).flat_map(|c|c.to_array()).collect();
        let meshes:Vec<_>=mesh.into_iter().map(|m|{
            let egui::epaint::Primitive::Mesh(v)=m.primitive else{panic!("capture requires vector mesh");};
            assert_eq!(v.texture_id,egui::TextureId::Managed(0));let vertices:Vec<_>=v.vertices.iter().map(|v|serde_json::json!([v.pos.x,v.pos.y,v.uv.x,v.uv.y,v.color.to_array()])).collect();
            serde_json::json!({"clip":[m.clip_rect.min.x,m.clip_rect.min.y,m.clip_rect.max.x,m.clip_rect.max.y],"vertices":vertices,"indices":v.indices})
        }).collect();let dir=std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();std::fs::write(dir.join(format!("{name}.rgba")),pixels).unwrap();
        std::fs::write(dir.join(format!("{name}.json")),serde_json::to_vec(&serde_json::json!({"size":[ww as u32,hh as u32],"atlas_size":font.size,"meshes":meshes})).unwrap()).unwrap();
    }
    pub(super) fn commit(a:&mut EngCraftDesktopApp,label:&str){
        click(a,if label=="预览实例轴向配合"{"配合"}else{"实例与位姿"});click(a,label);let plan=a.assembly_state.instances.plan.as_ref().unwrap_or_else(||panic!("no plan: {:?}",a.assembly_state.instances.error));
        assert!(plan.blockers.is_empty(),"{:?}",plan.blockers);
        click(a,"确认实例事务");assert!(a.assembly_state.instances.plan.is_none());
    }
    #[test]
    fn assembly_i18n_actual_instance_transaction(){
        let mut a=app();let source=a.doc.entities[0].clone();let qto=serde_json::to_value(&a.qto).unwrap();
        a.assembly_state.instances.source=Some(source.id);fields(&mut a,"原样实例 A","100","0","0");
        click(&mut a,"预览插入实例");assert!(a.doc.assembly_instances.layout.instances.is_empty());
        capture(&mut a,"UI02B_06_zh_preview");let before=serde_json::to_value(&a.doc).unwrap();
        a.ui_lang=UiLang::EnUs;assert_eq!(serde_json::to_value(&a.doc).unwrap(),before);
        capture(&mut a,"UI02B_06_en_preview");click(&mut a,"Confirm instance transaction");
        assert_eq!(a.doc.assembly_instances.layout.instances.len(),1);
        assert_eq!(a.doc.assembly_instances.layout.instances[0].name,"原样实例 A");
        let pose=a.current_instance_report().entities[0].origin;assert_eq!(pose.x.to_decimal_mm(),dec!(100));assert_eq!(a.doc.entities,vec![source]);
        assert_eq!(serde_json::to_value(&a.qto).unwrap(),qto);
        fields(&mut a,"Copy B","1300","0","0");click(&mut a,"Preview duplicate");click(&mut a,"Confirm instance transaction");
        let r=a.current_instance_report();assert_eq!(r.resolved,2);assert_eq!(r.source_known_volume_m3,dec!(1));assert_eq!(r.instance_known_volume_m3,dec!(2));assert!(r.clashes.is_empty());assert_eq!(serde_json::to_value(&a.qto).unwrap(),qto);
        a.sidebar.pages[5]=14;capture(&mut a,"UI02B_06_en_quantity");
    }
    #[test]
    fn actual_nested_group_occurrence_pose_mate_and_source_quantity_unchanged(){
        let mut a=app();let source=a.doc.entities[0].clone();let qto=serde_json::to_value(&a.qto).unwrap();
        assert!(a.instance_scene().unwrap().is_empty());assert!(a.doc.assembly_instances.is_empty());
        capture(&mut a,"06B_blank");
        fields(&mut a,"G1 父组","1000","0","0");commit(&mut a,"预览新组");
        let g1=a.assembly_state.instances.group.unwrap();
        fields(&mut a,"G2 子组","2000","0","0");commit(&mut a,"预览新组");
        let g2=a.assembly_state.instances.group.unwrap();assert_eq!(a.doc.assembly_instances.layout.groups[1].parent,Some(g1));
        a.assembly_state.instances.source=Some(source.id);
        fields(&mut a,"A 独立实例","100","0","0");
        click(&mut a,"预览插入实例");assert!(a.doc.assembly_instances.layout.instances.is_empty());assert_eq!(a.instance_scene().unwrap()[0].origin.x.to_decimal_mm(),dec!(3100));capture(&mut a,"06B_insert_preview");
        click(&mut a,"确认实例事务");let ai=a.instance_selected().unwrap();assert_eq!(a.doc.assembly_instances.layout.instances[0].group,Some(g2));
        fields(&mut a,"B 复制实例","1300","0","0");commit(&mut a,"预览复制实例");let bi=a.instance_selected().unwrap();assert_ne!(ai,bi);assert_ne!(bi,source.id);
        let r=a.current_instance_report();assert_eq!(r.resolved,2);assert_eq!(r.unique_sources,1);assert_eq!(r.source_known_volume_m3,dec!(1));assert_eq!(r.instance_known_volume_m3,dec!(2));assert!(r.clashes.is_empty());assert_eq!(r.entities[1].origin.x.to_decimal_mm(),dec!(4300));assert_eq!(a.doc.entities,vec![source.clone()]);assert_eq!(serde_json::to_value(&a.qto).unwrap(),qto);
        capture(&mut a,"06B_duplicate_committed");
        // True mate in instance context: A stationary, B moved on +X to gap125.25.
        a.assembly_state.instances.partner=Some(ai);a.assembly_state.instances.gap="125.25".into();commit(&mut a,"预览实例轴向配合");
        let r=a.current_instance_report();let mate=a.doc.assembly_instances.layout.mates[0].clone();
        assert_eq!(r.entities[0].origin.x.to_decimal_mm(),dec!(3100));assert_eq!(r.entities[1].origin.x.to_decimal_mm(),dec!(4225.25));assert_eq!(a.doc.assembly_instances.layout.instances[1].local_origin.x.to_decimal_mm(),dec!(1225.25));
        assert!(r.mates.values().any(|v|v.contains("125.25")));capture(&mut a,"06B_mate");
        let mateid=mate.axis.as_ref().unwrap().id;
        a.context_history(false);assert!(a.doc.assembly_instances.layout.mates.is_empty());assert_eq!(a.current_instance_report().entities[1].origin.x.to_decimal_mm(),dec!(4300));
        a.context_history(true);assert_eq!(a.doc.assembly_instances.layout.mates[0].axis.as_ref().unwrap().id,mateid);
        assert!(validate_audit(&a.doc.assembly_instances).is_ok());
        // Fixed occurrence anchors parent group pose.
        a.instance_pick(ai);commit(&mut a,"预览固定/解固");
        a.instance_select_group(Some(g1));fields(&mut a,"G1","5000","0","0");click(&mut a,"实例与位姿");click(&mut a,"预览移动组");
        assert!(a.assembly_state.instances.plan.as_ref().unwrap().blockers.iter().any(|s|s.contains("固定实例")));
        let before=a.doc.assembly_instances.clone();assert!(a.commit_instance().is_err());assert_eq!(a.doc.assembly_instances,before);
        a.instance_pick(bi);a.assembly_state.instances.group=Some(g2);fields(&mut a,"B","200","0","0");
        click(&mut a,"实例与位姿");click(&mut a,"预览移动实例");assert!(a.assembly_state.instances.plan.as_ref().unwrap().blockers.iter().any(|s|s.contains("相交")||s.contains("间隔")));
        capture(&mut a,"06B_conflict");click(&mut a,"取消实例预览");assert_eq!(a.doc.entities,vec![source.clone()]);
        let saved=pack_ecp_bundle(&a.export_snapshot()).unwrap();a.replace_document(unpack_ecp_bundle(&saved).unwrap().1);
        assert_eq!(a.doc.assembly_instances.layout.instances.len(),2);assert_eq!(a.doc.assembly_instances.layout.mates[0].axis.as_ref().unwrap().id,mateid);assert!(validate_audit(&a.doc.assembly_instances).is_ok());
        a.switch_module(ModuleId::Assembly);assert!(a.instance_mode());a.instance_pick(bi);
        // Source origin is not the instance pose: changing only source world origin leaves local shape binding valid.
        a.doc.entities[0].origin.x=FixedLength::from_mm(10200);assert_eq!(a.current_instance_report().entities[1].origin.x.to_decimal_mm(),dec!(4225.25));
        // Source shape changes cannot silently move or resize either instance.
        a.doc.entities[0].dims.height=FixedLength::from_mm(1200);
        let r=a.current_instance_report();assert_eq!(r.resolved,0);assert_eq!(r.issues.len(),3);
        capture(&mut a,"06B_source_stale");
        assert!(a.independent_assembly_ready().is_err());
        a.prepare_instance(Op::ToggleMate(mateid));a.commit_instance().unwrap();
        a.instance_pick(ai);a.prepare_instance(Op::Rebind);a.commit_instance().unwrap();assert_eq!(a.current_instance_report().resolved,1);
        a.instance_pick(bi);a.prepare_instance(Op::Rebind);a.commit_instance().unwrap();let r=a.current_instance_report();assert_eq!(r.resolved,2);assert_eq!(r.instance_known_volume_m3,dec!(2.4));
        assert_eq!(a.doc.entities.len(),1);
        let dir=std::env::temp_dir().join(format!("engos-06b-{}",Uuid::new_v4()));a.export_dir=dir.clone();let sha=whole_signature(&a.doc);a.export_instances();
        let v:serde_json::Value=serde_json::from_slice(&std::fs::read(dir.join(format!("assembly-instances-r{}-{}.json",a.doc.assembly_instances.revision,&sha[..12]))).unwrap()).unwrap();assert_eq!(v["source_sha256"],sha);assert_eq!(v["report"]["resolved"],2);assert_eq!(v["audit_valid"],true);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn r17e_real_icon_hover_shift_option_release(){
        let mut a=app();a.sidebar.pages[5]=11;
        let doc=serde_json::to_value(&a.doc).unwrap();
        for en in [false,true]{
            a.ui_lang=if en{UiLang::EnUs}else{UiLang::ZhCn};let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::localize::set_context(&ctx,a.ui_lang);
            let mut time=0.;let mut frame=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>,modifiers:egui::Modifiers|{time+=0.7;ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1700.))),events,modifiers,time:Some(time),..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.assembly_panel(ui));})};
            let labels=|o:egui::FullOutput|o.shapes.into_iter().filter_map(|s|match s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
            for _ in 0..4{let _=frame(&mut a,vec![],Default::default());}
            let title=if en{"Preview linked translation"}else{"预览联动平移"};assert!(!labels(frame(&mut a,vec![],Default::default())).contains(&title.into()));
            let p=crate::action_help::test_position(&ctx,"预览联动平移").unwrap();let _=frame(&mut a,vec![egui::Event::PointerMoved(p)],Default::default());
            for _ in 0..4{let _=frame(&mut a,vec![],Default::default());}
            let l=labels(frame(&mut a,vec![],Default::default()));assert!(l.contains(&title.into()));assert!(!l.contains(&(if en{"How to use"}else{"操作指南"}).into()));
            let mods=egui::Modifiers{alt:en,shift:!en,..Default::default()};for _ in 0..4{let _=frame(&mut a,vec![],mods);}
            let l=labels(frame(&mut a,vec![],mods));for h in if en{["Function","How to use","Example"]}else{["功能","操作指南","功能示例"]}{assert!(l.contains(&h.into()),"missing {h}: {l:?}");}
            let h=crate::action_help::lookup("预览联动平移",en).unwrap();for key in [h.function,h.steps,h.example]{assert!(l.contains(&key.into()),"missing detail: {key}");}
            let l=labels(frame(&mut a,vec![],Default::default()));assert!(!l.contains(&(if en{"How to use"}else{"操作指南"}).into()));
        }
        assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);assert!(a.assembly_state.instances.plan.is_none());
    }
    #[test]
    fn r17e_actual_linked_translation_cross_group_conflict_reopen(){
        let mut a=app();let source=a.doc.entities[0].clone();let q=serde_json::to_value(&a.qto).unwrap();
        fields(&mut a,"Parent A","1000","0","0");commit(&mut a,"预览新组");let ga=a.assembly_state.instances.group.unwrap();
        a.assembly_state.instances.source=Some(source.id);fields(&mut a,"A","0","0","0");commit(&mut a,"预览插入实例");let ai=a.instance_selected().unwrap();
        a.instance_select_group(None);fields(&mut a,"Parent B","2000","0","0");commit(&mut a,"预览新组");let gb=a.assembly_state.instances.group.unwrap();
        a.assembly_state.instances.source=Some(source.id);fields(&mut a,"B","250","0","0");commit(&mut a,"预览插入实例");let bi=a.instance_selected().unwrap();
        a.assembly_state.instances.partner=Some(ai);a.assembly_state.instances.gap="125".into();commit(&mut a,"预览实例轴向配合");
        a.instance_select_group(None);a.assembly_state.instances.source=Some(source.id);fields(&mut a,"C","3250","0","0");commit(&mut a,"预览插入实例");let ci=a.instance_selected().unwrap();
        a.assembly_state.instances.partner=Some(bi);a.assembly_state.instances.gap="125".into();commit(&mut a,"预览实例轴向配合");
        a.instance_select_group(None);a.assembly_state.instances.source=Some(source.id);fields(&mut a,"Obstacle","7375","0","0");commit(&mut a,"预览插入实例");let oi=a.instance_selected().unwrap();
        a.r17e_test_import_static_scene();let motion=a.doc.imported_motion.clone();
        let old=a.doc.assembly_instances.clone();let orig=a.instance_scene_for_motion().unwrap();
        let pos=|es:&[EngineeringEntity],id|es.iter().find(|e|e.id==id).unwrap().origin.x.to_decimal_mm();
        assert_eq!([pos(&orig,ai),pos(&orig,bi),pos(&orig,ci),pos(&orig,oi)],[dec!(1000),dec!(2125),dec!(3250),dec!(7375)]);
        a.instance_pick(ai);fields(&mut a,"A","2000","0","0");click(&mut a,"实例与位姿");click(&mut a,"预览移动实例");
        assert!(!a.assembly_state.instances.plan.as_ref().unwrap().blockers.is_empty());assert!(a.commit_instance().is_err());assert_eq!(a.doc.assembly_instances,old);capture(&mut a,"R17E_zh_existing_single_block");click(&mut a,"取消实例预览");
        click(&mut a,"实例与位姿");click(&mut a,"预览联动平移");let p=a.assembly_state.instances.plan.as_ref().unwrap();assert!(p.blockers.is_empty(),"{:?}",p.blockers);assert_eq!([pos(&p.after.entities,ai),pos(&p.after.entities,bi),pos(&p.after.entities,ci),pos(&p.after.entities,oi)],[dec!(3000),dec!(4125),dec!(5250),dec!(7375)]);assert_eq!(a.doc.assembly_instances,old);capture(&mut a,"R17E_zh_linked_preview");
        click(&mut a,"取消实例预览");assert_eq!(a.doc.assembly_instances,old);click(&mut a,"实例与位姿");click(&mut a,"预览联动平移");
        a.assembly_state.instances.coords[0]="2001".into();assert!(a.commit_instance().is_err());assert_eq!(a.doc.assembly_instances,old);click(&mut a,"取消实例预览");
        a.assembly_state.instances.coords[0]="2000".into();a.doc.workflow.steps[6]=eng_bundle::StepStatus::Done;click(&mut a,"实例与位姿");click(&mut a,"预览联动平移");click(&mut a,"确认实例事务");
        let current=a.doc.assembly_instances.clone();let es=a.instance_scene_for_motion().unwrap();assert_eq!([pos(&es,ai),pos(&es,bi),pos(&es,ci),pos(&es,oi)],[dec!(3000),dec!(4125),dec!(5250),dec!(7375)]);assert_eq!(current.layout.mates,old.layout.mates);assert_eq!(current.layout.groups,old.layout.groups);assert_eq!(current.layout.instances[0].group,Some(ga));assert_eq!(current.layout.instances[1].group,Some(gb));assert_eq!(a.doc.entities,vec![source.clone()]);assert_eq!(serde_json::to_value(&a.qto).unwrap(),q);assert_eq!(a.doc.workflow.steps[6],eng_bundle::StepStatus::Pending);assert!(a.independent_assembly_ready().is_ok());assert_eq!(a.doc.imported_motion,motion);a.r17e_test_assert_motion_stale();
        a.ui_lang=UiLang::EnUs;a.sidebar.pages[5]=12;capture(&mut a,"R17E_en_committed_mates");a.ui_lang=UiLang::ZhCn;
        a.context_history(false);assert_eq!(a.doc.assembly_instances.layout,old.layout);a.context_history(true);assert_eq!(a.doc.assembly_instances.layout,current.layout);
        let packed=pack_ecp_bundle(&a.export_snapshot()).unwrap();a.replace_document(unpack_ecp_bundle(&packed).unwrap().1);a.switch_module(ModuleId::Assembly);assert_eq!(a.doc.assembly_instances.layout,current.layout);assert!(validate_audit(&a.doc.assembly_instances).is_ok());
        a.instance_pick(ai);fields(&mut a,"A","4000","0","0");click(&mut a,"实例与位姿");click(&mut a,"预览联动平移");let p=a.assembly_state.instances.plan.as_ref().unwrap();assert!(!p.blockers.is_empty());assert!(p.after.clashes.iter().any(|c|c.overlap_volume_m3==dec!(0.875)));capture(&mut a,"R17E_zh_collision_block");assert!(a.commit_instance().is_err());click(&mut a,"取消实例预览");
        a.instance_pick(bi);commit(&mut a,"预览固定/解固");a.instance_pick(ai);fields(&mut a,"A","3000","0","0");click(&mut a,"实例与位姿");click(&mut a,"预览联动平移");assert!(a.assembly_state.instances.plan.is_none());assert!(a.assembly_state.instances.error.as_ref().unwrap().contains("固定"));capture(&mut a,"R17E_zh_fixed_reject");
        a.instance_pick(bi);commit(&mut a,"预览固定/解固");a.instance_pick(ai);fields(&mut a,"A","2500","0","0");a.doc.entities[0].locked_by=Some("reviewer".into());click(&mut a,"实例与位姿");click(&mut a,"预览联动平移");assert!(a.assembly_state.instances.error.as_ref().unwrap().contains("锁定"));a.doc.entities[0].locked_by=None;
        a.doc.entities[0].dims.height=FixedLength::from_mm(1200);click(&mut a,"预览联动平移");assert!(a.assembly_state.instances.plan.is_none());
        assert_eq!(a.doc.assembly_instances.layout.mates,old.layout.mates);
        a.doc.entities[0].dims.height=FixedLength::from_mm(1000);
        let paused=old.layout.mates[1].axis.as_ref().unwrap().id;a.prepare_instance(Op::ToggleMate(paused));a.commit_instance().unwrap();
        a.instance_pick(ai);fields(&mut a,"A","1500","0","0");a.ui_lang=UiLang::EnUs;click(&mut a,"Instance & pose");click(&mut a,"Preview linked translation");
        let p=a.assembly_state.instances.plan.as_ref().unwrap();assert!(p.blockers.is_empty(),"{:?}",p.blockers);assert_eq!([pos(&p.after.entities,ai),pos(&p.after.entities,bi),pos(&p.after.entities,ci),pos(&p.after.entities,oi)],[dec!(2500),dec!(3625),dec!(5250),dec!(7375)]);capture(&mut a,"R17E_en_paused_edge_preview");click(&mut a,"Confirm instance transaction");
        assert_eq!(a.doc.entities,vec![source]);assert_eq!(serde_json::to_value(&a.qto).unwrap(),q);
        if let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let d=std::path::PathBuf::from(dir);let report=a.current_instance_report();std::fs::write(d.join("R17E_verified_layout.json"),serde_json::to_vec_pretty(&serde_json::json!({"initial":old,"linked":current,"paused_linked":a.doc.assembly_instances,"report":report})).unwrap()).unwrap();}
    }
    #[test]
    fn graph_integrity_preview_staleness_and_layer_occurrences(){
        let mut a=app();
        let s=a.doc.entities[0].id;a.assembly_state.instances.source=Some(s);fields(&mut a,"I","0","0","0");
        a.prepare_instance(Op::Insert);assert!(a.instance_plan_current());a.assembly_state.instances.coords[0]="10".into();assert!(!a.instance_plan_current());assert!(a.commit_instance().is_err());assert!(a.doc.assembly_instances.is_empty());a.prepare_instance(Op::Insert);a.commit_instance().unwrap();
        let mut tampered=a.doc.assembly_instances.clone();tampered.layout.instances[0].name="tampered".into();assert!(validate_audit(&tampered).is_err());
        let original=a.doc.assembly_instances.clone();a.doc.assembly_instances=tampered;assert!(a.instance_scene().unwrap().is_empty());assert!(a.current_instance_report().issues.contains_key("audit"));a.doc.assembly_instances=original;
        let mut cyclic=AssemblyLayout::default();let id=Uuid::new_v4();cyclic.groups.push(AssemblyGroupNode{id,name:"cycle".into(),parent:Some(id),local_origin:FixedPoint3D::ORIGIN});assert!(cyclic.validate_references(&[s]).is_err());
        let mut duplicate=a.doc.assembly_instances.layout.clone();duplicate.instances.push(duplicate.instances[0].clone());assert!(duplicate.validate_references(&[s]).is_err());
        // A genuine CAD layer body is reused by pose, not by mutating its source origin.
        let mut e=source();e.category=EntityCategory::SketchExtrusion;e.dims=ExactDimension3D::from_mm(1000,1000,100);
        e.property_overrides.insert("engcraft.profile.v1".into(),r#"[{"lo":0,"hi":100,"area":[{"exterior":[{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":1000},{"x":0,"y":1000},{"x":0,"y":0}],"interiors":[[{"x":200,"y":200},{"x":200,"y":800},{"x":800,"y":800},{"x":800,"y":200},{"x":200,"y":200}]]}]}]"#.into());
        e.property_overrides.insert("cad.volume_m3".into(),"0.064".into());let id=e.id;
        let mut block=source();block.dims=ExactDimension3D::from_mm(200,200,100);let bid=block.id;
        let mut l=AssemblyLayout::default();let make=|e:&EngineeringEntity,x,y|AssemblyOccurrence{id:Uuid::new_v4(),name:e.name.clone(),group:None,source_id:e.id,source_revision:1,source_geometry_sha256:local_source_hash(e),local_origin:FixedPoint3D::from_mm(x,y,0),fixed:false,suppressed:false,quarter_turns:0};
        l.instances.push(make(&e,5000,5000));l.instances.push(make(&block,5400,5400));let r=report(&l,&[e.clone(),block.clone()]);
        assert_eq!(r.resolved,2);assert!(r.clashes.is_empty());assert_eq!(r.source_known_volume_m3,dec!(0.068));assert_eq!(r.entities[0].origin.x.to_decimal_mm(),dec!(5000));assert_eq!(e.origin.x.to_decimal_mm(),dec!(10000));assert_eq!(l.instances[0].source_id,id);assert_eq!(l.instances[1].source_id,bid);
        l.instances[1].local_origin.x=FixedLength::from_mm(5100);assert_eq!(report(&l,&[e.clone(),block]).clashes[0].overlap_volume_m3,dec!(0.002));
        assert!(report(&l,&[e.clone(),e]).issues.contains_key(&l.instances[0].id.to_string()));
    }
    #[test]
    fn actual_quarter_turn_instance_clash_rollback_history_and_legacy_digest(){
        let mut a=app();a.doc.entities[0].name="Synthetic 2000×1000×1000".into();a.doc.entities[0].dims=ExactDimension3D::from_mm(2000,1000,1000);a.recompute_all();
        let source=a.doc.entities[0].clone();let qto=serde_json::to_value(&a.qto).unwrap();
        a.assembly_state.instances.source=Some(source.id);fields(&mut a,"A · rotate","0","0","0");commit(&mut a,"预览插入实例");let ai=a.instance_selected().unwrap();
        fields(&mut a,"B · fixed geometry","0","1500","0");commit(&mut a,"预览复制实例");let bi=a.instance_selected().unwrap();
        let layout=a.doc.assembly_instances.clone();let zero=serde_json::to_value(&layout.layout).unwrap();assert!(zero["instances"][0].get("quarter_turns").is_none());
        let legacy:AssemblyLayout=serde_json::from_value(zero.clone()).unwrap();assert_eq!(legacy,layout.layout);assert!(validate_audit(&layout).is_ok());
        let before=a.current_instance_report();assert_eq!(before.instance_known_volume_m3,dec!(4));assert!(before.clashes.is_empty());
        a.instance_pick(ai);click(&mut a,"实例与位姿");click(&mut a,"90°");click(&mut a,"预览旋转实例");
        let p=a.assembly_state.instances.plan.as_ref().unwrap();
        assert_eq!(p.after.clashes.len(),1);assert_eq!(p.after.clashes[0].basis,SpatialBasis::ExactSolidBoxes);assert_eq!(p.after.clashes[0].overlap_volume_m3,dec!(0.5));assert!(!p.blockers.is_empty());assert!(a.instance_scene().unwrap().iter().all(|e|e.color_hex=="#dc2626"));
        assert_eq!(p.after.entities[0].origin,FixedPoint3D::ORIGIN);assert_eq!(p.after.entities[0].dims,ExactDimension3D::from_mm(1000,2000,1000));
        capture(&mut a,"06C_zh_rotation_interference");a.ui_lang=UiLang::EnUs;capture(&mut a,"06C_en_rotation_interference");
        let compact=egui::Context::default();install_solidworks_theme(&compact);crate::localize::set_context(&compact,UiLang::EnUs);
        let _out=compact.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(276.,1100.))),..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.instance_panel(ui));});
        assert!(crate::action_help::test_position(&compact,"取消实例预览").is_some_and(|p|p.x>=0.&&p.x<=276.&&p.y>=0.&&p.y<=1100.),"compact icon cancel must remain reachable");
        a.ui_lang=UiLang::ZhCn;click(&mut a,"取消实例预览");assert_eq!(a.doc.assembly_instances,layout);
        a.instance_pick(bi);fields(&mut a,"B · fixed geometry","2000","1500","0");commit(&mut a,"预览移动实例");
        a.instance_pick(ai);click(&mut a,"实例与位姿");click(&mut a,"90°");capture(&mut a,"06C_zh_rotation_inputs");click(&mut a,"预览旋转实例");
        assert!(a.assembly_state.instances.plan.as_ref().unwrap().blockers.is_empty());capture(&mut a,"06C_zh_rotation_preview");
        a.ui_lang=UiLang::EnUs;capture(&mut a,"06C_en_rotation_preview");a.ui_lang=UiLang::ZhCn;click(&mut a,"确认实例事务");
        let r=a.current_instance_report();assert_eq!(r.entities[0].dims,ExactDimension3D::from_mm(1000,2000,1000));assert_eq!(r.entities[0].origin,FixedPoint3D::ORIGIN);assert_eq!(r.rows[0].quarter_turns,1);
        assert!(r.clashes.is_empty());assert_eq!(r.instance_known_volume_m3,dec!(4));assert_eq!(r.source_known_volume_m3,dec!(2));assert_eq!(a.doc.entities,vec![source.clone()]);assert_eq!(serde_json::to_value(&a.qto).unwrap(),qto);
        let post=a.doc.assembly_instances.layout.clone();a.sidebar.pages[5]=14;capture(&mut a,"06C_zh_rotation_committed");a.context_history(false);assert_eq!(a.doc.assembly_instances.layout.instances[0].quarter_turns,0);
        a.context_history(true);assert_eq!(a.doc.assembly_instances.layout,post);assert!(validate_audit(&a.doc.assembly_instances).is_ok());
        let saved=pack_ecp_bundle(&a.export_snapshot()).unwrap();a.replace_document(unpack_ecp_bundle(&saved).unwrap().1);assert_eq!(a.doc.assembly_instances.layout,post);assert!(validate_audit(&a.doc.assembly_instances).is_ok());
        let mut tampered=a.doc.assembly_instances.clone();tampered.layout.instances[0].quarter_turns=2;assert!(validate_audit(&tampered).is_err());
        a.switch_module(ModuleId::Assembly);a.assembly_state.instances.mode=true;a.instance_pick(ai);
        // No unsignaled orientation overwrite; a stale selection blocks confirmation.
        a.assembly_state.instances.turns=2;a.prepare_instance(Op::Rotate);assert!(a.instance_plan_current());a.assembly_state.instances.turns=3;assert!(a.commit_instance().is_err());a.assembly_state.instances.plan=None;
        commit(&mut a,"预览固定/解固");a.assembly_state.instances.turns=2;assert!(a.plan_instance(Op::Rotate).unwrap_err().contains("固定"));
        commit(&mut a,"预览固定/解固");a.instance_pick(bi);a.assembly_state.instances.partner=Some(ai);a.assembly_state.instances.gap="100".into();commit(&mut a,"预览实例轴向配合");
        a.assembly_state.instances.turns=1;assert!(a.plan_instance(Op::Rotate).unwrap_err().contains("先暂停"));assert_eq!(a.doc.entities,vec![source]);assert_eq!(serde_json::to_value(&a.qto).unwrap(),qto);
    }
    #[test]
    fn rotated_actual_offset_hole_and_reject_envelope(){
        let mut base=source();base.category=EntityCategory::SketchExtrusion;base.dims=ExactDimension3D::from_mm(1000,600,100);
        base.property_overrides.insert("engcraft.profile.v1".into(),r#"[{"lo":0,"hi":100,"area":[{"exterior":[{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":600},{"x":0,"y":600},{"x":0,"y":0}],"interiors":[[{"x":100,"y":100},{"x":100,"y":300},{"x":300,"y":300},{"x":300,"y":100},{"x":100,"y":100}]]}]}]"#.into());
        base.property_overrides.insert("cad.volume_m3".into(),"0.056".into());
        let mut block=source();block.dims=ExactDimension3D::from_mm(100,100,100);
        let make=|e:&EngineeringEntity,x,y,turns|AssemblyOccurrence{id:Uuid::new_v4(),name:e.name.clone(),group:None,source_id:e.id,source_revision:1,source_geometry_sha256:local_source_hash(e),local_origin:FixedPoint3D::from_mm(x,y,0),fixed:false,suppressed:false,quarter_turns:turns};
        let mut l=AssemblyLayout::default();l.instances.push(make(&base,0,0,1));l.instances.push(make(&block,350,150,0));
        let r=report(&l,&[base.clone(),block.clone()]);assert_eq!(r.resolved,2,"{:?}",r.issues);assert_eq!(r.entities[0].dims,ExactDimension3D::from_mm(600,1000,100));assert!(r.clashes.is_empty());assert_eq!(r.rows[0].volume_m3,Some(dec!(0.056)));
        assert_eq!(spatial_pair(&r.entities[0],&r.entities[1]).basis,SpatialBasis::LayeredPolygon);
        l.instances[0].quarter_turns=0;let r=report(&l,&[base.clone(),block.clone()]);assert_eq!(r.clashes[0].overlap_volume_m3,dec!(0.001));
        let mut envelope=block.clone();envelope.category=EntityCategory::MepEquipment;l.instances[1]=make(&envelope,350,150,1);assert!(report(&l,&[base.clone(),envelope]).issues.values().any(|e|e.contains("包络")));
        l.instances[0].quarter_turns=4;assert!(l.validate_references(&[base.id,block.id]).is_err());
    }

}
