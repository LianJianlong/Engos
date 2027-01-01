//! Verified native IFC 4.3 exchange for bounded actual geometry.
//! Unsupported geometry is rejected explicitly, never exported as fake solids.
use super::*;
use eng_core::OpeningOrientation;
use sha2::{Digest,Sha256};
use std::collections::{BTreeMap,BTreeSet};
use uuid::Uuid;

const Z:Decimal=Decimal::ZERO;
const THOUSAND:Decimal=Decimal::from_parts(1000,0,0,false,0);
const MAX_COORD:Decimal=Decimal::from_parts(1000000000,0,0,false,0);
type Pt=[Decimal;2];
type Ring=Vec<Pt>;
#[derive(Clone,Debug)]
pub(super) enum Shape{
    Layers(Vec<Layer>),
    Cylinder{radius:Decimal,wall:Option<Decimal>,length:Decimal},
}
#[derive(Clone,Debug)]
pub(super) struct Layer{pub(super) lo:Decimal,pub(super) hi:Decimal,pub(super) outer:Ring,pub(super) holes:Vec<Ring>}
#[derive(Clone,Debug)]
pub(super) struct Void{id:String,pub(super) origin:[Decimal;3],pub(super) dims:[Decimal;3]}
#[derive(Clone,Debug)]
pub(super) struct Plan{pub(super) shape:Shape,pub(super) voids:Vec<Void>,pub(super) evidence:GeometryEvidence}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct GeometryEvidence{
    pub entity_id:Uuid,pub name:String,pub storey:String,pub geometry_basis:String,
    pub net_volume_m3:Decimal,pub source_qto_net_m3:Decimal,pub contractual_net_m3:Option<Decimal>,
    pub solid_items:usize,pub native_openings:usize,
}
#[derive(Clone,Debug)]
pub struct IfcExport{pub text:String,pub evidence:Vec<GeometryEvidence>}

fn number(v:&serde_json::Value)->Result<Decimal,String>{
    let s=v.as_number().ok_or("层体坐标必须为数值")?.to_string();
    Decimal::from_str_exact(&s).or_else(|_|Decimal::from_scientific(&s)).map_err(|_|"层体坐标超出十进制精度范围".into())
}
fn ring(v:&serde_json::Value)->Result<Ring,String>{
    let pts=v.as_array().ok_or("轮廓环无效")?;
    if pts.len()<4||pts.len()>50000{return Err("轮廓点数量不支持".into());}
    let result=pts.iter().map(|p|Ok([number(&p["x"])?,number(&p["y"])?])).collect::<Result<Ring,String>>()?;
    if result.first()!=result.last(){return Err("轮廓环未闭合".into());}
    if result.iter().flatten().any(|d|d.abs()>MAX_COORD)||result.windows(2).any(|p|p[0]==p[1]){return Err("轮廓坐标或连续重复点不支持".into());}
    Ok(result)
}
fn rect(l:Decimal,w:Decimal)->Ring{vec![[Z,Z],[l,Z],[l,w],[Z,w],[Z,Z]]}
fn plan(e:&EngineeringEntity)->Result<Plan,String>{
    if e.id.is_nil(){return Err("构件UUID无效".into());}
    if e.category==EntityCategory::SiteEarthworks{return Err("场地土方网格不属于本实体交换范围".into());}
    if e.is_reference_geometry(){return Err("参考几何或旧OBJ/DXF疑似包围盒不得作为实体导出 / Reference geometry cannot be exported as a solid".into());}
    if ["cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|e.property_overrides.get(*k).is_some_and(|s|s=="true")){return Err("源草图或特征依赖待复核".into());}
    let origin=[e.origin.x,e.origin.y,e.origin.z].map(|v|v.to_decimal_mm());
    let [l,w,h]=[e.dims.length,e.dims.width,e.dims.height].map(|v|v.to_decimal_mm());
    if origin.iter().any(|d|d.abs()>MAX_COORD)||[l,w,h].iter().any(|d|*d<=Z||*d>Decimal::from(10000000)){return Err("坐标/尺寸超出实体交换范围".into());}
    let trace=eng_qto::measurement_trace(e)?;
    let source=trace.physical_net_volume_m3.ok_or("仅外包尺寸，无实际材料体积依据")?;
    let (shape,scope,net)=if let Some(raw)=e.property_overrides.get("engcraft.profile.v1"){
        if raw.len()>8*1024*1024{return Err("层体轮廓超过8MiB".into());}
        let parsed:serde_json::Value=serde_json::from_str(raw).map_err(|_|"层体轮廓损坏")?;
        let rows=parsed.as_array().ok_or("层体轮廓格式无效")?;
        let mut layers=vec![];
        for row in rows{
            let lo=number(&row["lo"])?;let hi=number(&row["hi"])?;
            for poly in row["area"].as_array().ok_or("层体截面格式无效")?{
                let outer=ring(&poly["exterior"])?;
                let holes=poly["interiors"].as_array().ok_or("层体内孔格式无效")?.iter().map(ring).collect::<Result<Vec<_>,_>>()?;
                layers.push(Layer{lo,hi,outer,holes});if layers.len()>512{return Err("实体层数超过交换容量".into());}
            }
        }
        if layers.is_empty(){return Err("无实际实体截面".into());}
        (Shape::Layers(layers),if e.property_overrides.contains_key(eng_bim::VERTICAL_TANK_KEY){"verified 256-facet Z-axis polygonal tank shell and flat bottom; open top; not analytic circle"}else if e.property_overrides.contains_key(eng_bim::BOX_GIRDER_KEY){"verified X-axis open-ended uniform rectangular hollow section; four material prisms, no end plates"}else if e.property_overrides.contains_key(eng_bim::KERNEL_BREP_KEY){"actual FreeCAD BRep independently reconciled exact straight-line prism"}else{"verified horizontal polygon-layer swept solids; sampled source curves"},source)
    }else if let Some(c)=&e.cylinder{
        let d=c.outer_diameter.to_decimal_mm();let t=c.wall_thickness.to_decimal_mm();let len=c.length.to_decimal_mm();
        if d<=Z||t<Z||len<=Z||l!=len||w!=d||h!=d{return Err("原生圆柱/圆管尺寸与实际X轴外包不一致".into());}
        let r=d/Decimal::from(2);let wall=(t>Z&&t<r).then_some(t);
        let rm=r/THOUSAND;let inner=wall.map_or(Z,|t|(r-t)/THOUSAND);
        let net=eng_core::EXACT_PI*(rm*rm-inner*inner)*(len/THOUSAND);
        (Shape::Cylinder{radius:r,wall,length:len},if e.property_overrides.contains_key(eng_bim::KERNEL_BREP_KEY){"actual FreeCAD BRep independently reconciled analytic X-axis cylinder / annular pipe"}else{"analytic native X-axis cylinder / annular pipe"},net)
    }else{
        if !matches!(e.category,EntityCategory::BimBeam|EntityCategory::BimColumn|EntityCategory::BimSlab|EntityCategory::BimWall|EntityCategory::SketchExtrusion){return Err("当前类别只有包络或未验证方向性实体语义".into());}
        (Shape::Layers(vec![Layer{lo:Z,hi:h,outer:rect(l,w),holes:vec![]}]),"verified native rectangular solid",source)
    };
    let mut voids=vec![];
    for op in &trace.openings{
        let x=op.x_offset_m*THOUSAND;let q=op.face_offset_m*THOUSAND;let a=op.width_m*THOUSAND;let b=op.face_height_or_width_m*THOUSAND;let depth=op.actual_depth_m*THOUSAND;
        let (origin,dims)=match op.orientation{
            OpeningOrientation::WallXzThroughY=>([x,Z,q],[a,depth,b]),
            OpeningOrientation::SlabXyThroughZ=>([x,q,Z],[a,b,depth]),
        };
        voids.push(Void{id:op.opening_id.clone(),origin,dims});
    }
    let solid_items=match &shape{Shape::Layers(v)=>v.len(),Shape::Cylinder{..}=>1};
    let native_openings=voids.len();
    Ok(Plan{shape,voids,evidence:GeometryEvidence{entity_id:e.id,name:e.name.clone(),storey:e.storey.clone(),geometry_basis:scope.into(),net_volume_m3:net,source_qto_net_m3:source,contractual_net_m3:trace.contractual_net_volume_m3,solid_items,native_openings}})
}
/// Identical strict source geometry check for the real STEP adapter.
/// Never turns an envelope into a solid and never drops a rejected component.
pub fn validate_solid_export(entities:&[EngineeringEntity])->Result<Vec<GeometryEvidence>,String>{Ok(plans(entities)?.into_iter().map(|p|p.evidence).collect())}
pub(super) fn plans(entities:&[EngineeringEntity])->Result<Vec<Plan>,String>{
    if entities.is_empty(){return Err("空模型无可交换实体".into());}
    if entities.len()>10000{return Err("实体交换超过10000个构件；请选择子范围".into());}
    let mut ids=BTreeSet::new();let mut result=vec![];let mut issues=vec![];
    for e in entities{
        let r=if !ids.insert(e.id){Err("重复构件UUID".into())}else{plan(e)};
        match r{Ok(p)=>result.push(p),Err(err)=>issues.push(format!("{} [{}]: {err}",e.name,e.id))}
    }
    if !issues.is_empty(){return Err(format!("实体交换拒绝；{} 项未验证，不生成部分或占位文件。\n{}",issues.len(),issues.iter().take(100).cloned().collect::<Vec<_>>().join("\n")));}
    Ok(result)
}
fn real(v:Decimal)->String{let s=v.normalize().to_string();if s.contains('.') {s}else{format!("{s}.")}}
/// ISO-10303-21 strings: double apostrophe, encode non-ASCII/control/backslash
/// using UTF-16 X2 (or X4 for non-BMP), preserving original project names.
fn string(s:&str)->String{
    let mut out=String::from("'");
    for c in s.chars(){
        if c=='\''{out.push_str("''");}
        else if c.is_ascii()&&!c.is_ascii_control()&&c!='\\'{out.push(c);}
        else if (c as u32)<=0xFFFF{out.push_str(&format!("\\X2\\{:04X}\\X0\\",c as u32));}
        else{out.push_str(&format!("\\X4\\{:08X}\\X0\\",c as u32));}
    }
    out.push('\'');out
}
fn guid(id:Uuid)->String{
    let alphabet=b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";
    let mut n=id.as_u128();let mut text=[b'0';22];
    for i in (0..22).rev(){text[i]=alphabet[(n&63) as usize];n>>=6;}
    String::from_utf8(text.to_vec()).expect("ASCII GUID")
}
fn generated(namespace:&str,role:&str)->String{
    let mut sha=Sha256::new();sha.update(namespace.as_bytes());sha.update([0]);sha.update(role.as_bytes());let raw=sha.finalize();
    guid(Uuid::from_bytes(raw[..16].try_into().unwrap()))
}
struct Writer{data:String,next:usize,z_dir:usize,x_dir:usize,y_dir:usize,xy:usize,context:usize,volume_unit:usize}
impl Writer{
    fn entity(&mut self,entry:impl AsRef<str>)->usize{let id=self.next;self.next+=1;self.data.push_str(&format!("#{id}={};\n",entry.as_ref()));id}
    fn point3(&mut self,p:[Decimal;3])->usize{self.entity(format!("IFCCARTESIANPOINT(({}, {}, {}))",real(p[0]),real(p[1]),real(p[2])))}
    fn point2(&mut self,p:Pt)->usize{self.entity(format!("IFCCARTESIANPOINT(({}, {}))",real(p[0]),real(p[1])))}
    fn axis(&mut self,p:[Decimal;3],axis:usize,ref_dir:usize)->usize{let pt=self.point3(p);self.entity(format!("IFCAXIS2PLACEMENT3D(#{pt},#{axis},#{ref_dir})"))}
    fn placement(&mut self,parent:Option<usize>,p:[Decimal;3])->usize{let axis=self.axis(p,self.z_dir,self.x_dir);let rel=parent.map_or("$".into(),|v|format!("#{v}"));self.entity(format!("IFCLOCALPLACEMENT({rel},#{axis})"))}
    fn polyline(&mut self,ring:&Ring)->usize{
        let pts=ring.iter().map(|p|self.point2(*p)).collect::<Vec<_>>();
        self.entity(format!("IFCPOLYLINE({})",refs(&pts)))
    }
    fn prism(&mut self,layer:&Layer)->usize{
        let outer=self.polyline(&layer.outer);
        let profile=if layer.holes.is_empty(){self.entity(format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{outer})"))}
            else{let holes=layer.holes.iter().map(|r|self.polyline(r)).collect::<Vec<_>>();self.entity(format!("IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#{outer},{})",refs(&holes)))};
        let axis=self.axis([Z,Z,layer.lo],self.z_dir,self.x_dir);
        self.entity(format!("IFCEXTRUDEDAREASOLID(#{profile},#{axis},#{},{})",self.z_dir,real(layer.hi-layer.lo)))
    }
    fn shape(&mut self,shape:&Shape)->usize{
        let solids=match shape{
            Shape::Layers(ls)=>ls.iter().map(|l|self.prism(l)).collect::<Vec<_>>(),
            Shape::Cylinder{radius,wall,length}=>{
                let profile=if let Some(w)=wall{self.entity(format!("IFCCIRCLEHOLLOWPROFILEDEF(.AREA.,$,#{} ,{}, {})",self.xy,real(*radius),real(*w)))}
                    else{self.entity(format!("IFCCIRCLEPROFILEDEF(.AREA.,$,#{} ,{})",self.xy,real(*radius)))};
                // Local profile axes Y/Z, normal +X, analytic annular/single cylinder.
                let axis=self.axis([Z,*radius,*radius],self.x_dir,self.y_dir);
                vec![self.entity(format!("IFCEXTRUDEDAREASOLID(#{profile},#{axis},#{},{})",self.z_dir,real(*length)))]
            }
        };
        let rep=self.entity(format!("IFCSHAPEREPRESENTATION(#{},'Body','SweptSolid',{})",self.context,refs(&solids)));
        self.entity(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"))
    }
}
fn refs(ids:&[usize])->String{format!("({})",ids.iter().map(|i|format!("#{i}")).collect::<Vec<_>>().join(","))}
fn ifc_class(e:&EngineeringEntity)->&'static str{if e.property_overrides.contains_key(eng_bim::VERTICAL_TANK_KEY){return "IFCTANK";}match e.category{
    EntityCategory::BimBeam=>"IFCBEAM",EntityCategory::BimColumn=>"IFCCOLUMN",EntityCategory::BimSlab=>"IFCSLAB",EntityCategory::BimWall=>"IFCWALL",
    EntityCategory::BimCurtainWall=>"IFCCURTAINWALL",EntityCategory::MepPipe=>"IFCPIPESEGMENT",EntityCategory::MepDuct=>"IFCDUCTSEGMENT",EntityCategory::MepCableTray=>"IFCCABLECARRIERSEGMENT",_=>"IFCBUILDINGELEMENTPROXY",
}}
/// All-or-nothing verified physical IFC export. Dataset source GUIDs are stable;
/// geometry is actual supported source geometry, not an outer bounding proxy.
pub fn export_ifc43(project_name:&str,entities:&[EngineeringEntity])->Result<IfcExport,String>{
    let plans=plans(entities)?;
    let mut w=Writer{data:String::new(),next:1,z_dir:0,x_dir:0,y_dir:0,xy:0,context:0,volume_unit:0};
    w.z_dir=w.entity("IFCDIRECTION((0.,0.,1.))");w.x_dir=w.entity("IFCDIRECTION((1.,0.,0.))");w.y_dir=w.entity("IFCDIRECTION((0.,1.,0.))");
    let pt=w.point2([Z,Z]);w.xy=w.entity(format!("IFCAXIS2PLACEMENT2D(#{pt},$)"));
    let axis=w.axis([Z,Z,Z],w.z_dir,w.x_dir);
    let ctx=w.entity(format!("IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,0.000001,#{axis},$)"));
    w.context=w.entity(format!("IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,#{ctx},$,.MODEL_VIEW.,$)"));
    let length_unit=w.entity("IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)");let area_unit=w.entity("IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.)");w.volume_unit=w.entity("IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.)");
    let units=w.entity(format!("IFCUNITASSIGNMENT((#{length_unit},#{area_unit},#{}))",w.volume_unit));
    let g=|role:&str|generated(project_name,role);
    let project=w.entity(format!("IFCPROJECT('{}',$,{},$,$,$,$,(#{ctx}),#{units})",g("project"),string(project_name)));
    let sl=w.placement(None,[Z,Z,Z]);let site=w.entity(format!("IFCSITE('{}',$,'Site',$,$,#{sl},$,$,.ELEMENT.,$,$,$,$,$)",g("site")));
    let bl=w.placement(Some(sl),[Z,Z,Z]);let building=w.entity(format!("IFCBUILDING('{}',$,'Building',$,$,#{bl},$,$,.ELEMENT.,$,$,$)",g("building")));
    w.entity(format!("IFCRELAGGREGATES('{}',$,$,$,#{project},(#{site}))",g("project/site")));
    w.entity(format!("IFCRELAGGREGATES('{}',$,$,$,#{site},(#{building}))",g("site/building")));
    let mut storeys:BTreeMap<String,(usize,usize,Vec<usize>)>=BTreeMap::new();
    for e in entities{
        let name=if e.storey.trim().is_empty(){"Unspecified"}else{e.storey.as_str()};
        if !storeys.contains_key(name){let sp=w.placement(Some(bl),[Z,Z,Z]);let st=w.entity(format!("IFCBUILDINGSTOREY('{}',$,{},$,$,#{sp},$,$,.ELEMENT.,$)",g(&format!("storey:{name}")),string(name)));storeys.insert(name.into(),(st,sp,vec![]));}
    }
    w.entity(format!("IFCRELAGGREGATES('{}',$,$,$,#{building},{})",g("building/storeys"),refs(&storeys.values().map(|x|x.0).collect::<Vec<_>>())));
    for (e,p) in entities.iter().zip(&plans){
        let key=e.id.to_string();
        let name=if e.storey.trim().is_empty(){"Unspecified"}else{e.storey.as_str()};
        let st=storeys.get_mut(name).unwrap();
        let loc=w.placement(Some(st.1),[e.origin.x,e.origin.y,e.origin.z].map(|v|v.to_decimal_mm()));
        let body=w.shape(&p.shape);
        let obj=w.entity(format!("{}('{}',$,{},$,$,#{loc},#{body},{},.NOTDEFINED.)",ifc_class(e),guid(e.id),string(&e.name),string(&key)));
        st.2.push(obj);
        for op in &p.voids{
            let ol=w.placement(Some(loc),op.origin);let [l,ww,h]=op.dims;
            let shape=w.shape(&Shape::Layers(vec![Layer{lo:Z,hi:h,outer:rect(l,ww),holes:vec![]}]));
            let role=format!("{key}/opening:{}",op.id);
            let void=w.entity(format!("IFCOPENINGELEMENT('{}',$,{},$,$,#{ol},#{shape},$,.OPENING.)",g(&role),string(&op.id)));
            w.entity(format!("IFCRELVOIDSELEMENT('{}',$,$,$,#{obj},#{void})",g(&format!("{role}/void"))));
        }
        let pbs=e.classification.pbs().map(|v|v.full_code()).unwrap_or("DRAFT_UNCLASSIFIED".into());
        let (cbs,nrm)=e.classification.cbs().map(|v|(v.cbs_code.clone(),v.nrm_work_section.clone())).unwrap_or_default();
        let dims=format!("{}x{}x{} mm",e.dims.length.to_decimal_mm(),e.dims.width.to_decimal_mm(),e.dims.height.to_decimal_mm());
        let mut props=vec![];
        for(k,v)in [("SourceUUID",key.clone()),("PBS",pbs),("CBS",cbs),("NRM_Section",nrm),("SourceCategory",e.category.as_str().into()),("SourceStorey",e.storey.clone()),("MaterialProfileID",e.property_id.clone().unwrap_or_default()),("ExactDimensions_mm",dims),("GeometryBasis",p.evidence.geometry_basis.clone()),("SourceQTOVolume_m3",p.evidence.source_qto_net_m3.to_string()),("SourceContractualNetVolume_m3",p.evidence.contractual_net_m3.map(|d|d.to_string()).unwrap_or("UNKNOWN".into()))]{
            props.push(w.entity(format!("IFCPROPERTYSINGLEVALUE({},$,IFCLABEL({}),$)",string(k),string(&v))));
        }
        let ps=w.entity(format!("IFCPROPERTYSET('{}',$,'Engos',$,{})",g(&format!("{key}/pset")),refs(&props)));
        w.entity(format!("IFCRELDEFINESBYPROPERTIES('{}',$,$,$,(#{obj}),#{ps})",g(&format!("{key}/relpset"))));
        let net=w.entity(format!("IFCQUANTITYVOLUME('NetVolume',$,#{},{},$)",w.volume_unit,real(p.evidence.net_volume_m3)));
        let q=w.entity(format!("IFCELEMENTQUANTITY('{}',$,'Engos_PhysicalQuantities',$,'Source verified physical geometry',(#{net}))",g(&format!("{key}/quantity"))));
        w.entity(format!("IFCRELDEFINESBYPROPERTIES('{}',$,$,$,(#{obj}),#{q})",g(&format!("{key}/relquantity"))));
    }
    for(name,(st,_,elements))in storeys{w.entity(format!("IFCRELCONTAINEDINSPATIALSTRUCTURE('{}',$,$,$,{},#{st})",g(&format!("storey:{name}/contained")),refs(&elements)));}
    let ts=Utc::now().format("%Y-%m-%dT%H:%M:%S");
    let header=format!("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Verified bounded Engos physical geometry; not MVD certified'),'2;1');\nFILE_NAME({},'{}',('Engos'),('Engos'),'Engos','Engos','');\nFILE_SCHEMA(('IFC4X3_ADD2'));\nENDSEC;\nDATA;\n",string(&format!("{project_name}.ifc")),ts);
    Ok(IfcExport{text:header+&w.data+"ENDSEC;\nEND-ISO-10303-21;\n",evidence:plans.into_iter().map(|p|p.evidence).collect()})
}

#[cfg(test)]
mod tests{
    use super::*;
    use eng_bim::{TimeConstraint,ParametricBindings};
    use eng_core::{ExactOpening,ExactCylinder,ExactDimension3D,FixedPoint3D};
    use eng_tags::TagClassification;
    fn entity(id:u128,category:EntityCategory,name:&str,origin:[i128;3],dims:[i128;3])->EngineeringEntity{
        EngineeringEntity{id:Uuid::from_u128(id),name:name.into(),assembly_group:"Synthetic group".into(),storey:"L01".into(),category,
            origin:FixedPoint3D::from_mm(origin[0],origin[1],origin[2]),dims:ExactDimension3D::from_mm(dims[0],dims[1],dims[2]),cylinder:None,openings:vec![],param_bindings:ParametricBindings::default(),classification:TagClassification::Draft,property_id:None,property_overrides:Default::default(),time:TimeConstraint::default(),locked_by:None,color_hex:"#8da5bb".into()}
    }
    fn opening(id:&str,orientation:OpeningOrientation,offset:[i128;2],dims:[i128;2])->ExactOpening{
        ExactOpening{id:id.into(),label:id.into(),orientation:Some(orientation),width:FixedLength::from_mm(dims[0]),height:FixedLength::from_mm(dims[1]),offset_x:FixedLength::from_mm(offset[0]),sill_height:FixedLength::from_mm(offset[1])}
    }
    fn fixtures()->Vec<EngineeringEntity>{
        let mut wall=entity(1,EntityCategory::BimWall,"墙 Wall 'A'",[1000,2000,0],[4000,300,3000]);
        wall.openings.push(opening("Door 'X'",OpeningOrientation::WallXzThroughY,[500,500],[1000,2000]));
        let mut slab=entity(2,EntityCategory::BimSlab,"板 Slab Ø",[7000,2000,4000],[4000,3000,250]);slab.storey="L02".into();
        slab.openings.push(opening("Slab aperture",OpeningOrientation::SlabXyThroughZ,[1000,500],[1000,500]));
        let mut layers=entity(3,EntityCategory::SketchExtrusion,"偏心孔 Layer 🐐",[-2000,1000,2000],[1000,600,200]);
        layers.property_overrides.insert("engcraft.profile.v1".into(),r#"[{"lo":0,"hi":100,"area":[{"exterior":[{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":600},{"x":0,"y":600},{"x":0,"y":0}],"interiors":[]}]},{"lo":100,"hi":200,"area":[{"exterior":[{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":600},{"x":0,"y":600},{"x":0,"y":0}],"interiors":[[{"x":100,"y":100},{"x":100,"y":300},{"x":300,"y":300},{"x":300,"y":100},{"x":100,"y":100}]]}]}]"#.into());
        for(k,v)in [("cad.volume_m3","0.116"),("cad.area_m2","0.6"),("cad.surface_m2","1.92")]{layers.property_overrides.insert(k.into(),v.into());}
        let mut pipe=entity(4,EntityCategory::MepPipe,"圆管 Pipe X",[1000,-1000,2000],[2000,200,200]);
        pipe.cylinder=Some(ExactCylinder{outer_diameter:FixedLength::from_mm(200),wall_thickness:FixedLength::from_mm(10),length:FixedLength::from_mm(2000)});
        let mut box_solid=entity(5,EntityCategory::BimColumn,"列 Column",[0,0,0],[1000,600,1000]);
        let pbs=eng_tags::PbsTag::new("ENG",eng_tags::RibaStage::S4TechnicalDesign,"L01","Ss_20","STR",1,"Synthetic").unwrap();
        let cbs=eng_tags::CbsTag::new("rics-nrm-intl","CBS-1","NRM2-1","Synthetic measured solid","m3",None).unwrap();
        box_solid.classification=TagClassification::Classified{pbs,cbs};
        vec![wall,slab,layers,pipe,box_solid]
    }
    #[test]
    fn actual_ifc_entities_opening_axes_and_guid_stable(){
        let es=fixtures();let data=export_ifc43("项目 'IFC' 🐐",&es).unwrap();assert_eq!(data.evidence.len(),5);
        assert_eq!(data.evidence[0].net_volume_m3,"3.0".parse().unwrap());assert_eq!(data.evidence[1].net_volume_m3,"2.875".parse().unwrap());assert_eq!(data.evidence[2].net_volume_m3,"0.116".parse().unwrap());
        assert_eq!(data.evidence[2].solid_items,2);assert_eq!(data.evidence[4].net_volume_m3,"0.6".parse().unwrap());
        assert_eq!(data.text.matches("IFCOPENINGELEMENT(").count(),2);assert_eq!(data.text.matches("IFCRELVOIDSELEMENT(").count(),2);
        assert!(data.text.contains("IFCARBITRARYPROFILEDEFWITHVOIDS"));assert!(data.text.contains("IFCCIRCLEHOLLOWPROFILEDEF"));assert!(data.text.contains("IFCEXTRUDEDAREASOLID"));
        for e in &es{assert!(data.text.contains(&guid(e.id)));assert_eq!(guid(e.id).len(),22);}
        let wall=plan(&es[0]).unwrap();let slab=plan(&es[1]).unwrap();
        assert_eq!(wall.voids[0].dims,[Decimal::from(1000),Decimal::from(300),Decimal::from(2000)]);
        assert_eq!(slab.voids[0].dims,[Decimal::from(1000),Decimal::from(500),Decimal::from(250)]);
        // Independent parser test uses only generated synthetic fixture bytes.
        if let Some(dir)=std::env::var_os("ENGOS_IFC_TEST_OUTPUT"){
            let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("I01_actual.ifc"),data.text).unwrap();
            std::fs::write(dir.join("I01_evidence.json"),serde_json::to_vec_pretty(&data.evidence).unwrap()).unwrap();
        }
    }
    #[test]
    fn unsupported_mixed_models_fail_closed_and_no_step_placeholder(){
        let mut es=fixtures();es[1].openings[0].orientation=None;assert!(export_ifc43("test",&es).unwrap_err().contains("楼板洞口"));
        es=fixtures();es[0].category=EntityCategory::MepEquipment;es[0].openings.clear();assert!(export_ifc43("test",&es).is_err());
        es=fixtures();es[2].property_overrides.insert("cad.volume_m3".into(),"0.117".into());assert!(validate_solid_export(&es).is_err());
        es=fixtures();es[0].property_overrides.insert("cad.feature_dependency_stale".into(),"true".into());assert!(export_ifc43("test",&es).is_err());
        es=fixtures();es.push(es[0].clone());assert!(export_ifc43("test",&es).is_err());
        assert!(export_step_ap242("test",&es).is_err());assert!(export_ifc43("test",&[]).is_err());
    }
}
