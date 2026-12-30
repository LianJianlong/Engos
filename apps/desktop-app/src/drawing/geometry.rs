//! Bounded orthographic paper geometry from validated source solids.
//! No hidden-line rendering, arbitrary plane, inter-object occlusion, or
//! unsupported reference/curve reconstruction. Geometry operations are local
//! f64 polygon Boolean operations; actual paper coordinates use the frame.
use super::*;
use geo::{Area,BooleanOps,BoundingRect,Coord,LineString,MultiPolygon,Polygon};

type Area2=MultiPolygon<f64>;
struct Slice{lo:f64,hi:f64,area:Area2}
pub(super) struct PaperModel{origin:[f64;3],slices:Vec<Slice>,basis:String}
pub(super) struct PaperTrace{pub(super) paths:Vec<Vec<Pos2>>,pub(super) section_area_mm2:Option<f64>}
fn mm64(v:FixedLength)->f64{v.as_nm() as f64/1e6}
fn rectangle(x:f64,y:f64,w:f64,h:f64)->Polygon<f64>{
    Polygon::new(LineString(vec![Coord{x,y},Coord{x:x+w,y},Coord{x:x+w,y:y+h},Coord{x,y:y+h},Coord{x,y}]),vec![])
}
impl PaperModel{
    pub(super) fn prepare(e:&EngineeringEntity)->Result<Self,String>{
        let mut verified=eng_interop::validate_solid_export(std::slice::from_ref(e))?;
        let verified=verified.pop().ok_or("无可验证几何")?;
        if e.cylinder.is_some(){return Err("本批工程图不支持圆柱/圆管真实投影或剖切".into());}
        let origin=[e.origin.x,e.origin.y,e.origin.z].map(mm64);
        let [l,w,h]=[e.dims.length,e.dims.width,e.dims.height].map(mm64);
        let slices=if e.property_overrides.contains_key(cad::KEY){
            cad::drawing_layers_exact(e).ok_or("CAD轮廓读取失败，禁止外包替代")?.into_iter().map(|(lo,hi,area)|Slice{lo,hi,area}).collect()
        }else{
            // The common validator establishes through direction, containment,
            // non-overlap and actual native rectangular material semantics.
            let mut cuts=vec![0.,h];
            if e.category==EntityCategory::BimWall{
                for op in &e.openings{let lo=mm64(op.sill_height);cuts.extend([lo,lo+mm64(op.height)]);}
            }
            cuts.sort_by(f64::total_cmp);cuts.dedup();
            let mut out=vec![];
            for z in cuts.windows(2){
                let mid=(z[0]+z[1])*0.5;
                let mut area=MultiPolygon(vec![rectangle(0.,0.,l,w)]);
                for op in &e.openings{
                    let x=mm64(op.offset_x);let q=mm64(op.sill_height);let width=mm64(op.width);let height=mm64(op.height);
                    let void=match e.category{
                        EntityCategory::BimWall if mid>=q&&mid<q+height=>Some(rectangle(x,0.,width,w)),
                        EntityCategory::BimSlab=>Some(rectangle(x,q,width,height)),
                        _=>None
                    };
                    if let Some(v)=void{area=area.difference(&MultiPolygon(vec![v]));}
                }
                out.push(Slice{lo:z[0],hi:z[1],area});
            }
            out
        };
        let representable=|v:f64|v.is_finite()&&(v-v as f32 as f64).abs()<=0.02;
        for sl in &slices{
            let z0=origin[2]+sl.lo;let z1=origin[2]+sl.hi;
            if !representable(z0)||!representable(z1)||z0 as f32==z1 as f32{return Err("世界坐标超出纸面数值精度；请使用局部模型坐标".into());}
            for p in &sl.area.0{
                for r in std::iter::once(p.exterior()).chain(p.interiors()){
                    for q in &r.0{if !representable(origin[0]+q.x)||!representable(origin[1]+q.y){return Err("世界坐标超出纸面数值精度；请使用局部模型坐标".into());}}
                    for w in r.0.windows(2){if w[0]!=w[1]&&(origin[0]+w[0].x)as f32==(origin[0]+w[1].x)as f32&&(origin[1]+w[0].y)as f32==(origin[1]+w[1].y)as f32{return Err("真实轮廓边低于当前纸面数值分辨能力".into());}}
                }
            }
        }
        // Reconcile physical section integral to the existing validated source
        // quantity. The numeric kernel is not an exact arbitrary B-rep solver.
        let volume=slices.iter().map(|s|s.area.unsigned_area()*(s.hi-s.lo)).sum::<f64>()/1e9;
        let expected=verified.net_volume_m3.to_string().parse::<f64>().map_err(|_|"净材料体积依据无效")?;
        let tolerance=0.000001_f64.max(expected.abs()*0.000001);
        if !volume.is_finite()||(volume-expected).abs()>tolerance{return Err("纸面切片与已核源材料体积不一致".into());}
        Ok(Self{origin,slices,basis:verified.geometry_basis})
    }
    pub(super) fn basis(&self)->&str{&self.basis}
    fn plan_paths(&self,v:View,area:&Area2)->Vec<Vec<Pos2>>{
        let [x,y,_]=self.origin;
        area.0.iter().flat_map(|p|std::iter::once(p.exterior()).chain(p.interiors())).map(|r|r.0.iter().map(|p|v.project((x+p.x)as f32,(y+p.y)as f32,0.)).collect()).collect()
    }
    pub(super) fn trace(&self,v:View,z:f32)->PaperTrace{
        if v==View::Section{
            let z=z as f64-self.origin[2];
            if let Some(s)=self.slices.iter().find(|s|z>=s.lo&&z<s.hi){
                return PaperTrace{paths:self.plan_paths(v,&s.area),section_area_mm2:Some(s.area.unsigned_area())};
            }
            return PaperTrace{paths:vec![],section_area_mm2:None};
        }
        if v.plan(){
            // Exposed horizontal layer outlines, not a combined global
            // hidden-line/occlusion solution. Preserve real blind-hole edges.
            let mut paths=vec![];
            let mut covered=MultiPolygon(vec![]);
            let order:Vec<_>=if v==View::Bottom{self.slices.iter().collect()}else{self.slices.iter().rev().collect()};
            for s in order{
                let exposed=s.area.difference(&covered);
                paths.extend(self.plan_paths(v,&exposed));
                covered=covered.union(&s.area);
            }
            return PaperTrace{paths,section_area_mm2:None};
        }
        // Projection of each connected polygon onto either horizontal axis is
        // its true continuous interval. Union projected intervals across real
        // Z layers to recover the material silhouette, including through gaps.
        // Holes concealed by remaining material along the viewing direction
        // are not falsely drawn as visible bbox rectangles.
        let x_axis=matches!(v,View::Front|View::Back);
        let mut flat=MultiPolygon(vec![]);
        for s in &self.slices{
            for p in &s.area.0{
                if let Some(b)=p.bounding_rect(){
                    let(lo,hi)=if x_axis{(b.min().x,b.max().x)}else{(b.min().y,b.max().y)};
                    if hi>lo&&s.hi>s.lo{flat=flat.union(&MultiPolygon(vec![rectangle(lo,s.lo,hi-lo,s.hi-s.lo)]));}
                }
            }
        }
        let [x,y,z0]=self.origin;
        let paths=flat.0.iter().flat_map(|p|std::iter::once(p.exterior()).chain(p.interiors())).map(|r|{
            r.0.iter().map(|p|if x_axis{v.project((x+p.x)as f32,0.,(z0+p.y)as f32)}else{v.project(0.,(y+p.x)as f32,(z0+p.y)as f32)}).collect()
        }).collect();
        PaperTrace{paths,section_area_mm2:None}
    }
}
