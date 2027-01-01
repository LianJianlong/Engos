//! Model-space horizontal section linework, not a 3D solid or drawing sheet.
//! All supported geometry uses the same validated physical inputs as IFC.
use super::*;
use crate::ifc43::{plans,Shape,Layer,Void};
use sha2::{Digest,Sha256};
use std::collections::BTreeSet;

const Z:Decimal=Decimal::ZERO;
const LIMIT:usize=250_000;
pub const SECTION_DXF_MARKER:&str="ENGOS_R10_HORIZONTAL_SECTIONS_V1";
const LAYER_PREFIX:&str="ENGOS_R10_";
type Pt=[Decimal;2];
type Edge=(Pt,Pt);
#[derive(Debug,Clone,Serialize,Deserialize)]
pub struct DxfSectionEvidence{
    pub layer:String,pub source_id:String,pub source_name:String,pub source_sha256:String,
    pub basis:String,pub z_low_mm:Decimal,pub z_high_mm:Decimal,pub sample_z_mm:Decimal,
    pub area_mm2:Option<Decimal>,pub segments:usize,
    #[serde(default,skip_serializing_if="Option::is_none")]pub sketch_plane:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub sketch_offset_mm:Option<Decimal>,
}
#[derive(Debug,Clone)]
pub struct DxfSectionExport{pub text:String,pub evidence:Vec<DxfSectionEvidence>}
struct Section{evidence:DxfSectionEvidence,edges:Vec<Edge>}

pub fn dxf_source_sha256(bytes:&[u8])->String{format!("{:x}",Sha256::digest(bytes))}
pub fn is_section_dxf(text:&str)->bool{text.contains(SECTION_DXF_MARKER)||text.lines().any(|l|l.trim().starts_with(LAYER_PREFIX))}
fn area(r:&[Pt])->Decimal{r.windows(2).map(|p|p[0][0]*p[1][1]-p[1][0]*p[0][1]).sum::<Decimal>()/Decimal::from(2)}
fn edges(r:&[Pt],hole:bool)->Vec<Edge>{
    let reverse=(area(r)>Z)==hole;
    r.windows(2).map(|p|if reverse{(p[1],p[0])}else{(p[0],p[1])}).collect()
}
fn layer_edges(l:&Layer)->(Vec<Edge>,Decimal){
    let mut out=edges(&l.outer,false);let mut a=area(&l.outer).abs();
    for h in &l.holes{a-=area(h).abs();out.extend(edges(h,true));}
    (out,a)
}
// For native rectangular hosts and through-rectangular voids only: exact
// decimal grid at each elevation interval, emit material boundary edges only.
// Internal grid edges cancel; a hole reaching a host edge becomes a notch/gap.
fn rect_section(l:Decimal,w:Decimal,active:&[&Void])->(Vec<Edge>,Decimal){
    let mut xs=vec![Z,l];let mut ys=vec![Z,w];
    for v in active{xs.extend([v.origin[0],v.origin[0]+v.dims[0]]);ys.extend([v.origin[1],v.origin[1]+v.dims[1]]);}
    xs.sort();xs.dedup();ys.sort();ys.dedup();
    let nx=xs.len()-1;let ny=ys.len()-1;let mut solid=vec![false;nx*ny];let mut a=Z;
    for i in 0..nx{for j in 0..ny{
        let x=(xs[i]+xs[i+1])/Decimal::from(2);let y=(ys[j]+ys[j+1])/Decimal::from(2);
        let occupied=!active.iter().any(|v|x>v.origin[0]&&x<v.origin[0]+v.dims[0]&&y>v.origin[1]&&y<v.origin[1]+v.dims[1]);
        solid[i*ny+j]=occupied;if occupied{a+=(xs[i+1]-xs[i])*(ys[j+1]-ys[j]);}
    }}
    let mut out=vec![];
    for i in 0..nx{for j in 0..ny{
        if !solid[i*ny+j]{continue;}
        let p=[xs[i],ys[j]];let q=[xs[i+1],ys[j]];let r=[xs[i+1],ys[j+1]];let s=[xs[i],ys[j+1]];
        if j==0||!solid[i*ny+j-1]{out.push((p,q));}
        if i+1==nx||!solid[(i+1)*ny+j]{out.push((q,r));}
        if j+1==ny||!solid[i*ny+j+1]{out.push((r,s));}
        if i==0||!solid[(i-1)*ny+j]{out.push((s,p));}
    }}
    (out,a)
}
fn add_model_section(sections:&mut Vec<Section>,e:&EngineeringEntity,source_sha:&str,idx:usize,lo:Decimal,hi:Decimal,basis:&str,mut es:Vec<Edge>,area:Decimal)->Result<(),String>{
    let [x,y,z]=[e.origin.x,e.origin.y,e.origin.z].map(|v|v.to_decimal_mm());
    if hi<=lo||area<Z{return Err("DXF层区间或净面积异常".into());}
    for (a,b) in &mut es{for p in [a,b]{p[0]+=x;p[1]+=y;}}
    let evidence=DxfSectionEvidence{layer:format!("{LAYER_PREFIX}{}_S{idx:04}",e.id.simple()),source_id:e.id.to_string(),source_name:e.name.clone(),source_sha256:source_sha.into(),basis:basis.into(),z_low_mm:z+lo,z_high_mm:z+hi,sample_z_mm:z+(lo+hi)/Decimal::from(2),area_mm2:Some(area),segments:es.len(),sketch_plane:None,sketch_offset_mm:None};
    sections.push(Section{evidence,edges:es});Ok(())
}

pub fn export_dxf_sections(entities:&[EngineeringEntity],sketches:&[Sketch2D])->Result<DxfSectionExport,String>{
    if entities.is_empty()&&sketches.is_empty(){return Err("模型/草图为空；不生成DXF".into());}
    let mut sections=vec![];
    let validated=if entities.is_empty(){vec![]}else{plans(entities)?};
    for (e,p) in entities.iter().zip(validated){
        let sha=dxf_source_sha256(&serde_json::to_vec(e).map_err(|e|e.to_string())?);
        let Shape::Layers(ls)=p.shape else{return Err(format!("{} [{}]: 本批DXF不支持圆柱/圆管水平截面",e.name,e.id))};
        if p.voids.is_empty(){
            for (i,l) in ls.iter().enumerate(){let(es,a)=layer_edges(l);add_model_section(&mut sections,e,&sha,i+1,l.lo,l.hi,&p.evidence.geometry_basis,es,a)?;}
        }else{
            // Shared validator proves native rectangular solid, through opening
            // orientation, containment and non-overlap; CAD layers cannot mix.
            if p.voids.len()>64{return Err("本批DXF最多64个原生洞口/构件；请选择子范围".into());}
            let [l,w,h]=[e.dims.length,e.dims.width,e.dims.height].map(|v|v.to_decimal_mm());
            let mut zs=vec![Z,h];
            for v in &p.voids{zs.extend([v.origin[2],v.origin[2]+v.dims[2]]);}
            zs.sort();zs.dedup();
            for(i,z) in zs.windows(2).enumerate(){
                let mid=(z[0]+z[1])/Decimal::from(2);
                let active=p.voids.iter().filter(|v|mid>v.origin[2]&&mid<v.origin[2]+v.dims[2]).collect::<Vec<_>>();
                let(es,a)=rect_section(l,w,&active);
                add_model_section(&mut sections,e,&sha,i+1,z[0],z[1],"native rectangular host minus validated through-opening at horizontal mid-section",es,a)?;
            }
        }
        if sections.iter().map(|s|s.edges.len()).sum::<usize>()>LIMIT{return Err("DXF线段超过容量；请选择子范围".into());}
    }
    let mut ids=BTreeSet::new();
    for sk in sketches{
        if sk.id.trim().is_empty()||!ids.insert(&sk.id)||!matches!(sk.plane.as_str(),"XY"|"XZ"|"YZ"){return Err(format!("{}: 仅支持唯一ID的已提交XY/XZ/YZ草图",sk.name));}
        let n=sk.points.len();if n<2||n>50000||(sk.closed&&n<3){return Err("草图点数量无效".into());}
        let sha=dxf_source_sha256(&serde_json::to_vec(sk).map_err(|e|e.to_string())?);
        let mut es=vec![];
        for i in 0..if sk.closed{n}else{n-1}{let p=sk.points[i];let q=sk.points[(i+1)%n];let a=[p.x.to_decimal_mm(),p.y.to_decimal_mm()];let b=[q.x.to_decimal_mm(),q.y.to_decimal_mm()];if a==b{continue;}es.push((a,b));}
        if es.is_empty(){return Err("草图无有效线段".into());}
        let z=sk.elevation.to_decimal_mm();let vertical=sk.plane!="XY";let (lo,hi)=if vertical{(sk.points.iter().map(|p|p.y.to_decimal_mm()).min().unwrap(),sk.points.iter().map(|p|p.y.to_decimal_mm()).max().unwrap())}else{(z,z)};
        let evidence=DxfSectionEvidence{layer:format!("{LAYER_PREFIX}SKETCH_{}",&sha[..24]),source_id:sk.id.clone(),source_name:sk.name.clone(),source_sha256:sha,basis:if vertical{format!("committed {} sketch at fixed world axis offset; not a horizontal section or solid; sample_z_mm is minimum Z only",sk.plane)}else{"committed XY sketch linework only; not solid geometry".into()},z_low_mm:lo,z_high_mm:hi,sample_z_mm:lo,area_mm2:None,segments:es.len(),sketch_plane:vertical.then(||sk.plane.clone()),sketch_offset_mm:vertical.then_some(z)};
        sections.push(Section{evidence,edges:es});
    }
    if sections.len()>16000||sections.iter().map(|s|s.edges.len()).sum::<usize>()>LIMIT{return Err("DXF线段/图层超过容量；请选择子范围".into());}
    // Plain LINE records with WCS Z and explicit drawing units. Nothing on
    // these layers may be imported as a solid. Embedded comments document
    // interval and source hash, not a hidden extra file or engineering claim.
    let mut out=format!("999\n{SECTION_DXF_MARKER}: model-space horizontal mid-sections / orthogonal sketch WCS linework; mm; NOT solid or floor plan; independent sections, not a combined plan\n0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1021\n9\n$INSUNITS\n70\n4\n9\n$MEASUREMENT\n70\n1\n0\nENDSEC\n");
    out.push_str("0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n5\n10\n330\n0\n100\nAcDbSymbolTable\n70\n1\n0\nLTYPE\n5\n11\n330\n10\n100\nAcDbSymbolTableRecord\n100\nAcDbLinetypeTableRecord\n2\nCONTINUOUS\n70\n0\n3\nSolid line\n72\n65\n73\n0\n40\n0.0\n0\nENDTAB\n0\nTABLE\n2\nLAYER\n5\n12\n330\n0\n100\nAcDbSymbolTable\n");
    out.push_str(&format!("70\n{}\n",sections.len()+1));
    out.push_str("0\nLAYER\n5\n13\n330\n12\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n");
    for (i,sec) in sections.iter().enumerate(){out.push_str(&format!("0\nLAYER\n5\n{:X}\n330\n12\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\n{}\n70\n0\n62\n{}\n6\nCONTINUOUS\n",32+i,sec.evidence.layer,if sec.evidence.area_mm2.is_some(){7}else{4}));}
    out.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let mut evidence=vec![];let mut handle=0x10000usize;
    for sec in sections{
        let v=sec.evidence;
        out.push_str(&format!("999\nENGOS_SECTION {}\n",serde_json::to_string(&v).map_err(|e|e.to_string())?));
        for (a,b) in sec.edges{
            let world=|p:Pt|match v.sketch_plane.as_deref(){Some("XZ")=>[p[0],v.sketch_offset_mm.unwrap(),p[1]],Some("YZ")=>[v.sketch_offset_mm.unwrap(),p[0],p[1]],_=>[p[0],p[1],v.sample_z_mm]}.map(|q|q.normalize());
            let a=world(a);let b=world(b);
            out.push_str(&format!("0\nLINE\n5\n{handle:X}\n100\nAcDbEntity\n8\n{}\n100\nAcDbLine\n10\n{}\n20\n{}\n30\n{}\n11\n{}\n21\n{}\n31\n{}\n",v.layer,a[0],a[1],a[2],b[0],b[1],b[2]));handle+=1;
        }
        evidence.push(v);
    }
    out.push_str("0\nENDSEC\n0\nEOF\n");Ok(DxfSectionExport{text:out,evidence})
}
